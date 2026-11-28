import { readFileSync, readdirSync, statSync } from 'node:fs';
import { basename, dirname, relative, resolve } from 'node:path';

/**
 * Reads what makes a file's identity depend on the disk's case rules, which differ between the systems a workspace is
 * checked out on.
 *
 * A component beside a control of its own name (`Split.svelte`, `split.svelte.ts`) is ambiguous on a case-insensitive
 * disk: TypeScript resolves `./Split.svelte` by appending `.ts`, and Windows finds the control. svelte-check then reads
 * the component's import as the control, and type-aware lint stops on a file it cannot place. An import that names its
 * file in the wrong case passes on Windows and fails everywhere else.
 */

/** `from '…'` and a bare `import '…'`, relative only. */
const SPECIFIER = /(?:from\s+|import\s+)['"](\.[^'"]*)['"]/gu;

export interface SharedName {
  /** The folder, relative to the scanned root. */
  readonly dir: string;
  readonly component: string;
  readonly control: string;
}

export interface MiscasedImport {
  /** The importing file, relative to the scanned root. */
  readonly file: string;
  readonly specifier: string;
  /** The file it names, in its true case. */
  readonly twin: string;
}

export interface CaseCollisions {
  readonly sharedNames: readonly SharedName[];
  readonly miscased: readonly MiscasedImport[];
  /** Relative imports examined, so a silent pass cannot mean an empty scan. */
  readonly examined: number;
}

export function readCaseCollisions(root: string, dirs: readonly string[]): CaseCollisions {
  const posix = (path: string): string => relative(root, path).replaceAll('\\', '/');
  const listings = new Map<string, readonly string[]>();
  const list = (dir: string): readonly string[] => {
    let entries = listings.get(dir);
    if (entries === undefined) {
      try {
        entries = readdirSync(dir);
      } catch {
        entries = [];
      }
      listings.set(dir, entries);
    }
    return entries;
  };

  const sharedNames: SharedName[] = [];
  const miscased: MiscasedImport[] = [];
  let examined = 0;
  for (const folder of dirs.flatMap((dir) => folders(dir))) {
    const entries = list(folder);
    for (const component of entries.filter((entry) => entry.endsWith('.svelte'))) {
      const control = entries.find((entry) => entry.toLowerCase() === `${component}.ts`.toLowerCase());
      if (control !== undefined) sharedNames.push({ dir: posix(folder), component, control });
    }
    for (const file of entries
      .filter((entry) => /\.(?:ts|svelte)$/u.test(entry))
      .map((entry) => `${folder}/${entry}`)) {
      for (const match of readFileSync(file, 'utf8').matchAll(SPECIFIER)) {
        const specifier = match[1] ?? '';
        const target = resolve(dirname(file), specifier);
        const name = basename(target);
        const siblings = list(dirname(target));
        examined += 1;
        if (siblings.includes(name)) continue;
        const twin = siblings.find((entry) => entry.toLowerCase() === name.toLowerCase());
        if (twin !== undefined) miscased.push({ file: posix(file), specifier, twin });
      }
    }
  }
  return { sharedNames, miscased, examined };
}

/** The folder and every folder under it, `node_modules` left out. */
function folders(dir: string): string[] {
  const below = readdirSync(dir).filter(
    (entry) => entry !== 'node_modules' && statSync(`${dir}/${entry}`).isDirectory(),
  );
  return [dir, ...below.flatMap((entry) => folders(`${dir}/${entry}`))];
}
