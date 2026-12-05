/* oxlint-disable prefer-readonly-parameter-types -- reactive Svelte 5 store coordinating workflow API & events */
import { captureUrlUiToken } from './ui-token';
import { WorkflowApi } from './workflow-api';
import type {
  ApiBackendRecord,
  CreatePresetInput,
  ProjectWorkflowRecord,
  SecretMetadata,
  WorkflowApprovalRecord,
  WorkflowCatalogSnapshot,
  WorkflowPresetRecord,
  WorkflowRunDetail,
  WorkflowRunRecord,
  WorkflowStatusSummary,
  WorkflowTemplateRecord,
  WorkflowsSection,
} from './workflow-types';
import type { ServerEvent } from './types';

const DEFAULT_STATUS: WorkflowStatusSummary = {
  configured: false,
  has_backends: false,
  has_bindings: false,
  has_runs: false,
  has_custom_templates: false,
  active_runs: 0,
  pending_approvals: 0,
  spent_today_cents: 0,
  gh_status: 'unknown',
  ui_token_required: true,
};

function upsertById<T extends { readonly id: string }>(list: readonly T[], item: T): readonly T[] {
  const idx = list.findIndex((x) => x.id === item.id);
  if (idx === -1) return [item, ...list];
  return list.map((x, i) => (i === idx ? item : x));
}

export type StudioSidebarPanel = 'templates' | 'nodes';

export const STUDIO_SIDEBAR_DEFAULT_WIDTH = 264;
export const STUDIO_SIDEBAR_MIN_WIDTH = 210;
export const STUDIO_SIDEBAR_MAX_WIDTH = 460;

export class WorkflowsStore {
  readonly api: WorkflowApi;

  status = $state<WorkflowStatusSummary>(DEFAULT_STATUS);
  catalog = $state.raw<WorkflowCatalogSnapshot | null>(null);
  templates = $state.raw<readonly WorkflowTemplateRecord[]>([]);
  presets = $state.raw<readonly WorkflowPresetRecord[]>([]);
  bindings = $state.raw<readonly ProjectWorkflowRecord[]>([]);
  backends = $state.raw<readonly ApiBackendRecord[]>([]);
  secrets = $state.raw<readonly SecretMetadata[]>([]);
  runs = $state.raw<readonly WorkflowRunRecord[]>([]);
  pendingApprovals = $state.raw<readonly WorkflowApprovalRecord[]>([]);
  activeRunDetail = $state.raw<WorkflowRunDetail | null>(null);

  section = $state<WorkflowsSection>('actions');
  studioSidebarPanel = $state<StudioSidebarPanel | null>('templates');
  studioSidebarLastPanel = $state<StudioSidebarPanel>('templates');
  studioSidebarWidth = $state(STUDIO_SIDEBAR_DEFAULT_WIDTH);
  selectedRunId = $state<string | null>(null);
  selectedTemplateId = $state<string | null>(null);
  selectedActionId = $state<string | null>(null);
  activeApprovalId = $state<string | null>(null);
  loadedFull = $state(false);
  loadingFull = $state(false);
  lastNotification = $state<{
    readonly title: string;
    readonly message: string;
    readonly tone: string;
    readonly seq: number;
  } | null>(null);
  #notifSeq = 0;

  constructor(baseUrl?: string) {
    captureUrlUiToken();
    this.api = new WorkflowApi(baseUrl);
  }

  readonly activeApproval = $derived(
    this.activeApprovalId === null ? null : (this.pendingApprovals.find((a) => a.id === this.activeApprovalId) ?? null),
  );

  readonly pinnedActionBindings = $derived(this.bindings.filter((b) => b.pinned_action));

  /** Lightweight bootstrap refresh (status + pending approvals + bindings for pinned actions). */
  async refreshLight(): Promise<void> {
    try {
      const [status, approvals, bindings] = await Promise.all([
        this.api.getStatus(),
        this.api.listApprovals('pending'),
        this.api.listBindings(),
      ]);
      this.status = status;
      this.pendingApprovals = approvals;
      this.bindings = bindings;
    } catch {
      // Keep workbench resilient if daemon is still starting or offline.
    }
  }

  /** Full data hydration triggered lazily when entering Workflows mode or Settings -> Workflows. */
  async ensureLoaded(force = false): Promise<void> {
    if (this.loadedFull && !force) return;
    if (this.loadingFull) return;
    this.loadingFull = true;
    try {
      const [status, catalog, templates, presets, bindings, backends, runs, approvals] = await Promise.all([
        this.api.getStatus(),
        this.api.getCatalog(),
        this.api.listTemplates(),
        this.api.listPresets().catch(() => [] as readonly WorkflowPresetRecord[]),
        this.api.listBindings(),
        this.api.listApiBackends(),
        this.api.listRuns(60),
        this.api.listApprovals('pending'),
      ]);
      this.status = status;
      this.catalog = catalog;
      this.templates = templates;
      this.presets = presets;
      this.bindings = bindings;
      this.backends = backends;
      this.runs = runs;
      this.pendingApprovals = approvals;
      this.loadedFull = true;
      if (this.selectedTemplateId === null && templates[0] !== undefined) {
        this.selectedTemplateId = templates[0].id;
      }
    } finally {
      this.loadingFull = false;
    }
  }

  async refreshSecrets(): Promise<void> {
    try {
      this.secrets = await this.api.listSecrets();
    } catch {
      // Standalone browser without #ui_token cannot list secrets until authorized.
      this.secrets = [];
    }
  }

  async savePreset(input: CreatePresetInput): Promise<WorkflowPresetRecord> {
    const created = await this.api.createPreset(input);
    this.presets = [...this.presets, created].toSorted((a, b) => a.name.localeCompare(b.name));
    return created;
  }

  async deletePreset(id: string): Promise<void> {
    await this.api.deletePreset(id);
    this.presets = this.presets.filter((p) => p.id !== id);
  }

  async loadRunDetail(runId: string): Promise<void> {
    this.selectedRunId = runId;
    this.section = 'run';
    try {
      this.activeRunDetail = await this.api.getRunDetail(runId);
    } catch {
      this.activeRunDetail = null;
    }
  }

  async refreshRunDetail(runId: string): Promise<void> {
    try {
      const detail = await this.api.getRunDetail(runId);
      if (this.selectedRunId === runId) {
        this.activeRunDetail = detail;
      }
    } catch {
      // Keep the currently visible run snapshot intact on transient poll errors.
    }
  }

  openSection(section?: WorkflowsSection, targetId?: string | null): void {
    if (section !== undefined) this.section = section;
    if (section === 'actions' && targetId !== undefined) this.selectedActionId = targetId;
    if (section === 'studio' && targetId !== undefined && targetId !== null) this.selectedTemplateId = targetId;
    if (section === 'run' && targetId !== undefined && targetId !== null) void this.loadRunDetail(targetId);
    void this.ensureLoaded();
  }

  openApprovalDrawer(approvalId: string): void {
    this.activeApprovalId = approvalId;
  }

  toggleStudioSidebar(panel: StudioSidebarPanel): void {
    if (this.studioSidebarPanel === panel) {
      this.studioSidebarPanel = null;
      return;
    }
    this.studioSidebarPanel = panel;
    this.studioSidebarLastPanel = panel;
  }

  setStudioSidebarOpen(open: boolean): void {
    this.studioSidebarPanel = open ? this.studioSidebarLastPanel : null;
  }

  setStudioSidebarWidth(width: number): void {
    this.studioSidebarWidth = Math.min(STUDIO_SIDEBAR_MAX_WIDTH, Math.max(STUDIO_SIDEBAR_MIN_WIDTH, Math.round(width)));
  }

  closeApprovalDrawer(): void {
    this.activeApprovalId = null;
  }

  /** Applies live `/ws/events` workflow updates; returns true if the event was consumed. */
  applyEvent(event: ServerEvent): boolean {
    if (event.type === 'workflow.run_updated') {
      this.runs = upsertById(this.runs, event.run);
      if (this.selectedRunId === event.run.id) {
        void this.refreshRunDetail(event.run.id);
      }
      void this.refreshLight();
      return true;
    }
    if (event.type === 'workflow.approval_updated') {
      if (event.approval.status === 'pending') {
        this.pendingApprovals = upsertById(this.pendingApprovals, event.approval);
      } else {
        this.pendingApprovals = this.pendingApprovals.filter((a) => a.id !== event.approval.id);
        if (this.activeApprovalId === event.approval.id) this.activeApprovalId = null;
      }
      if (this.selectedRunId === event.approval.run_id) {
        void this.refreshRunDetail(event.approval.run_id);
      }
      void this.refreshLight();
      return true;
    }
    if (event.type === 'workflow.notification') {
      this.#notifSeq += 1;
      this.lastNotification = {
        title: event.title,
        message: event.message,
        tone: event.tone,
        seq: this.#notifSeq,
      };
      return true;
    }
    return false;
  }
}
