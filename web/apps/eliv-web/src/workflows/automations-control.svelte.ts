/* oxlint-disable prefer-readonly-parameter-types -- Automations & binding policy controller */
import type { Toaster } from 'veil-ui';
import { findNodeDescriptor, parseGraphJson, type ProjectWorkflowRecord, type WorkbenchStore } from '$core';

export class AutomationsControl {
  createOpen = $state(false);
  newName = $state('');
  newTemplateId = $state('');
  newProjectId = $state('');
  newEnabled = $state(false);
  newPinned = $state(false);
  newAgentCallable = $state(false);

  editingId = $state<string | null>(null);
  editName = $state('');
  editWakeBurstCap = $state('3');
  editMaxTurns = $state('25');
  editCatchUp = $state(false);
  editPinned = $state(false);
  editAgentCallable = $state(false);
  saving = $state(false);

  startCreate(store: WorkbenchStore): void {
    this.newTemplateId = store.workflows.templates[0]?.id ?? '';
    this.newProjectId = store.projects[0]?.id ?? '';
    this.newName = store.workflows.templates[0]?.name ?? 'New automation';
    this.newEnabled = false;
    this.newPinned = false;
    this.newAgentCallable = false;
    this.createOpen = true;
  }

  openEditor(binding: ProjectWorkflowRecord): void {
    const burst = binding.params['wake_burst_cap'];
    const turns = binding.params['max_turns'];
    this.editingId = binding.id;
    this.editName = binding.name;
    this.editWakeBurstCap = typeof burst === 'number' ? String(burst) : '3';
    this.editMaxTurns = typeof turns === 'number' ? String(turns) : '25';
    this.editCatchUp = Boolean(binding.params['catch_up_latest'] ?? false);
    this.editPinned = binding.pinned_action;
    this.editAgentCallable = binding.agent_callable;
  }

  async create(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    if (this.newTemplateId === '' || this.newName.trim() === '') return;
    this.saving = true;
    try {
      await store.workflows.api.createBinding({
        name: this.newName.trim(),
        template_id: this.newTemplateId,
        project_id: this.newProjectId === '' ? null : this.newProjectId,
        enabled: this.newEnabled,
        pinned_action: this.newPinned,
        agent_callable: this.newAgentCallable,
      });
      await store.workflows.ensureLoaded(true);
      this.createOpen = false;
      toaster.show('Created workflow binding');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to create binding');
    } finally {
      this.saving = false;
    }
  }

  async toggleEnabled(
    store: WorkbenchStore,
    binding: ProjectWorkflowRecord,
    enabled: boolean,
    toaster: Toaster,
  ): Promise<void> {
    try {
      await store.workflows.api.updateBinding(binding.id, { enabled });
      await store.workflows.ensureLoaded(true);
      toaster.show(`${binding.name} ${enabled ? 'enabled' : 'paused'}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Toggle failed');
    }
  }

  async savePolicy(store: WorkbenchStore, binding: ProjectWorkflowRecord, toaster: Toaster): Promise<void> {
    this.saving = true;
    try {
      const burst = Math.max(0, Math.round(Number(this.editWakeBurstCap) || 0));
      const turns = Math.max(0, Math.round(Number(this.editMaxTurns) || 0));
      await store.workflows.api.updateBinding(binding.id, {
        name: this.editName.trim() || binding.name,
        pinned_action: this.editPinned,
        agent_callable: this.editAgentCallable,
        params: {
          ...binding.params,
          wake_burst_cap: burst,
          max_turns: turns,
          catch_up_latest: this.editCatchUp,
        },
      });
      await store.workflows.ensureLoaded(true);
      this.editingId = null;
      toaster.show('Saved trigger policy');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Save failed');
    } finally {
      this.saving = false;
    }
  }

  async setNodeAutonomy(
    store: WorkbenchStore,
    binding: ProjectWorkflowRecord,
    nodeId: string,
    requireApproval: boolean,
    toaster: Toaster,
  ): Promise<void> {
    try {
      await store.workflows.api.updateBinding(binding.id, {
        autonomy: { ...binding.autonomy, [nodeId]: requireApproval },
      });
      await store.workflows.ensureLoaded(true);
      toaster.show(requireApproval ? 'Approval gate enabled' : 'Autonomous execution enabled');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Update failed');
    }
  }

  async triggerNow(
    store: WorkbenchStore,
    binding: ProjectWorkflowRecord,
    dryRun: boolean,
    toaster: Toaster,
  ): Promise<void> {
    try {
      const run = await store.workflows.api.startRun({
        binding_id: binding.id,
        dry_run: dryRun,
        trigger_summary: `${dryRun ? 'Dry run' : 'Manual'}: ${binding.name}`,
      });
      await store.workflows.loadRunDetail(run.id);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to run binding');
    }
  }

  async remove(store: WorkbenchStore, id: string, toaster: Toaster): Promise<void> {
    try {
      await store.workflows.api.deleteBinding(id);
      if (this.editingId === id) this.editingId = null;
      await store.workflows.ensureLoaded(true);
      toaster.show('Deleted automation binding');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Delete failed');
    }
  }

  mutatingNodesFor(
    store: WorkbenchStore,
    binding: ProjectWorkflowRecord,
  ): readonly { readonly id: string; readonly label: string }[] {
    const tpl = store.workflows.templates.find((t) => t.id === binding.template_id);
    if (tpl === undefined) return [];
    const graph = parseGraphJson(tpl.graph_json);
    if (graph === null) return [];
    return graph.nodes
      .filter((n) => {
        const desc = findNodeDescriptor(store.workflows.catalog, n.kind);
        if (desc !== undefined) return desc.side_effect_level === 'mutating';
        return (
          n.kind.startsWith('action.') ||
          n.kind === 'session.handoff' ||
          n.kind === 'github.pr.review' ||
          n.kind === 'github.pr.comment' ||
          n.kind === 'github.pr.label'
        );
      })
      .map((n) => ({ id: n.id, label: n.label }));
  }

  hasWebhookTrigger(store: WorkbenchStore, binding: ProjectWorkflowRecord): boolean {
    const tpl = store.workflows.templates.find((t) => t.id === binding.template_id);
    if (tpl === undefined) return false;
    const graph = parseGraphJson(tpl.graph_json);
    if (graph === null) return false;
    return graph.nodes.some((n) => n.kind === 'trigger.webhook' || n.kind === 'github.trigger.pr_event');
  }
}
