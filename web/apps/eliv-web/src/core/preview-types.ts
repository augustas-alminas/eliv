import type { FileSource, PreviewKind } from './types';

export type DiffMode = 'working' | 'branch';
export type ProjectActionMode = 'terminal' | 'background';

export interface ProjectAction {
  readonly id: string;
  readonly label: string;
  readonly command: string;
  readonly cwd: string | null;
  readonly mode: ProjectActionMode;
}

export interface CompanionTerminalView {
  readonly pty_id: string;
  readonly session_id: string;
  readonly title: string;
  readonly cwd: string;
  readonly alive: boolean;
  readonly exit_code: number | null;
}

export interface ProjectActionRunResult {
  readonly action_id: string;
  readonly label: string;
  readonly exit_code: number;
  readonly ok: boolean;
  readonly output: string;
}

export interface PreviewFileResponse {
  readonly path: string;
  readonly rel_path: string | null;
  readonly name: string;
  readonly kind: PreviewKind;
  readonly mime: string;
  readonly language: string | null;
  readonly size: number;
  readonly mtime_ms: number;
  readonly content: string | null;
  readonly truncated: boolean;
}

export interface OpenPreviewResponse {
  readonly path: string;
  readonly line: number | null;
  readonly session_id: string;
}

export interface OpenPreviewOptions {
  readonly line?: number | null;
  readonly sessionId?: string;
  readonly baseFile?: string | null;
  readonly source?: FileSource;
  /** When true, opens in a transient preview slot replaced by subsequent single-clicks until pinned. */
  readonly preview?: boolean;
}

export interface FileWorkspaceTab {
  readonly kind: 'file';
  readonly id: string;
  readonly path: string;
  readonly line: number | null;
  readonly baseFile?: string | null;
  readonly preview?: boolean;
}

export interface DiffWorkspaceTab {
  readonly kind: 'diff';
  readonly id: string;
  readonly repoRoot: string;
  readonly repoLabel: string;
  readonly relPath: string;
  readonly filePath: string;
  readonly mode: DiffMode;
  readonly baseRef: string | null;
  readonly preview?: boolean;
}

export interface TerminalWorkspaceTab {
  readonly kind: 'terminal';
  readonly id: string;
  readonly ptyId: string;
  readonly title: string;
  readonly cwd: string;
  readonly preview?: boolean;
}

export type WorkspaceTab = FileWorkspaceTab | DiffWorkspaceTab | TerminalWorkspaceTab;

export type EventsClientControl =
  | { readonly type: 'preview.watch'; readonly path: string; readonly session_id?: string }
  | { readonly type: 'preview.unwatch'; readonly path: string };

export interface TreeEntry {
  readonly name: string;
  readonly path: string;
  readonly rel_path: string;
  readonly is_dir: boolean;
  readonly size: number | null;
}

export interface ProjectTreeResponse {
  readonly project_id: string;
  readonly root_path: string;
  readonly dir: string;
  readonly entries: readonly TreeEntry[];
  readonly truncated: boolean;
}

export interface SessionRepoEntry {
  readonly repo_root: string;
  readonly label: string;
}

export interface GitChangedFile {
  readonly path: string;
  readonly rel_path: string;
  readonly status: string;
  readonly staged: boolean;
  readonly unstaged: boolean;
  readonly insertions: number | null;
  readonly deletions: number | null;
  readonly touched_by_session: boolean;
}

export interface GitRepoChangesReport {
  readonly repo_root: string | null;
  readonly label: string;
  readonly branch: string | null;
  readonly mode: DiffMode;
  readonly base_ref: string | null;
  readonly files: readonly GitChangedFile[];
  readonly total_insertions: number;
  readonly total_deletions: number;
  readonly truncated: boolean;
  /** Wrapper workspaces: the task a linked worktree belongs to (the folder holding it). */
  readonly task?: string | null;
  /** Wrapper workspaces: `shared` repos list only the files this session wrote. */
  readonly scope?: 'own' | 'shared' | null;
}

export interface SessionChangesResponse {
  readonly session_id: string;
  readonly cwd: string;
  /** `wrapper`: only the session's own repos and files; `single`: the repo's changes as a whole. */
  readonly layout: 'single' | 'wrapper';
  readonly mode: DiffMode;
  readonly repos: readonly GitRepoChangesReport[];
  readonly total_files: number;
  readonly total_insertions: number;
  readonly total_deletions: number;
}

export interface GitFileDiff {
  readonly repo_root: string;
  readonly rel_path: string;
  readonly mode: DiffMode;
  readonly base_ref: string | null;
  readonly diff: string;
  readonly truncated: boolean;
  readonly binary: boolean;
}

export interface FsEntry {
  readonly name: string;
  readonly path: string;
  readonly is_git: boolean;
  readonly already_added: boolean;
}

export interface FsRootShortcut {
  readonly label: string;
  readonly path: string;
}

export interface BrowseFsResponse {
  readonly current: string;
  readonly parent: string | null;
  readonly roots: readonly FsRootShortcut[];
  readonly entries: readonly FsEntry[];
}

export interface PickFolderResponse {
  readonly path: string | null;
  readonly name: string | null;
}
