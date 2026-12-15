import type { ProjectFolder, FolderInfo, ContextReport } from './folder-types';
export type * from './folder-types';
import type { DraftRecord, DraftServerEvent } from './draft-types';
import type {
  ModelCatalog,
  PreferencesServerEvent,
  PreferencesView,
  SessionUiServerState,
  WorkbenchState,
} from './preferences-types';
import type { ProjectAction } from './preview-types';
import type { ProfilePublic, ProfileUpdateServerEvent, ProfileUpdateView } from './profile-types';

export type HarnessKind = 'claude' | 'codex' | 'agy' | 'pi' | 'shell';
/** Harnesses a project can attach extra CLI arguments to; shells take none. */
export type LaunchHarness = Exclude<HarnessKind, 'shell'>;
export type ProjectLaunchArgs = Readonly<Partial<Record<LaunchHarness, readonly string[]>>>;
export type HookMode = 'none' | 'ephemeral_cli' | 'project_local';
export type SessionKind = 'interactive' | 'delegated' | 'external';
export type SessionStatus = 'starting' | 'working' | 'waiting' | 'idle' | 'settled' | 'error';
export type DelegationState = 'queued' | 'running' | 'replied' | 'failed' | 'cancelled';
export type TitleSource = 'auto' | 'user';
export type FileSource = 'hook' | 'cli_open' | 'terminal_link';
export type PreviewKind = 'html' | 'markdown' | 'image' | 'code' | 'binary';
export type MainView = 'overview' | 'terminal' | 'settings' | 'search' | 'draft' | 'usage';
export type RailMode = 'flat' | 'grouped';
export type ProjectBadgeTone = 'info' | 'accent' | 'ok' | 'warn';
export type SettingsTab = 'projects' | 'profiles' | 'terminal' | 'general';
export type WorkspaceLayout = 'single' | 'wrapper';
export type SessionDisplayMode = 'terminal' | 'transcript';
export type TerminalRenderer = 'dom' | 'webgl';

export interface ProjectRecord {
  readonly id: string;
  readonly name: string;
  readonly root_path: string;
  readonly default_profile: string | null;
  readonly archived: boolean;
  readonly created_at: number;
  readonly updated_at: number;
  /** The layout chosen in Settings; `null` means detected (see ProjectSettingsView). */
  readonly layout: WorkspaceLayout | null;
  readonly base_branches: readonly string[];
  readonly actions: readonly ProjectAction[];
}

export interface CodexContextSource {
  readonly root: string;
  readonly guide: string | null;
  readonly skills: string | null;
}

export interface ProjectSettingsView {
  readonly project_context: { readonly folders: readonly ProjectFolder[] };
  readonly folder_info: readonly FolderInfo[];
  readonly context_reports: Readonly<Record<string, readonly ContextReport[]>>;
  readonly project: ProjectRecord;
  /** In effect: the stored choice, else detected. */
  readonly layout: WorkspaceLayout;
  readonly layout_detected: WorkspaceLayout;
  readonly base_branches: readonly string[];
  readonly actions: readonly ProjectAction[];
  readonly launch_args: ProjectLaunchArgs;
  readonly codex_context: readonly CodexContextSource[];
  readonly env: Readonly<Record<string, string>>;
}

export interface DelegationSummary {
  readonly state: DelegationState;
  readonly prompt: string;
  readonly result_summary: string | null;
  readonly last_message: string | null;
  readonly replied_seq: number | null;
  readonly queued_messages: number;
  readonly user_stepped_in: boolean;
  readonly started_at: number;
  readonly finished_at: number | null;
}

export interface DelegationMessageRecord {
  readonly id: number;
  readonly session_id: string;
  readonly seq: number;
  readonly body: string;
  readonly created_at: number;
  readonly delivered_at: number | null;
  readonly delivered_via: string | null;
}

export interface DelegationRunView {
  readonly run_id: string;
  readonly parent_session_id: string | null;
  readonly project_id: string;
  readonly profile_name: string;
  readonly harness: HarnessKind;
  readonly title: string;
  readonly session_status: SessionStatus;
  readonly pty_alive: boolean;
  readonly state: DelegationState;
  readonly prompt: string;
  readonly model_override: string | null;
  readonly effort_override: string | null;
  readonly result_summary: string | null;
  readonly last_message: string | null;
  readonly replied_seq: number | null;
  readonly latest_seq: number;
  readonly queued_messages: number;
  readonly user_stepped_in: boolean;
  readonly exit_code: number | null;
  readonly error_message: string | null;
  readonly transcript_path: string | null;
  readonly started_at: number;
  readonly finished_at: number | null;
  readonly messages: readonly DelegationMessageRecord[];
}

export interface SendDelegationMessageResp {
  readonly run_id: string;
  readonly seq: number;
  readonly state: DelegationState;
  readonly delivery: string;
}

export interface SessionView {
  readonly id: string;
  readonly project_id: string;
  readonly profile_name: string;
  readonly harness: HarnessKind;
  readonly kind: SessionKind;
  readonly parent_session_id: string | null;
  readonly title: string;
  readonly title_source: TitleSource;
  readonly status: SessionStatus;
  readonly cwd: string;
  readonly git_branch: string | null;
  readonly git_dirty_files: number | null;
  readonly git_insertions: number | null;
  readonly git_deletions: number | null;
  readonly native_session_id: string | null;
  readonly transcript_path: string | null;
  readonly exit_code: number | null;
  readonly error_message: string | null;
  readonly created_at: number;
  readonly updated_at: number;
  readonly last_activity_at: number;
  readonly settled_at: number | null;
  readonly pty_alive: boolean;
  readonly delegation: DelegationSummary | null;
  /** Live harness-managed subagents currently running inside this session. */
  readonly active_subagents?: number;
  /** Set while the session's last compaction has had no prompt or reply after it. */
  readonly compacted_at?: number;
  /** A wrapper-workspace session's own work (its git_* fields are cleared there). See docs/workspaces.md. */
  readonly work?: SessionWork;
  /** The session's pull requests, open ones first, once fetched. */
  readonly prs?: readonly PullRequest[];
  /** Server-owned one-shot "Done" attention badge. */
  readonly unread_done?: boolean;
  /** `last_activity_at` timestamp for which the prompt-cache expiry warning was dismissed. */
  readonly cache_warning_dismissed_at?: number | null;
  /** CLI version captured in memory when the live PTY started. */
  readonly spawned_version?: string | null;
}

/** A pull request read through `gh`. */
export interface PullRequest {
  /** `owner/name`. */
  readonly repo: string;
  readonly number: number;
  readonly title: string;
  readonly url: string;
  readonly state: 'open' | 'draft' | 'merged' | 'closed';
  readonly checks: 'passing' | 'failing' | 'pending' | 'none';
  readonly review: 'approved' | 'changes_requested' | 'review_required' | null;
  readonly head_branch: string;
  /** The branch it merges into; the daemon compares the head branch's work against it. */
  readonly base_branch?: string | null;
  readonly updated_at: string;
  /** `true` for the session's own branch or an authored PR; `false` for another author's PR mentioned in transcript. */
  readonly own: boolean;
}

/** One line of a wrapper-workspace session's own work: its latest task, how many others, and the totals. */
export interface SessionWork {
  readonly label: string;
  readonly extra: number;
  readonly files: number;
  readonly insertions: number;
  readonly deletions: number;
  readonly probed_at: number;
}

export interface SessionFileRecord {
  readonly id: number;
  readonly session_id: string;
  readonly path: string;
  readonly rel_path: string | null;
  readonly source: FileSource;
  readonly tool_name: string | null;
  readonly line: number | null;
  readonly first_seen_at: number;
  readonly last_seen_at: number;
}

export interface ProjectProviderStatus {
  readonly harness: HarnessKind;
  readonly mode: HookMode;
  readonly ready: boolean;
  readonly installed: boolean;
  readonly stale: boolean;
  readonly path: string | null;
  readonly git_tracked: boolean;
  readonly detail: string;
}

export interface ProjectHooksView {
  readonly project_id: string;
  readonly providers: readonly ProjectProviderStatus[];
}

export interface ImportableSession {
  readonly native_session_id: string;
  readonly harness: HarnessKind;
  readonly profile_name: string;
  readonly title: string;
  readonly preview: string | null;
  readonly cwd: string | null;
  readonly git_branch: string | null;
  readonly transcript_path: string | null;
  readonly message_count: number | null;
  readonly created_at: number | null;
  readonly updated_at: number;
  readonly active_externally: boolean;
  readonly matches_project: boolean;
  readonly already_imported_session_id: string | null;
  readonly already_imported_settled: boolean;
}

export interface ImportableSessionsResponse {
  readonly project_id: string;
  readonly project_root: string;
  readonly total_available: number;
  readonly sessions: readonly ImportableSession[];
}

export interface ImportBatchResult {
  readonly imported: readonly SessionView[];
  readonly created_count: number;
  readonly existing_count: number;
  readonly skipped_count: number;
}

export interface UiPublic {
  readonly theme: string;
  readonly register: string;
  readonly font_size: number;
  readonly font_family: string;
  readonly line_height: number;
  readonly renderer: string;
}

export interface BootstrapResponse {
  readonly version: string;
  readonly config_path: string;
  readonly ui: UiPublic;
  readonly preferences?: PreferencesView;
  readonly workbench_state?: WorkbenchState;
  readonly session_ui?: Readonly<Record<string, SessionUiServerState>>;
  readonly model_catalog?: ModelCatalog;
  readonly profiles: readonly ProfilePublic[];
  readonly projects: readonly ProjectRecord[];
  readonly project_hooks: Readonly<Record<string, readonly ProjectProviderStatus[]>>;
  readonly sessions: readonly SessionView[];
  readonly drafts?: readonly DraftRecord[];
  readonly profile_updates?: readonly ProfileUpdateView[];
}

export type ServerEvent =
  | DraftServerEvent
  | PreferencesServerEvent
  | ProfileUpdateServerEvent
  | { readonly type: 'session.upsert'; readonly session: SessionView }
  | { readonly type: 'sessions.refresh' }
  | { readonly type: 'session.removed'; readonly session_id: string }
  | { readonly type: 'project.upsert'; readonly project: ProjectRecord }
  | { readonly type: 'project.removed'; readonly project_id: string }
  | { readonly type: 'profile.upsert'; readonly profile: ProfilePublic }
  | { readonly type: 'profile.removed'; readonly name: string }
  | {
      readonly type: 'project.hooks_updated';
      readonly project_id: string;
      readonly providers: readonly ProjectProviderStatus[];
    }
  | { readonly type: 'session.file_added'; readonly session_id: string; readonly file: SessionFileRecord }
  | { readonly type: 'session.file_removed'; readonly session_id: string; readonly file_id: number }
  | { readonly type: 'session.files_cleared'; readonly session_id: string }
  | { readonly type: 'preview.open'; readonly session_id: string; readonly path: string; readonly line: number | null }
  | { readonly type: 'preview.file_changed'; readonly path: string; readonly mtime_ms: number }
  | {
      readonly type: 'delegation.updated';
      readonly session_id: string;
      readonly parent_session_id: string | null;
      readonly state: DelegationState;
      readonly status: SessionStatus;
      readonly result_summary: string | null;
      readonly queued_messages: number;
      readonly user_stepped_in: boolean;
      readonly finished_at: number | null;
    }
  | { readonly type: 'usage.updated' };

export type PtyServerControl =
  | { readonly type: 'replay_start'; readonly cols: number; readonly rows: number; readonly truncated: boolean }
  | { readonly type: 'replay_end' }
  | { readonly type: 'closed'; readonly reason: string };

export interface ProjectGroup {
  readonly project: ProjectRecord;
  readonly sessions: readonly SessionView[];
}

export interface TerminalPrefs {
  readonly fontFamily: string;
  readonly fontSize: number;
  readonly lineHeight: number;
  readonly renderer: TerminalRenderer;
}

export type { AttachPathsResult, DraftAttachment, DraftInput, DraftRecord, DraftServerEvent } from './draft-types';
export type {
  EffortChoice,
  ModelCatalog,
  ModelChoice,
  PreferencesPatch,
  PreferencesServerEvent,
  PreferencesView,
  RegisterPreference,
  SessionUiServerPatch,
  SessionUiServerState,
  TerminalPreferences,
  TerminalRendererPreference,
  ThemePreference,
  WideLayoutPreference,
  WorkbenchState,
  WorkbenchStatePatch,
} from './preferences-types';
export type {
  CacheWarningRule,
  CheckBinaryResponse,
  ProfileDetails,
  ProfilePreset,
  ProfilePublic,
  ProfileUpdateServerEvent,
  ProfileUpdateState,
  ProfileUpdateView,
  ProfileVersionUpdate,
  RefreshVersionsResponse,
} from './profile-types';
export type {
  CompactionBlock,
  TranscriptBlock,
  TranscriptDocument,
  TranscriptItem,
  TranscriptRole,
} from './transcript-types';
export type {
  BrowseFsResponse,
  CompanionTerminalView,
  DiffMode,
  DiffWorkspaceTab,
  EventsClientControl,
  FileWorkspaceTab,
  FsEntry,
  FsRootShortcut,
  GitChangedFile,
  GitFileDiff,
  GitRepoChangesReport,
  OpenPreviewOptions,
  OpenPreviewResponse,
  PickFolderResponse,
  PreviewFileResponse,
  ProjectAction,
  ProjectActionMode,
  ProjectActionRunResult,
  ProjectTreeResponse,
  SessionChangesResponse,
  SessionRepoEntry,
  TerminalWorkspaceTab,
  TreeEntry,
  WorkspaceTab,
} from './preview-types';
