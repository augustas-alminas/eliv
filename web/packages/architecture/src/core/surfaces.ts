import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { relative, resolve } from 'node:path';

/**
 * Reads an app's source tree against the shape every app in this workspace takes: one folder per
 * surface, plus a `core/` for what reaches across them, plus the app's own `tests/`.
 *
 * The surface list is derived from the filesystem on purpose. A hand-maintained one stops covering
 * whatever nobody remembers to add, which is an audit that silently stops auditing.
 */

/** The composition root, and the entry files that mount it: the only places allowed to reach a
 * surface, and then only at its entry point. A root that cannot reach what it composes is not one. */
const COMPOSITION_ROOTS = new Set(['shell', '']);

/** Not surfaces: the app's shared logic, and the app's own tests. */
const NOT_A_SURFACE = new Set(['core', 'tests']);

/** Extension-less specifiers, plus the folder-with-an-index form. */
const RESOLUTIONS = ['', '.ts', '.svelte', '.css', '.svelte.ts', '/index.ts'];

/** `from '…'`, a bare `import '…'` for stylesheets, and `vi.mock('…')` — checked here since
 * TypeScript does not validate `vi.mock` string specifiers. */
const SPECIFIER = /(?:from\s+|import\s+|vi\.mock\()['"](\.[^'"]*)['"]/gu;

export interface Boundaries {
  /** Relative imports that leave the surface they were written in. */
  readonly escaping: readonly string[];
  /** Relative imports that resolve to no file at all. */
  readonly broken: readonly string[];
  /** Surfaces with no entry point, so there is no way in that is not a way into their internals. */
  readonly unentered: readonly string[];
  /** Test files sitting beside the source they exercise. */
  readonly besideSource: readonly string[];
  /** Surfaces found, and relative imports examined — a silent pass must not mean an empty scan. */
  readonly surfaces: readonly string[];
  readonly examined: number;
}

interface Edge {
  readonly from: string;
  readonly to: string;
  readonly specifier: string;
}

export function readBoundaries(srcDir: string): Boundaries {
  const src = resolve(srcDir);
  const posix = (path: string): string => relative(src, path).replaceAll('\\', '/');
  const segmentOf = (path: string): string => {
    const [first = ''] = posix(path).split('/');
    return first.includes('.') ? '' : first;
  };
  const label = (edge: Edge): string => `${posix(edge.from)} → ${edge.specifier}`;

  const files = sourceFiles(src);
  const edges: Edge[] = [];
  for (const from of files) {
    for (const match of readFileSync(from, 'utf8').matchAll(SPECIFIER)) {
      const specifier = match[1] ?? '';
      edges.push({ from, to: resolve(from, '..', specifier), specifier });
    }
  }

  const escaping = edges.filter((edge) => {
    const from = segmentOf(edge.from);
    if (from === segmentOf(edge.to)) return false;
    // A composition root may mount a surface, but only at its entry point — never deeper.
    return !(COMPOSITION_ROOTS.has(from) && !posix(edge.to).includes('/'));
  });

  const surfaces = readdirSync(src)
    .filter((entry) => !NOT_A_SURFACE.has(entry) && statSync(`${src}/${entry}`).isDirectory())
    .toSorted();

  return {
    escaping: escaping.map((edge) => label(edge)).toSorted(),
    broken: edges
      .filter((edge) => !RESOLUTIONS.some((extension) => existsSync(edge.to + extension)))
      .map((edge) => label(edge))
      .toSorted(),
    unentered: surfaces.filter((surface) => !existsSync(`${src}/${surface}/index.ts`)),
    besideSource: files
      .filter((file) => file.endsWith('.test.ts') && !file.includes('/tests/'))
      .map((file) => posix(file))
      .toSorted(),
    surfaces,
    examined: edges.length,
  };
}

export interface AppSource {
  readonly name: string;
  readonly src: string;
}

/** Every app in the workspace, by name, with the source root to read. */
export function apps(workspace: string): readonly AppSource[] {
  const root = resolve(workspace, 'apps');
  return readdirSync(root)
    .map((name): AppSource => ({ name, src: `${root}/${name}/src` }))
    .filter((app) => existsSync(app.src));
}

function sourceFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((entry) => {
    const path = `${dir}/${entry}`;
    if (statSync(path).isDirectory()) return sourceFiles(path);
    return /\.(?:ts|svelte)$/u.test(entry) ? [path] : [];
  });
}
