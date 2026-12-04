/* oxlint-disable prefer-readonly-parameter-types -- live rune store holding DOM resize and WebSocket lifecycles */
import {
  ApiClient,
  type CreateProjectInput,
  type CreateSessionInput,
  type ImportBatchInput,
  type ImportSessionInput,
} from './api';
import { CacheWarningStore } from './cache-warnings.svelte';
import { CompanionActionsStore, type ActionToastSink, type OpenSideTerminalOptions } from './companion-actions.svelte';
import { DraftsStore } from './drafts.svelte';
import * as layout from './layout';
import { PreviewWatchClient } from './preview-watch';
import { ProfileUpdatesStore } from './profile-updates.svelte';
import { SearchStore } from './search.svelte';
import { SessionActivityStore } from './session-activity.svelte';
import * as uiState from './session-state';
import { DEFAULT_COLLAPSED_SECTIONS, type SidebarSectionId } from './sidebar-sections';
import * as se from './store-events';
import * as helpers from './store-helpers';
import * as sp from './store-preferences';
import { TerminalPrefsStore } from './terminal-prefs.svelte';
import type * as t from './types';
import { UnreadDoneStore } from './unread-done.svelte';
import { computeWorkbenchLayout, type SheetPaneId, type WorkbenchLayoutResult } from './workbench-layout';

export class WorkbenchStore {
  readonly api: ApiClient;
  readonly termPrefs = new TerminalPrefsStore();
  readonly unread = new UnreadDoneStore();
  readonly cacheWarnings = new CacheWarningStore();
  readonly search = new SearchStore();
  readonly companions = new CompanionActionsStore();
  readonly activity: SessionActivityStore;
  readonly drafts: DraftsStore;
  readonly profileUpdates: ProfileUpdatesStore;
  readonly #watch = new PreviewWatchClient();

  version = $state('');
  configPath = $state('');
  ui = $state<t.UiPublic>({ ...helpers.DEFAULT_UI_PUBLIC });
  profiles = $state.raw<readonly t.ProfilePublic[]>([]);
  projects = $state.raw<readonly t.ProjectRecord[]>([]);
  projectHooks = $state.raw<Readonly<Record<string, readonly t.ProjectProviderStatus[]>>>({});
  sessions = $state.raw<readonly t.SessionView[]>([]);
  sessionFiles = $state.raw<readonly t.SessionFileRecord[]>([]);
  previewRevisions = $state.raw<Readonly<Record<string, number>>>({});
  previewJumpSeq = $state(0);
  delegationRevision = $state(0);

  view = $state<t.MainView>('overview');
  settingsTab = $state<t.SettingsTab>('projects');
  settingsProjectId = $state<string | null>(null);
  selectedSessionId = $state<string | null>(null);
  sessionUi = $state.raw<uiState.SessionUiMap>({});
  resumingIds = $state<ReadonlySet<string>>(new Set());
  connected = $state(false);
  loading = $state(true);
  error = $state<string | null>(null);

  viewportWidth = $state(globalThis.innerWidth);
  railWidth = $state(layout.RAIL_DEFAULT);
  railCustomized = $state(false);
  railCollapsed = $state(false);
  railMode = $state<t.RailMode>('flat');
  railProjectFilter = $state<string | null>(null);
  railStateFilter = $state<helpers.RailStateFilter | null>(null);
  sessionSidebarOpen = $state(globalThis.innerWidth >= 1280);
  sessionWidth = $state(layout.SESSION_DEFAULT);
  sessionCustomized = $state(false);
  sidebarCollapsed = $state<readonly SidebarSectionId[]>([...DEFAULT_COLLAPSED_SECTIONS]);
  fileTreeOpen = $state(false);
  defaultPreviewWidth = $state(layout.PREVIEW_DEFAULT);
  previewRatio = $state<number | null>(null);
  activeSheet = $state<SheetPaneId | null>(null);
  resizing = $state(false);
  waitingOpen = $state(true);
  expiringOpen = $state(true);
  workingOpen = $state(true);
  settledOpen = $state(false);
  collapsedProjects = $state<ReadonlySet<string>>(new Set());
  addProjectOpen = $state(false);
  importProjectId = $state<string | null>(null);
  cascadeConfirm = $state<{ readonly kind: 'settle' | 'delete'; readonly sessionId: string } | null>(null);

  constructor(api: ApiClient = new ApiClient()) {
    this.api = api;
    this.activity = new SessionActivityStore(api);
    this.drafts = new DraftsStore(api);
    this.profileUpdates = new ProfileUpdatesStore(api);
    sp.bindStorePersistence(this);
  }

  readonly lastProjectId = $derived(this.termPrefs.lastDraftProjectId);

  readonly selectedSession = $derived(
    this.selectedSessionId === null ? undefined : this.sessions.find((s) => s.id === this.selectedSessionId),
  );
  readonly activeSessionUi = $derived(
    this.selectedSessionId === null ? undefined : this.sessionUi[this.selectedSessionId],
  );
  readonly previewOpen = $derived(this.activeSessionUi?.previewOpen ?? false);
  readonly previewIsWide = $derived(this.activeSessionUi?.previewWide ?? false);
  readonly previewWidth = $derived(this.activeSessionUi?.previewWidth ?? this.defaultPreviewWidth);
  readonly workbenchLayout = $derived<WorkbenchLayoutResult>(
    computeWorkbenchLayout({
      viewport: this.viewportWidth,
      railOpen: !this.railCollapsed,
      railWidth: this.railWidth,
      railCustomized: this.railCustomized,
      previewOpen: this.view === 'terminal' && this.previewOpen,
      previewWidth: this.previewWidth,
      previewRatio: this.previewRatio,
      previewWide: this.previewIsWide,
      sessionOpen: this.view === 'terminal' && this.sessionSidebarOpen,
      sessionWidth: this.sessionWidth,
      sessionCustomized: this.sessionCustomized,
      activeSheet: this.activeSheet,
      fillSoloTerminal: this.termPrefs.wideLayout === 'fill',
    }),
  );
  readonly openTabs = $derived(uiState.resolveOpenTabs(this.activeSessionUi));
  readonly activeTab = $derived(uiState.resolveActiveTab(this.activeSessionUi));
  readonly fileTreeRoot = $derived(this.activeSessionUi?.treeRoot ?? null);
  readonly activePreviewFile = $derived(this.activeTab?.kind === 'file' ? this.activeTab.path : null);
  readonly activePreviewLine = $derived(this.activeTab?.kind === 'file' ? this.activeTab.line : null);
  readonly sessionMode = $derived.by((): t.SessionDisplayMode => {
    const s = this.selectedSession;
    return s === undefined || !s.pty_alive ? 'transcript' : (this.activeSessionUi?.mode ?? 'terminal');
  });

  readonly sessionById = $derived(new Map(this.sessions.map((s) => [s.id, s])));
  readonly projectById = $derived(new Map(this.projects.map((p) => [p.id, p])));
  readonly profileBadges = $derived(helpers.buildProfileBadges(this.profiles));
  readonly staleHookCount = $derived(helpers.countStaleHooks(this.projectHooks));
  readonly rootSessions = $derived(this.sessions.filter((s) => s.parent_session_id === null));
  readonly delegatedSessions = $derived(helpers.selectDelegatedSessions(this.sessions));
  readonly liveSessions = $derived(this.sessions.filter((s) => s.pty_alive));
  readonly liveSessionIds = $derived(this.sessions.filter((s) => s.pty_alive).map((s) => s.id));
  readonly waitingSessions = $derived(helpers.selectWaitingSessions(this.sessions));
  readonly workingSessions = $derived(helpers.selectWorkingSessions(this.rootSessions));
  readonly settledSessions = $derived(helpers.selectSettledSessions(this.rootSessions));
  readonly railSessions = $derived(helpers.filterByRailState(this.rootSessions, this.railStateFilter));
  readonly flatSessions = $derived(helpers.selectFlatSessions(this.railSessions, this.railProjectFilter));
  readonly projectGroups = $derived<readonly t.ProjectGroup[]>(
    helpers.groupIdleByProject(this.projects, this.railSessions),
  );
  readonly childrenByParent = $derived<ReadonlyMap<string, readonly t.SessionView[]>>(
    helpers.groupChildrenByParent(this.sessions),
  );

  start(): () => void {
    return se.startWorkbenchLifecycle(this, this.#watch);
  }
  refresh(): Promise<void> {
    return se.refreshWorkbenchSnapshot(this);
  }
  setViewportWidth(width: number): void {
    layout.syncViewportWidth(this, width);
  }
  dismissSheet(): void {
    this.activeSheet = null;
  }
  openOverview(): void {
    this.view = 'overview';
    if (this.activeSheet === 'rail') this.activeSheet = null;
  }
  /** With no tab, a project whose hook needs a sync is shown first. */
  openSettings(tab?: t.SettingsTab, projectId: string | null = null): void {
    const stale = tab === undefined ? helpers.firstStaleProjectId(this.projectHooks) : null;
    this.settingsTab = tab ?? 'projects';
    this.settingsProjectId = projectId ?? stale;
    this.view = 'settings';
    if (this.activeSheet === 'rail') this.activeSheet = null;
  }
  providerStatusForProject(projectId: string, harness: t.HarnessKind): t.ProjectProviderStatus | undefined {
    return this.projectHooks[projectId]?.find((p) => p.harness === harness);
  }
  isProfileReadyForProject(projectId: string, profile: t.ProfilePublic): boolean {
    if (!profile.available) return false;
    return (
      profile.hook_mode !== 'project_local' || this.providerStatusForProject(projectId, profile.harness)?.ready === true
    );
  }
  selectSession(id: string): void {
    this.#focusSession(id);
    void se.loadSessionFilesInto(this.api, this, id);
    void this.companions.syncSessionTerminals(this, id);
  }
  setSessionMode(mode: t.SessionDisplayMode): void {
    this.#patchActive({ mode });
  }
  toggleRail(): void {
    layout.toggleRailPane(this);
  }
  setRailMode(mode: t.RailMode): void {
    this.railMode = mode;
    this.persistUiState({ rail_mode: mode });
  }
  toggleSidebarSection(id: SidebarSectionId): void {
    sp.toggleSidebarSectionIn(this, id);
  }
  expandSidebarSection(id: SidebarSectionId): void {
    sp.expandSidebarSectionIn(this, id);
  }
  openNewSession(projectId: string | null = null): void {
    this.drafts.openFresh(this, projectId);
  }
  toggleSessionSidebar(): void {
    layout.toggleSessionPane(this);
  }
  toggleProject(projectId: string): void {
    this.collapsedProjects = helpers.toggleInSet(this.collapsedProjects, projectId);
  }
  openAddProject(): void {
    this.addProjectOpen = true;
  }
  openImportSessions(projectId: string | null): void {
    this.importProjectId = projectId;
  }
  closeImportSessions(): void {
    this.importProjectId = null;
  }
  togglePreview(): void {
    layout.togglePreviewPane(this);
  }
  patchActiveSession(patch: uiState.SessionUiPatch): void {
    this.#patchActive(patch);
  }
  toggleFileTree(): void {
    this.fileTreeOpen = !this.fileTreeOpen;
    this.persistUiState({ file_tree_open: this.fileTreeOpen });
    if (this.fileTreeOpen) {
      this.#patchActive({ previewOpen: true });
      if (!this.workbenchLayout.previewCanDock) this.activeSheet = 'preview';
    }
  }
  setFileTreeRoot(treeRoot: string | null): void {
    this.fileTreeOpen = true;
    this.persistUiState({ file_tree_open: true });
    this.#patchActive({ previewOpen: true, treeRoot });
    if (!this.workbenchLayout.previewCanDock) this.activeSheet = 'preview';
  }
  togglePreviewWide(): void {
    this.#patchActive({ previewWide: !this.previewIsWide });
  }
  setPreviewWatch(paths: readonly string[], sessionId?: string): void {
    this.#watch.watch(paths, sessionId);
  }
  previewRevisionFor(path: string | null): number {
    return path === null ? 0 : (this.previewRevisions[helpers.normalizePathKey(path)] ?? 0);
  }
  openPreviewFile(path: string, opts?: t.OpenPreviewOptions): void {
    this.companions.openFileTab(this, path, opts);
    if (!this.workbenchLayout.previewCanDock) this.activeSheet = 'preview';
  }
  openDiffTab(input: uiState.OpenDiffTabInput): void {
    this.companions.openDiff(this, input);
    if (!this.workbenchLayout.previewCanDock) this.activeSheet = 'preview';
  }
  openSideTerminal(opts?: OpenSideTerminalOptions, toaster?: ActionToastSink): Promise<t.CompanionTerminalView | null> {
    if (!this.workbenchLayout.previewCanDock) this.activeSheet = 'preview';
    return this.companions.openSideTerminal(this, opts, toaster);
  }
  runProjectAction(
    project: t.ProjectRecord,
    action: t.ProjectAction,
    toaster?: ActionToastSink,
    forceTerminal = false,
  ): Promise<void> {
    return this.companions.runProjectAction(this, project, action, toaster, forceTerminal);
  }
  pinPreviewTab(tabId?: string): void {
    this.companions.pinTab(this, tabId);
  }
  selectPreviewTab(tabId: string): void {
    this.#patchActive({ activeTabId: tabId, previewOpen: true });
  }
  closePreviewTab(tabId: string): void {
    if (this.selectedSessionId !== null) this.companions.closeTab(this, this.selectedSessionId, tabId);
  }
  removeSessionFile(fileId: number): Promise<void> {
    return se.removeSessionFileFrom(this.api, this, fileId);
  }
  clearSessionFiles(): Promise<void> {
    return se.clearSessionFilesFrom(this.api, this);
  }
  addProject(input: CreateProjectInput): Promise<t.ProjectRecord> {
    return se.addProjectIn(this.api, this, input, (id) => {
      this.openSettings('projects', id);
    });
  }
  removeProject(id: string): Promise<void> {
    return se.removeProjectFrom(this.api, this, id);
  }
  createSession(input: CreateSessionInput): Promise<t.SessionView> {
    return se.createSessionIn(this.api, this, input, (id, mode) => {
      this.#focusSession(id, mode);
    });
  }
  importSession(input: ImportSessionInput): Promise<t.SessionView> {
    return se.importSessionIn(this.api, this, input, (id, mode) => {
      this.#focusSession(id, mode);
    });
  }
  importSessionsBatch(input: ImportBatchInput): Promise<t.ImportBatchResult> {
    return se.importSessionsBatchIn(this.api, this, input);
  }
  renameSession(id: string, title: string): Promise<t.SessionView> {
    return se.renameSessionIn(this.api, this, id, title);
  }
  resumeSession(id: string): Promise<t.SessionView> {
    return se.resumeSessionIn(this.api, this, id, (sid) => {
      this.#focusSession(sid, 'terminal');
    });
  }
  unsettledChildrenOf(parentId: string): readonly t.SessionView[] {
    return (this.childrenByParent.get(parentId) ?? []).filter((c) => c.status !== 'settled');
  }
  async requestSettleSession(id: string): Promise<'confirmed' | 'prompted'> {
    if (this.unsettledChildrenOf(id).length > 0 || this.sessionById.get(id)?.compacted_at !== undefined) {
      this.cascadeConfirm = { kind: 'settle', sessionId: id };
      return 'prompted';
    }
    await this.settleSession(id, true, false);
    return 'confirmed';
  }
  requestDeleteSession(id: string): void {
    this.cascadeConfirm = { kind: 'delete', sessionId: id };
  }
  async settleSession(id: string, settled: boolean, cascadeChildren = false): Promise<t.SessionView> {
    const session = await se.settleSessionIn(this.api, this, id, settled, cascadeChildren);
    this.unread.clear(id);
    return session;
  }
  async cancelDelegation(id: string): Promise<void> {
    await this.api.cancelDelegation(id);
    this.delegationRevision += 1;
  }
  async killSession(id: string): Promise<t.SessionView> {
    const session = await se.killSessionIn(this.api, this, id);
    this.unread.clear(id);
    return session;
  }
  async deleteSession(id: string): Promise<void> {
    await this.api.deleteSession(id);
    this.removeSessionById(id);
    if (this.cascadeConfirm?.sessionId === id) this.cascadeConfirm = null;
  }
  enableProjectHook(projectId: string, harness: t.HarnessKind): Promise<t.ProjectHooksView> {
    return se.toggleProjectHookIn(this.api, this, projectId, harness, true);
  }
  removeProjectHook(projectId: string, harness: t.HarnessKind): Promise<t.ProjectHooksView> {
    return se.toggleProjectHookIn(this.api, this, projectId, harness, false);
  }
  startResizeRail(event: PointerEvent): void {
    layout.dragRailPane(event, this);
  }
  startResizePreview(event: PointerEvent): void {
    layout.dragPreviewPane(event, this);
  }
  startResizeSession(event: PointerEvent): void {
    layout.dragSessionPane(event, this);
  }
  setPreviewDragWidth(sessionId: string, width: number): void {
    this.sessionUi = uiState.patchSessionUi(this.sessionUi, sessionId, { previewWidth: width, previewWide: false });
  }
  commitSessionUi(sessionId: string): void {
    sp.commitSessionPreviewUi(this.api, this.sessionUi, sessionId);
  }
  persistUiState(patch: t.WorkbenchStatePatch): void {
    void this.api.prefs.patchUiState(patch).catch(() => {});
  }
  #focusSession(id: string, mode?: t.SessionDisplayMode): void {
    this.selectedSessionId = id;
    this.view = 'terminal';
    if (this.activeSheet === 'rail') this.activeSheet = null;
    this.unread.clear(id);
    this.activity.bindSession(id, this.sessionUi[id]?.changesMode);
    if (mode !== undefined) this.patchSessionUiState(id, { mode });
  }
  #patchActive(patch: uiState.SessionUiPatch): void {
    if (this.selectedSessionId !== null) this.patchSessionUiState(this.selectedSessionId, patch);
  }
  patchSessionUiState(sessionId: string, patch: uiState.SessionUiPatch): void {
    this.sessionUi = uiState.patchSessionUi(this.sessionUi, sessionId, patch);
    sp.persistSessionUiPatch(this.api, sessionId, patch);
  }
  openPreviewFromEvent(sessionId: string, path: string, line: number | null): void {
    this.patchSessionUiState(sessionId, uiState.openFileTabPatch(this.sessionUi[sessionId], path, line));
    if (sessionId === this.selectedSessionId && !this.workbenchLayout.previewCanDock) this.activeSheet = 'preview';
  }
  removeSessionById(sessionId: string): void {
    se.removeSessionFromState(this, sessionId);
    this.unread.clear(sessionId, false);
    if (this.selectedSessionId === null) this.activity.bindSession(null);
    this.sessionUi = uiState.deleteSessionUi(this.sessionUi, sessionId);
  }
}
