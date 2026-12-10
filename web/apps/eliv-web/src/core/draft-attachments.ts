/* oxlint-disable prefer-readonly-parameter-types -- reads a live Date for a pasted file's name */
import type { DraftAttachment } from './draft-types';

/** The daemon's limits (`eliv_core::attachments`), checked here first so a refusal comes before the upload. */
export const ATTACHMENT_MAX_BYTES = 50 * 1024 * 1024;
export const DRAFT_ATTACHMENTS_MAX_COUNT = 20;
export const DRAFT_ATTACHMENTS_MAX_BYTES = 200 * 1024 * 1024;

const KIB = 1024;
const MIB = 1024 * 1024;
const IMAGE_EXTENSIONS = /\.(?:png|jpe?g|gif|webp|bmp|svg|avif)$/iu;
/** The name a browser gives an image pasted from the clipboard, which says nothing. */
const GENERIC_PASTE_NAME = /^image\.(?:png|jpe?g|gif|webp|bmp)$/iu;

/** `18 B`, `412 KB`, `1.2 MB`: sizes as the composer shows them (binary units, as the limits are). */
export function formatBytes(bytes: number): string {
  if (bytes < KIB) return `${String(Math.max(0, Math.round(bytes)))} B`;
  if (bytes < MIB) return `${String(Math.round(bytes / KIB))} KB`;
  const mib = bytes / MIB;
  return `${mib < 10 ? mib.toFixed(1) : String(Math.round(mib))} MB`;
}

export function isImageAttachment(file: { readonly name: string; readonly mime?: string | null }): boolean {
  return file.mime?.startsWith('image/') === true || IMAGE_EXTENSIONS.test(file.name);
}

function twoDigits(n: number): string {
  return String(n).padStart(2, '0');
}

/**
 * The name a pasted file is attached under: its own, unless the browser gave it a generic one (`image.png`); then
 * `pasted-image-20261205-140233.png`, so several pastes stay apart and the session can tell them apart too.
 */
export function pastedFileName(file: { readonly name: string; readonly type: string }, now: Date): string {
  if (file.name !== '' && !GENERIC_PASTE_NAME.test(file.name)) return file.name;
  const ext = /^image\/(png|jpeg|gif|webp|bmp)$/u.exec(file.type)?.[1]?.replace('jpeg', 'jpg') ?? 'png';
  const date = `${String(now.getFullYear())}${twoDigits(now.getMonth() + 1)}${twoDigits(now.getDate())}`;
  const time = `${twoDigits(now.getHours())}${twoDigits(now.getMinutes())}${twoDigits(now.getSeconds())}`;
  return `pasted-image-${date}-${time}.${ext}`;
}

/** What a draft already holds, counting files still on their way. */
export interface AttachmentLoad {
  readonly count: number;
  readonly bytes: number;
}

export function loadOf(files: readonly { readonly size: number }[]): AttachmentLoad {
  return { count: files.length, bytes: files.reduce((sum, file) => sum + file.size, 0) };
}

/** Why a draft holding `load` cannot take `file`, or `null` when it can; the daemon's own wording. */
export function attachmentProblem(
  load: AttachmentLoad,
  file: { readonly name: string; readonly size: number },
): string | null {
  if (file.size > ATTACHMENT_MAX_BYTES) {
    return `${file.name} is ${formatBytes(file.size)}; a file can be at most ${formatBytes(ATTACHMENT_MAX_BYTES)}.`;
  }
  if (load.count >= DRAFT_ATTACHMENTS_MAX_COUNT) {
    return `${file.name} was not attached: a draft holds at most ${String(DRAFT_ATTACHMENTS_MAX_COUNT)} files.`;
  }
  if (load.bytes + file.size > DRAFT_ATTACHMENTS_MAX_BYTES) {
    return `${file.name} was not attached: a draft's files add up to at most ${formatBytes(DRAFT_ATTACHMENTS_MAX_BYTES)}.`;
  }
  return null;
}

/** The last part of a path, for naming a dropped file the daemon refused. */
export function baseName(path: string): string {
  const trimmed = path.replace(/[\\/]+$/u, '');
  return trimmed.slice(Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\')) + 1) || path;
}

/** `7 files · 4.5 MB of 200 MB` once a draft holds several files; `null` before that. */
export function attachmentUsage(files: readonly { readonly size: number }[]): string | null {
  if (files.length < 3) return null;
  const { count, bytes } = loadOf(files);
  return `${String(count)} files · ${formatBytes(bytes)} of ${formatBytes(DRAFT_ATTACHMENTS_MAX_BYTES)}`;
}

/** A draft with no text is named after its files: `screen shot.png`, `screen shot.png + 2 files`. */
export function attachmentsLabel(files: readonly Pick<DraftAttachment, 'name'>[]): string | null {
  const [first, ...rest] = files;
  if (first === undefined) return null;
  if (rest.length === 0) return first.name;
  return `${first.name} + ${String(rest.length)} ${rest.length === 1 ? 'file' : 'files'}`;
}

/** Short uppercase extension label for a file card badge (`PNG`, `LOG`, `JSON`), or `null` when none fits. */
export function attachmentExtension(name: string): string | null {
  const dot = name.lastIndexOf('.');
  if (dot <= 0 || dot === name.length - 1) return null;
  const ext = name.slice(dot + 1).trim();
  if (ext.length === 0 || ext.length > 5 || !/^[a-z0-9]+$/iu.test(ext)) return null;
  return ext.toUpperCase();
}
