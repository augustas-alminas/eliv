import type {
  BootstrapResponse,
  BrowseFsResponse,
  CheckBinaryResponse,
  CompanionTerminalView,
  DelegationRunView,
  DiffMode,
  DraftInput,
  DraftRecord,
  GitFileDiff,
  HarnessKind,
  ImportBatchResult,
  ImportableSessionsResponse,
  OpenPreviewResponse,
  PickFolderResponse,
  PreviewFileResponse,
  ProfileDetails,
  ProfilePreset,
  ProfilePublic,
  ProjectActionRunResult,
  ProjectHooksView,
  ProjectRecord,
  ProjectSettingsView,
  ProjectTreeResponse,
  SendDelegationMessageResp,
  SessionChangesResponse,
  SessionFileRecord,
  SessionRepoEntry,
  SessionView,
} from './types';
import type { AnchoredTranscript, SearchResponse, TranscriptWindow } from './search.svelte';
import type {
  CreateCompanionTerminalInput,
  CreateProfileInput,
  CreateProjectInput,
  CreateSessionInput,
  ImportBatchInput,
  ImportableSessionsQuery,
  ImportSessionInput,
  OpenInEditorInput,
  OpenPreviewInput,
  ProjectPatchInput,
  RequestOptions,
  RevealInExplorerInput,
  RunProjectActionInput,
  UpdateProfileInput,
  UpdateSessionInput,
} from './api-inputs';
import { defaultBaseUrl, requestJson, requestVoid, toWsBase } from './api-transport';
import { AttachmentsApi } from './attachments-api';
import { PreferencesApi } from './preferences-api';
import { ProfileUpdatesApi } from './profile-updates-api';
import { UsageApi } from './usage-api';

export type * from './api-inputs';

/** Transport client isolated to HTTP + WebSocket so web/PWA and a future Tauri shell share one boundary. */
export class ApiClient {
  readonly #baseUrl: string;
  readonly prefs: PreferencesApi;
  readonly profileUpdates: ProfileUpdatesApi;
  readonly attachments: AttachmentsApi;
  readonly usage: UsageApi;

  constructor(baseUrl: string = defaultBaseUrl()) {
    this.#baseUrl = baseUrl.replace(/\/+$/u, '');
    this.prefs = new PreferencesApi(this.#baseUrl);
    this.profileUpdates = new ProfileUpdatesApi(this.#baseUrl);
    this.attachments = new AttachmentsApi(this.#baseUrl);
    this.usage = new UsageApi(this.#baseUrl);
  }

  wsEventsUrl(): string {
    return `${toWsBase(this.#baseUrl)}/ws/events`;
  }

  wsPtyUrl(sessionId: string): string {
    return `${toWsBase(this.#baseUrl)}/ws/pty/${encodeURIComponent(sessionId)}`;
  }

  bootstrap(): Promise<BootstrapResponse> {
    return this.#json<BootstrapResponse>('/api/bootstrap');
  }

  listProfiles(): Promise<readonly ProfilePublic[]> {
    return this.#json<readonly ProfilePublic[]>('/api/profiles');
  }

  listProfilePresets(): Promise<readonly ProfilePreset[]> {
    return this.#json<readonly ProfilePreset[]>('/api/profiles/presets');
  }

  checkBinary(binary: string, harness?: HarnessKind): Promise<CheckBinaryResponse> {
    const params = new URLSearchParams({ binary });
    if (harness !== undefined) params.set('harness', harness);
    return this.#json<CheckBinaryResponse>(`/api/profiles/check-binary?${params.toString()}`);
  }

  getProfile(name: string): Promise<ProfileDetails> {
    return this.#json<ProfileDetails>(`/api/profiles/${encodeURIComponent(name)}`);
  }

  createProfile(input: CreateProfileInput): Promise<ProfileDetails> {
    return this.#json<ProfileDetails>('/api/profiles', { method: 'POST', body: JSON.stringify(input) });
  }

  updateProfile(name: string, patch: UpdateProfileInput): Promise<ProfileDetails> {
    return this.#json<ProfileDetails>(`/api/profiles/${encodeURIComponent(name)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  async deleteProfile(name: string): Promise<void> {
    await this.#void(`/api/profiles/${encodeURIComponent(name)}`, { method: 'DELETE' });
  }

  browseFs(path?: string): Promise<BrowseFsResponse> {
    const query = path === undefined || path === '' ? '' : `?path=${encodeURIComponent(path)}`;
    return this.#json<BrowseFsResponse>(`/api/fs/browse${query}`);
  }

  pickFolder(): Promise<PickFolderResponse> {
    return this.#json<PickFolderResponse>('/api/fs/pick-folder', { method: 'POST' });
  }

  getProjectHooks(projectId: string): Promise<ProjectHooksView> {
    return this.#json<ProjectHooksView>(`/api/projects/${encodeURIComponent(projectId)}/hooks`);
  }

  enableProjectHook(projectId: string, harness: HarnessKind): Promise<ProjectHooksView> {
    return this.#json<ProjectHooksView>(
      `/api/projects/${encodeURIComponent(projectId)}/hooks/${encodeURIComponent(harness)}`,
      { method: 'POST' },
    );
  }

  removeProjectHook(projectId: string, harness: HarnessKind): Promise<ProjectHooksView> {
    return this.#json<ProjectHooksView>(
      `/api/projects/${encodeURIComponent(projectId)}/hooks/${encodeURIComponent(harness)}`,
      { method: 'DELETE' },
    );
  }

  createProject(input: CreateProjectInput): Promise<ProjectRecord> {
    return this.#json<ProjectRecord>('/api/projects', { method: 'POST', body: JSON.stringify(input) });
  }

  listProjects(includeArchived: boolean): Promise<readonly ProjectRecord[]> {
    return this.#json<readonly ProjectRecord[]>(`/api/projects?include_archived=${String(includeArchived)}`);
  }

  getProjectSettings(id: string): Promise<ProjectSettingsView> {
    return this.#json<ProjectSettingsView>(`/api/projects/${encodeURIComponent(id)}/settings`);
  }

  updateProject(id: string, patch: ProjectPatchInput): Promise<ProjectSettingsView> {
    const body = JSON.stringify(patch);
    return this.#json<ProjectSettingsView>(`/api/projects/${encodeURIComponent(id)}`, { method: 'PATCH', body });
  }

  runProjectAction(
    projectId: string,
    actionId: string,
    input?: RunProjectActionInput,
  ): Promise<ProjectActionRunResult> {
    return this.#json<ProjectActionRunResult>(
      `/api/projects/${encodeURIComponent(projectId)}/actions/${encodeURIComponent(actionId)}/run`,
      { method: 'POST', body: JSON.stringify(input ?? {}) },
    );
  }

  async deleteProject(id: string): Promise<void> {
    await this.#void(`/api/projects/${encodeURIComponent(id)}`, { method: 'DELETE' });
  }

  createSession(input: CreateSessionInput): Promise<SessionView> {
    return this.#json<SessionView>('/api/sessions', { method: 'POST', body: JSON.stringify(input) });
  }

  /** Creates a draft, or with `id` replaces what it holds. */
  saveDraft(input: DraftInput, id?: string): Promise<DraftRecord> {
    const path = id === undefined ? '/api/drafts' : `/api/drafts/${encodeURIComponent(id)}`;
    return this.#json<DraftRecord>(path, { method: id === undefined ? 'POST' : 'PATCH', body: JSON.stringify(input) });
  }

  async deleteDraft(id: string): Promise<void> {
    await this.#void(`/api/drafts/${encodeURIComponent(id)}`, { method: 'DELETE' });
  }

  listImportableSessions(projectId: string, opts?: ImportableSessionsQuery): Promise<ImportableSessionsResponse> {
    const params = new URLSearchParams();
    if (opts?.profile !== undefined && opts.profile !== '' && opts.profile !== 'all') {
      params.set('profile', opts.profile);
    }
    if (opts?.allDirs === true) params.set('all_dirs', 'true');
    if (opts?.limit !== undefined) params.set('limit', String(opts.limit));
    const qs = params.toString();
    const suffix = qs === '' ? '' : `?${qs}`;
    return this.#json<ImportableSessionsResponse>(`/api/projects/${encodeURIComponent(projectId)}/importable${suffix}`);
  }

  importSession(input: ImportSessionInput): Promise<SessionView> {
    return this.#json<SessionView>('/api/sessions/import', { method: 'POST', body: JSON.stringify(input) });
  }

  importSessionsBatch(input: ImportBatchInput): Promise<ImportBatchResult> {
    return this.#json<ImportBatchResult>('/api/sessions/import-batch', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }

  updateSession(id: string, input: UpdateSessionInput): Promise<SessionView> {
    return this.#json<SessionView>(`/api/sessions/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(input),
    });
  }

  resumeSession(id: string, size?: { readonly cols: number; readonly rows: number }): Promise<SessionView> {
    return this.#json<SessionView>(`/api/sessions/${encodeURIComponent(id)}/resume`, {
      method: 'POST',
      body: JSON.stringify(size ?? {}),
    });
  }

  killSession(id: string): Promise<SessionView> {
    return this.#json<SessionView>(`/api/sessions/${encodeURIComponent(id)}/kill`, {
      method: 'POST',
    });
  }

  refreshPrs(force = false): Promise<{ readonly started: boolean }> {
    return this.#json('/api/prs/refresh', { method: 'POST', body: JSON.stringify({ force }) });
  }

  refreshSessionPrs(id: string, force = false): Promise<{ readonly started: boolean }> {
    const body = JSON.stringify({ force });
    return this.#json(`/api/sessions/${encodeURIComponent(id)}/prs/refresh`, { method: 'POST', body });
  }

  async deleteSession(id: string): Promise<void> {
    await this.#void(`/api/sessions/${encodeURIComponent(id)}`, { method: 'DELETE' });
  }

  listSessionFiles(id: string): Promise<readonly SessionFileRecord[]> {
    return this.#json<readonly SessionFileRecord[]>(`/api/sessions/${encodeURIComponent(id)}/files`);
  }

  async deleteSessionFile(sessionId: string, fileId: number): Promise<void> {
    await this.#void(`/api/sessions/${encodeURIComponent(sessionId)}/files/${String(fileId)}`, { method: 'DELETE' });
  }

  async clearSessionFiles(sessionId: string): Promise<void> {
    await this.#void(`/api/sessions/${encodeURIComponent(sessionId)}/files`, { method: 'DELETE' });
  }

  listSessionTerminals(sessionId: string): Promise<readonly CompanionTerminalView[]> {
    return this.#json<readonly CompanionTerminalView[]>(`/api/sessions/${encodeURIComponent(sessionId)}/terminals`);
  }

  createSessionTerminal(sessionId: string, input?: CreateCompanionTerminalInput): Promise<CompanionTerminalView> {
    return this.#json<CompanionTerminalView>(`/api/sessions/${encodeURIComponent(sessionId)}/terminals`, {
      method: 'POST',
      body: JSON.stringify(input ?? {}),
    });
  }

  async deleteSessionTerminal(sessionId: string, ptyId: string): Promise<void> {
    await this.#void(`/api/sessions/${encodeURIComponent(sessionId)}/terminals/${encodeURIComponent(ptyId)}`, {
      method: 'DELETE',
    });
  }

  getProjectTree(
    projectId: string,
    dir = '',
    showAll = false,
    opts?: { readonly root?: string | null; readonly sessionId?: string },
  ): Promise<ProjectTreeResponse> {
    const params = new URLSearchParams();
    if (dir !== '') params.set('dir', dir);
    if (showAll) params.set('show_all', 'true');
    if (opts?.root !== undefined && opts.root !== null && opts.root !== '') params.set('root', opts.root);
    if (opts?.sessionId !== undefined && opts.sessionId !== '') params.set('session_id', opts.sessionId);
    const qs = params.toString();
    const suffix = qs === '' ? '' : `?${qs}`;
    return this.#json<ProjectTreeResponse>(`/api/projects/${encodeURIComponent(projectId)}/tree${suffix}`);
  }

  listSessionRepos(sessionId: string): Promise<readonly SessionRepoEntry[]> {
    return this.#json<readonly SessionRepoEntry[]>(`/api/sessions/${encodeURIComponent(sessionId)}/repos`);
  }

  addSessionRepo(sessionId: string, path: string): Promise<SessionRepoEntry> {
    return this.#json<SessionRepoEntry>(`/api/sessions/${encodeURIComponent(sessionId)}/repos`, {
      method: 'POST',
      body: JSON.stringify({ path }),
    });
  }

  /** Without `mode` the daemon picks the layout's default (Branch in a wrapper, Working in a single repo). */
  getSessionChanges(sessionId: string, mode?: DiffMode): Promise<SessionChangesResponse> {
    const query = mode === undefined ? '' : `?${new URLSearchParams({ mode }).toString()}`;
    return this.#json<SessionChangesResponse>(`/api/sessions/${encodeURIComponent(sessionId)}/changes${query}`);
  }

  getSessionDiff(
    sessionId: string,
    relPath: string,
    opts?: { readonly repo?: string; readonly mode?: DiffMode; readonly base?: string | null },
  ): Promise<GitFileDiff> {
    const params = new URLSearchParams({ path: relPath });
    if (opts?.repo !== undefined && opts.repo !== '') params.set('repo', opts.repo);
    if (opts?.mode !== undefined) params.set('mode', opts.mode);
    if (opts?.base !== undefined && opts.base !== null && opts.base !== '') params.set('base', opts.base);
    return this.#json<GitFileDiff>(`/api/sessions/${encodeURIComponent(sessionId)}/diff?${params.toString()}`);
  }

  listDelegations(parentSessionId?: string): Promise<readonly DelegationRunView[]> {
    const suffix =
      parentSessionId === undefined || parentSessionId === '' ? '' : `?parent=${encodeURIComponent(parentSessionId)}`;
    return this.#json<readonly DelegationRunView[]>(`/api/delegations${suffix}`);
  }

  getDelegation(id: string): Promise<DelegationRunView> {
    return this.#json<DelegationRunView>(`/api/delegations/${encodeURIComponent(id)}`);
  }

  sendDelegationMessage(id: string, body: string): Promise<SendDelegationMessageResp> {
    return this.#json<SendDelegationMessageResp>(`/api/delegations/${encodeURIComponent(id)}/messages`, {
      method: 'POST',
      body: JSON.stringify({ body }),
    });
  }

  cancelDelegation(id: string): Promise<DelegationRunView> {
    return this.#json<DelegationRunView>(`/api/delegations/${encodeURIComponent(id)}/cancel`, {
      method: 'POST',
      body: '{}',
    });
  }

  getTranscript(id: string, opts: TranscriptWindow = {}): Promise<AnchoredTranscript> {
    const params = new URLSearchParams();
    for (const [key, value] of Object.entries(opts)) params.set(key, String(value));
    const qs = params.toString();
    const suffix = qs === '' ? '' : `?${qs}`;
    return this.#json<AnchoredTranscript>(`/api/sessions/${encodeURIComponent(id)}/transcript${suffix}`);
  }

  replyImages(id: string): Promise<readonly string[]> {
    return this.#json<readonly string[]>(`/api/sessions/${encodeURIComponent(id)}/reply-images`);
  }

  searchTranscripts(query: string, limit: number): Promise<SearchResponse> {
    return this.#json<SearchResponse>(
      `/api/search?${new URLSearchParams({ q: query, limit: String(limit) }).toString()}`,
    );
  }

  openPreview(input: OpenPreviewInput): Promise<OpenPreviewResponse> {
    return this.#json<OpenPreviewResponse>('/api/preview/open', { method: 'POST', body: JSON.stringify(input) });
  }

  getPreviewFile(path: string, sessionId?: string, baseFile?: string | null): Promise<PreviewFileResponse> {
    const params = new URLSearchParams({ path });
    if (sessionId !== undefined && sessionId !== '') params.set('session_id', sessionId);
    if (baseFile !== undefined && baseFile !== null && baseFile !== '') params.set('base_file', baseFile);
    return this.#json<PreviewFileResponse>(`/api/preview/file?${params.toString()}`);
  }

  previewRawUrl(path: string, sessionId?: string, version?: number): string {
    const params = new URLSearchParams({ path, raw: 'true' });
    if (sessionId !== undefined && sessionId !== '') params.set('session_id', sessionId);
    if (version !== undefined && version > 0) params.set('v', String(version));
    return `${this.#baseUrl}/api/preview/file?${params.toString()}`;
  }

  async openInEditor(input: OpenInEditorInput): Promise<void> {
    await this.#void('/api/preview/open-in-editor', { method: 'POST', body: JSON.stringify(input) });
  }

  async revealInExplorer(input: RevealInExplorerInput): Promise<void> {
    await this.#void('/api/preview/reveal', { method: 'POST', body: JSON.stringify(input) });
  }

  #json<T>(path: string, options?: RequestOptions): Promise<T> {
    return requestJson<T>(this.#baseUrl, path, options);
  }

  #void(path: string, options?: RequestOptions): Promise<void> {
    return requestVoid(this.#baseUrl, path, options);
  }
}
