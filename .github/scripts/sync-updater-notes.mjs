import { execFileSync } from 'node:child_process';
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const WHATS_CHANGED_HEADING = /^##\s+what['’]s\s+changed\s*$/im;
const BOILERPLATE_SECTION = /(?:^|\n)##\s+(?:downloads|verification)\b[^\n]*\n[\s\S]*?(?=\n##\s|$)/giu;
const HTML_COMMENT = /<!--[\s\S]*?-->/gu;
const UPLOAD_MAX_ATTEMPTS = 3;
const UPLOAD_RETRY_DELAY_MS = 2000;

function sleep(ms) {
  return new Promise((done) => setTimeout(done, ms));
}

/**
 * Extracts user-facing Markdown highlights from a GitHub Release body for `latest.json`.
 * Strips HTML comments and download/verification boilerplate so in-app notes stay concise.
 */
export function extractReleaseHighlights(raw) {
  const withoutComments = String(raw ?? '')
    .replaceAll('\r\n', '\n')
    .replaceAll(HTML_COMMENT, '')
    .trim();
  if (withoutComments === '') return '';

  const match = WHATS_CHANGED_HEADING.exec(withoutComments);
  if (match !== null) {
    const after = withoutComments.slice(match.index + match[0].length);
    const nextHeading = /\n##\s+/u.exec(after);
    const section = nextHeading === null ? after : after.slice(0, nextHeading.index);
    return section.trim();
  }

  return withoutComments.replaceAll(BOILERPLATE_SECTION, '').trim();
}

export function patchManifestNotes(manifestText, releaseBody) {
  const cleanJson = manifestText.replace(/^\uFEFF/u, '');
  const manifest = JSON.parse(cleanJson);
  const nextNotes = extractReleaseHighlights(releaseBody);
  const prevNotes = typeof manifest.notes === 'string' ? manifest.notes : '';
  if (prevNotes === nextNotes) {
    return { changed: false, text: manifestText, notes: nextNotes };
  }
  manifest.notes = nextNotes;
  return {
    changed: true,
    text: `${JSON.stringify(manifest, null, 2)}\n`,
    notes: nextNotes,
  };
}

export async function uploadManifestWithFallback({
  upload,
  restoreFile = 'latest.json.backup',
  targetFile = 'latest.json',
  maxAttempts = UPLOAD_MAX_ATTEMPTS,
  retryDelayMs = UPLOAD_RETRY_DELAY_MS,
  sleepFn = sleep,
}) {
  let lastError;
  for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
    try {
      upload(targetFile);
      return;
    } catch (err) {
      lastError = err;
      if (attempt < maxAttempts) {
        await sleepFn(retryDelayMs * attempt);
      }
    }
  }

  // `gh release upload --clobber` deletes the existing asset before uploading; try to restore the
  // original asset so the release is not left without `latest.json` if the replacement upload fails.
  try {
    copyFileSync(restoreFile, targetFile);
    upload(targetFile);
    console.error('Upload failed; restored original latest.json to release.');
  } catch (restoreErr) {
    const detail = restoreErr instanceof Error ? restoreErr.message : String(restoreErr);
    console.error(`Failed to restore original latest.json (${detail}); backup kept at ${restoreFile}.`);
  }
  throw lastError;
}

async function main() {
  const tag = process.env.RELEASE_TAG?.trim();
  const body = process.env.RELEASE_BODY ?? '';
  if (!tag) {
    throw new Error('RELEASE_TAG environment variable is required');
  }

  const assetsJson = execFileSync('gh', ['release', 'view', tag, '--json', 'assets'], {
    encoding: 'utf8',
  });
  const parsed = JSON.parse(assetsJson);
  const hasLatest = Array.isArray(parsed.assets) && parsed.assets.some((a) => a.name === 'latest.json');
  if (!hasLatest) {
    console.log(`Release ${tag} has no latest.json asset; skipping.`);
    return;
  }

  execFileSync('gh', ['release', 'download', tag, '-p', 'latest.json', '--clobber'], {
    stdio: 'inherit',
  });
  copyFileSync('latest.json', 'latest.json.backup');

  const current = readFileSync('latest.json', 'utf8');
  const result = patchManifestNotes(current, body);
  if (!result.changed) {
    console.log(`latest.json notes already match release ${tag}; skipping upload.`);
    return;
  }

  // Write UTF-8 without BOM so Tauri's updater JSON parser always reads it cleanly.
  writeFileSync('latest.json', result.text, 'utf8');
  await uploadManifestWithFallback({
    upload: (file) => {
      execFileSync('gh', ['release', 'upload', tag, file, '--clobber'], {
        stdio: 'inherit',
      });
    },
  });
  console.log(`Synced latest.json notes for ${tag} (${result.notes.length} chars).`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  await main();
}
