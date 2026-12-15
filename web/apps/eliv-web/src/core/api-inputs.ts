/** Request bodies and queries for `ApiClient` (`api.ts`). */
import type {
  CacheWarningRule,
  CodexContextSource,
  FileSource,
  HarnessKind,
  ProjectAction,
  ProjectFolder,
  ProjectLaunchArgs,
  WorkspaceLayout,
} from './types';

export interface CreateProfileInput {
  readonly name?: string;
  readonly harness: HarnessKind;
  readonly label: string;
  readonly binary: string;
  readonly badge?: string | null;
  readonly config_dir?: string | null;
  readonly allow_delegation?: boolean | null;
  readonly model?: string | null;
  readonly models?: readonly string[];
  readonly effort?: string | null;
  readonly interactive_args?: readonly string[];
  readonly delegate_args?: readonly string[];
  readonly env?: Readonly<Record<string, string>>;
  readonly cache_warning?: CacheWarningRule | null;
}

export interface UpdateProfileInput {
  readonly label?: string;
  readonly binary?: string;
  readonly badge?: string | null;
  readonly config_dir?: string | null;
  readonly allow_delegation?: boolean | null;
  readonly model?: string | null;
  readonly models?: readonly string[];
  readonly effort?: string | null;
  readonly interactive_args?: readonly string[];
  readonly delegate_args?: readonly string[];
  readonly env?: Readonly<Record<string, string>>;
  readonly cache_warning?: CacheWarningRule | null;
}

export interface RequestOptions {
  readonly method?: string;
  readonly body?: string;
}

export interface OpenPreviewInput {
  readonly path: string;
  readonly line?: number | null;
  readonly session_id?: string;
  readonly base_file?: string | null;
  readonly source?: FileSource;
}

export interface OpenInEditorInput {
  readonly path: string;
  readonly line?: number | null;
  readonly session_id?: string;
}

export interface RevealInExplorerInput {
  readonly path: string;
  readonly session_id?: string;
}

export interface CreateProjectInput {
  readonly path: string;
  readonly name?: string;
  readonly default_profile?: string;
}

export interface CreateSessionInput {
  readonly project_id: string;
  readonly profile: string;
  readonly title?: string;
  readonly cwd?: string;
  readonly model?: string;
  readonly effort?: string;
  /** The first message, handed to the harness as it starts. */
  readonly prompt?: string;
  /** The draft this session was composed in: the session takes its ID and the draft is removed. */
  readonly draft_id?: string;
  readonly cols?: number;
  readonly rows?: number;
}

export interface ImportSessionInput {
  readonly project_id: string;
  readonly profile: string;
  readonly native_session_id: string;
  readonly title?: string;
  readonly cwd?: string | null;
  readonly git_branch?: string | null;
  readonly transcript_path?: string | null;
  readonly created_at?: number | null;
  readonly last_activity_at?: number | null;
  readonly settled?: boolean;
  readonly resume?: boolean;
  readonly cols?: number;
  readonly rows?: number;
}

export interface ImportBatchItemInput {
  readonly profile: string;
  readonly native_session_id: string;
  readonly title?: string;
  readonly cwd?: string | null;
  readonly git_branch?: string | null;
  readonly transcript_path?: string | null;
  readonly created_at?: number | null;
  readonly last_activity_at?: number | null;
}

export interface ImportBatchInput {
  readonly project_id: string;
  readonly settled: boolean;
  readonly items: readonly ImportBatchItemInput[];
}

export interface ImportableSessionsQuery {
  readonly profile?: string;
  readonly allDirs?: boolean;
  readonly limit?: number;
}

export interface UpdateSessionInput {
  readonly title?: string;
  readonly settled?: boolean;
  readonly cascade_children?: boolean;
}

/** A settings change; an absent key is left as it is, `null` clears it. */
export interface ProjectPatchInput {
  readonly name?: string;
  readonly default_profile?: string | null;
  readonly layout?: WorkspaceLayout | null;
  readonly base_branches?: readonly string[];
  readonly actions?: readonly ProjectAction[];
  readonly launch_args?: ProjectLaunchArgs;
  readonly project_context?: { readonly folders: readonly ProjectFolder[] };
  readonly codex_context?: readonly CodexContextSource[];
  readonly env?: Readonly<Record<string, string>>;
}

export interface CreateCompanionTerminalInput {
  readonly cwd?: string;
  readonly title?: string;
  readonly command?: string;
  readonly cols?: number;
  readonly rows?: number;
}

export interface RunProjectActionInput {
  readonly session_id?: string;
}
