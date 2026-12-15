import { contextSuggestions } from './codex-context';
import type { ProjectSettingsView } from './types';

export function folderKey(path: string): string {
  if (/^(?:[a-z]:|\\\\|\/\/)/iu.test(path)) return path.replaceAll('\\', '/').replace(/\/+$/u, '').toLowerCase();
  return path.replace(/\/+$/u, '');
}

export function folderParent(path: string): string {
  const index = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  if (index === 2 && path[1] === ':') return path.slice(0, 3);
  return index > 0 ? path.slice(0, index) : path.slice(0, 1);
}

/** Suggest paths only. Picking a path does not transfer provider-specific grants. */
export function folderSuggestions(
  view:
    | (Pick<ProjectSettingsView, 'project_context' | 'launch_args' | 'codex_context'> & {
        readonly project: { readonly root_path: string };
      })
    | null,
): readonly string[] {
  if (view === null) return [];
  const seen = new Set([
    folderKey(view.project.root_path),
    ...view.project_context.folders.map((f) => folderKey(f.root)),
  ]);
  const result: string[] = [];
  const args = Object.values(view.launch_args).flatMap((tokens) => contextSuggestions(tokens, []));
  for (const root of [...view.codex_context.map((f) => f.root), ...args]) {
    const key = folderKey(root);
    if (seen.has(key)) continue;
    seen.add(key);
    result.push(root);
  }
  return result;
}
