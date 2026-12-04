/* oxlint-disable typescript/prefer-readonly-parameter-types -- mutates reactive WorkbenchStore state on ServerEvent */
import type { ApiClient, CreateProjectInput, CreateSessionInput, ImportBatchInput, ImportSessionInput } from './api';
import { openEventSocket } from './events';
import type { PreviewWatchClient } from './preview-watch';
import { applyPreferencesEvent, hydrateBootstrapPreferences, type PreferencesHost } from './store-preferences';
import {
  mergeSessions,
  normalizePathKey,
  omitKey,
  upsertProfile,
  upsertProject,
  upsertSession,
  upsertSessionFile,
} from './store-helpers';
import type {
  BootstrapResponse,
  DraftRecord,
  ImportBatchResult,
  MainView,
  ProfilePublic,
  ProfileUpdateView,
  ProjectProviderStatus,
  ProjectRecord,
  ServerEvent,
  SessionDisplayMode,
  SessionFileRecord,
  SessionView,
  UiPublic,
} from './types';

export interface BootstrapStoreState {
  version: string;
  configPath: string;
  ui: UiPublic;
  profiles: readonly ProfilePublic[];
  projects: readonly ProjectRecord[];
  projectHooks: Readonly<Record<string, readonly ProjectProviderStatus[]>>;
  sessions: readonly SessionView[];
  selectedSessionId: string | null;
  sessionFiles: readonly SessionFileRecord[];
  view: MainView;
  error: string | null;
}

export function removeSessionFromState(state: BootstrapStoreState, sessionId: string): void {
  state.sessions = state.sessions.filter((item) => item.id !== sessionId);
  if (state.selectedSessionId === sessionId) {
    state.selectedSessionId = null;
    state.sessionFiles = [];
    if (state.view === 'terminal') state.view = 'overview';
  }
}

export function applyBootstrapSnapshot(state: BootstrapStoreState, data: BootstrapResponse): void {
  state.version = data.version;
  state.configPath = data.config_path;
  state.ui = data.ui;
  state.profiles = data.profiles;
  state.projects = data.projects;
  state.projectHooks = data.project_hooks;
  state.sessions = data.sessions;
  state.error = null;
  if (state.selectedSessionId !== null && !data.sessions.some((s) => s.id === state.selectedSessionId)) {
    state.selectedSessionId = null;
    state.sessionFiles = [];
    if (state.view === 'terminal') state.view = 'overview';
  }
}

export interface EventStoreState {
  profiles: readonly ProfilePublic[];
  sessions: readonly SessionView[];
  projects: readonly ProjectRecord[];
  projectHooks: Readonly<Record<string, readonly ProjectProviderStatus[]>>;
  sessionFiles: readonly SessionFileRecord[];
  previewRevisions: Readonly<Record<string, number>>;
  previewJumpSeq: number;
  delegationRevision: number;
  readonly selectedSessionId: string | null;
}

export interface EventStoreActions {
  readonly removeSession: (sessionId: string) => void;
  readonly refreshAll: () => void;
  readonly loadProjectHooks: (projectId: string) => void;
  readonly openPreviewTab: (sessionId: string, path: string, line: number | null) => void;
  readonly onSessionUpsert?: (prev: SessionView | undefined, next: SessionView) => void;
}

function applyDelegationUpdated(
  state: EventStoreState,
  event: Extract<ServerEvent, { readonly type: 'delegation.updated' }>,
): void {
  state.delegationRevision += 1;
  state.sessions = state.sessions.map((s) => {
    if (s.id !== event.session_id) return s;
    const base = s.delegation ?? {
      state: event.state,
      prompt: s.title,
      result_summary: null,
      last_message: null,
      replied_seq: null,
      queued_messages: 0,
      user_stepped_in: false,
      started_at: s.created_at,
      finished_at: null,
    };
    return {
      ...s,
      status: event.status,
      delegation: {
        ...base,
        state: event.state,
        result_summary: event.result_summary ?? base.result_summary,
        queued_messages: event.queued_messages,
        user_stepped_in: event.user_stepped_in,
        finished_at: event.finished_at,
      },
    };
  });
}

/** Applies an incoming `/ws/events` server event cleanly to the workbench store state. */
export function applyWorkbenchEvent(state: EventStoreState, event: ServerEvent, actions: EventStoreActions): void {
  if (event.type === 'session.upsert') {
    const prev = state.sessions.find((s) => s.id === event.session.id);
    actions.onSessionUpsert?.(prev, event.session);
    state.sessions = upsertSession(state.sessions, event.session);
  } else if (event.type === 'sessions.refresh') {
    actions.refreshAll();
  } else if (event.type === 'session.removed') {
    actions.removeSession(event.session_id);
  } else if (event.type === 'project.upsert') {
    state.projects = upsertProject(state.projects, event.project);
    if (state.projectHooks[event.project.id] === undefined) actions.loadProjectHooks(event.project.id);
  } else if (event.type === 'project.removed') {
    state.projects = state.projects.filter((p) => p.id !== event.project_id);
    state.projectHooks = omitKey(state.projectHooks, event.project_id);
  } else if (event.type === 'profile.upsert') {
    state.profiles = upsertProfile(state.profiles, event.profile);
  } else if (event.type === 'profile.removed') {
    state.profiles = state.profiles.filter((p) => p.name !== event.name);
  } else if (event.type === 'project.hooks_updated') {
    state.projectHooks = { ...state.projectHooks, [event.project_id]: event.providers };
  } else if (event.type === 'session.file_added' && state.selectedSessionId === event.session_id) {
    state.sessionFiles = upsertSessionFile(state.sessionFiles, event.file);
  } else if (event.type === 'session.file_removed' && state.selectedSessionId === event.session_id) {
    state.sessionFiles = state.sessionFiles.filter((item) => item.id !== event.file_id);
  } else if (event.type === 'session.files_cleared' && state.selectedSessionId === event.session_id) {
    state.sessionFiles = [];
  } else if (event.type === 'preview.open') {
    const sid = event.session_id === '' ? state.selectedSessionId : event.session_id;
    if (sid !== null) {
      actions.openPreviewTab(sid, event.path, event.line);
      state.previewJumpSeq += 1;
    }
  } else if (event.type === 'preview.file_changed') {
    const key = normalizePathKey(event.path);
    state.previewRevisions = { ...state.previewRevisions, [key]: event.mtime_ms || Date.now() };
  } else if (event.type === 'delegation.updated') {
    applyDelegationUpdated(state, event);
  }
}

export interface LifecycleHost
  extends BootstrapStoreState, Omit<EventStoreState, 'selectedSessionId'>, PreferencesHost {
  readonly drafts: { reset(list: readonly DraftRecord[]): void; applyEvent(event: ServerEvent): boolean };
  readonly profileUpdates: {
    reset(list: readonly ProfileUpdateView[]): void;
    applyEvent(host: BootstrapStoreState, event: ServerEvent): boolean;
  };
  readonly workflows: { refreshLight(): Promise<void>; applyEvent(event: ServerEvent): boolean };
  connected: boolean;
  loading: boolean;
  refresh(): Promise<void>;
  removeSessionById(sessionId: string): void;
  openPreviewFromEvent(sessionId: string, path: string, line: number | null): void;
}

export function startWorkbenchLifecycle(host: LifecycleHost, watch: PreviewWatchClient): () => void {
  void host.refresh();
  const handle = openEventSocket(host.api.wsEventsUrl(), {
    onConnected: (state) => {
      host.connected = state;
      if (state) watch.resync();
    },
    onEvent: (event) => {
      if (host.drafts.applyEvent(event)) return;
      if (host.profileUpdates.applyEvent(host, event)) return;
      if (host.workflows.applyEvent(event)) return;
      if (applyPreferencesEvent(host, event)) return;
      applyWorkbenchEvent(host, event, {
        removeSession: (id) => {
          host.removeSessionById(id);
        },
        refreshAll: () => void host.refresh(),
        loadProjectHooks: (id) => void loadProjectHooksInto(host.api, host, id),
        openPreviewTab: (id, path, line) => {
          host.openPreviewFromEvent(id, path, line);
        },
        onSessionUpsert: (prev, next) => {
          const viewed =
            host.view === 'terminal' && host.selectedSessionId === next.id && !document.hidden && document.hasFocus();
          host.unread.onUpsert(prev, next, viewed);
        },
      });
    },
    onReconnect: () => {
      void host.refresh();
    },
  });
  watch.attach(handle);
  const stopFocus = host.unread.bindFocusClear(() => (host.view === 'terminal' ? host.selectedSessionId : null));
  return () => {
    stopFocus();
    handle.close();
    watch.detach(handle);
  };
}

export async function refreshWorkbenchSnapshot(host: LifecycleHost): Promise<void> {
  host.loading = true;
  try {
    const data = await host.api.bootstrap();
    applyBootstrapSnapshot(host, data);
    host.drafts.reset(data.drafts ?? []);
    host.profileUpdates.reset(data.profile_updates ?? []);
    host.unread.reconcileBootstrap(data.sessions);
    hydrateBootstrapPreferences(host, data);
    void host.workflows.refreshLight();
  } catch (err) {
    host.error = err instanceof Error ? err.message : 'Failed to connect to daemon';
  } finally {
    host.loading = false;
  }
}

export async function loadSessionFilesInto(
  api: ApiClient,
  state: BootstrapStoreState,
  sessionId: string,
): Promise<void> {
  try {
    const files = await api.listSessionFiles(sessionId);
    if (state.selectedSessionId === sessionId) state.sessionFiles = files;
  } catch {
    if (state.selectedSessionId === sessionId) state.sessionFiles = [];
  }
}

export async function loadProjectHooksInto(
  api: ApiClient,
  state: BootstrapStoreState,
  projectId: string,
): Promise<void> {
  try {
    const view = await api.getProjectHooks(projectId);
    state.projectHooks = { ...state.projectHooks, [view.project_id]: view.providers };
  } catch {
    // Next refresh or event will sync.
  }
}

export async function removeSessionFileFrom(api: ApiClient, state: BootstrapStoreState, fileId: number): Promise<void> {
  const sid = state.selectedSessionId;
  if (sid === null) return;
  await api.deleteSessionFile(sid, fileId);
  if (state.selectedSessionId === sid) state.sessionFiles = state.sessionFiles.filter((f) => f.id !== fileId);
}

export async function clearSessionFilesFrom(api: ApiClient, state: BootstrapStoreState): Promise<void> {
  const sid = state.selectedSessionId;
  if (sid === null) return;
  await api.clearSessionFiles(sid);
  if (state.selectedSessionId === sid) state.sessionFiles = [];
}

export async function toggleProjectHookIn(
  api: ApiClient,
  state: BootstrapStoreState,
  projectId: string,
  harness: ProjectProviderStatus['harness'],
  enable: boolean,
): Promise<{ readonly project_id: string; readonly providers: readonly ProjectProviderStatus[] }> {
  const view = enable
    ? await api.enableProjectHook(projectId, harness)
    : await api.removeProjectHook(projectId, harness);
  state.projectHooks = { ...state.projectHooks, [view.project_id]: view.providers };
  return view;
}

export async function resumeSessionIn(
  api: ApiClient,
  state: BootstrapStoreState & { resumingIds: ReadonlySet<string> },
  id: string,
  focus: (sessionId: string) => void,
): Promise<SessionView> {
  state.resumingIds = new Set([...state.resumingIds, id]);
  try {
    const session = await api.resumeSession(id);
    state.sessions = upsertSession(state.sessions, session);
    focus(session.id);
    return session;
  } finally {
    const next = new Set(state.resumingIds);
    next.delete(id);
    state.resumingIds = next;
  }
}

export async function settleSessionIn(
  api: ApiClient,
  state: BootstrapStoreState & {
    cascadeConfirm: { readonly kind: 'settle' | 'delete'; readonly sessionId: string } | null;
  },
  id: string,
  settled: boolean,
  cascadeChildren: boolean,
): Promise<SessionView> {
  const session = await api.updateSession(id, { settled, cascade_children: cascadeChildren });
  state.sessions = upsertSession(state.sessions, session);
  if (state.cascadeConfirm?.sessionId === id) state.cascadeConfirm = null;
  if (settled && state.selectedSessionId === id && state.view === 'terminal') state.view = 'overview';
  return session;
}

export async function killSessionIn(api: ApiClient, state: BootstrapStoreState, id: string): Promise<SessionView> {
  const session = await api.killSession(id);
  state.sessions = upsertSession(state.sessions, session);
  if (state.selectedSessionId === id && state.view === 'terminal') state.view = 'overview';
  return session;
}

export async function removeProjectFrom(api: ApiClient, state: BootstrapStoreState, id: string): Promise<void> {
  await api.deleteProject(id);
  state.projects = state.projects.filter((p) => p.id !== id);
  state.projectHooks = omitKey(state.projectHooks, id);
}

export async function renameSessionIn(
  api: ApiClient,
  state: BootstrapStoreState,
  id: string,
  title: string,
): Promise<SessionView> {
  const session = await api.updateSession(id, { title });
  state.sessions = upsertSession(state.sessions, session);
  return session;
}

export async function addProjectIn(
  api: ApiClient,
  state: BootstrapStoreState & { addProjectOpen: boolean },
  input: CreateProjectInput,
  openProject: (projectId: string) => void,
): Promise<ProjectRecord> {
  const project = await api.createProject(input);
  state.projects = upsertProject(state.projects, project);
  state.addProjectOpen = false;
  openProject(project.id);
  void loadProjectHooksInto(api, state, project.id);
  return project;
}

export async function createSessionIn(
  api: ApiClient,
  state: BootstrapStoreState,
  input: CreateSessionInput,
  focus: (id: string, mode: SessionDisplayMode) => void,
): Promise<SessionView> {
  const session = await api.createSession(input);
  state.sessions = upsertSession(state.sessions, session);
  focus(session.id, 'terminal');
  state.sessionFiles = [];
  return session;
}

export async function importSessionIn(
  api: ApiClient,
  state: BootstrapStoreState,
  input: ImportSessionInput,
  focus: (id: string, mode: SessionDisplayMode) => void,
): Promise<SessionView> {
  const session = await api.importSession(input);
  state.sessions = upsertSession(state.sessions, session);
  focus(session.id, session.pty_alive ? 'terminal' : 'transcript');
  void loadSessionFilesInto(api, state, session.id);
  return session;
}

export async function importSessionsBatchIn(
  api: ApiClient,
  state: BootstrapStoreState,
  input: ImportBatchInput,
): Promise<ImportBatchResult> {
  const result = await api.importSessionsBatch(input);
  state.sessions = mergeSessions(state.sessions, result.imported);
  return result;
}
