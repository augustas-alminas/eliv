/* oxlint-disable prefer-readonly-parameter-types -- Action Explorer & Launcher controller */
import type { Toaster } from 'veil-ui';
import {
  parseGraphJson,
  type ProjectWorkflowRecord,
  type UploadedAttachment,
  type WorkbenchStore,
  type WorkflowTemplateRecord,
} from '$core';

export interface LaunchableAction {
  readonly id: string;
  readonly kind: 'binding' | 'template';
  readonly name: string;
  readonly description: string;
  readonly projectId: string | null;
  readonly templateId: string;
  readonly bindingId: string | null;
  readonly pinned: boolean;
}

function hasActionTrigger(tpl: WorkflowTemplateRecord | undefined): boolean {
  if (tpl === undefined) return false;
  const g = parseGraphJson(tpl.graph_json);
  return g !== null && g.nodes.some((n) => n.kind === 'trigger.action');
}

export function listLaunchableActions(
  templates: readonly WorkflowTemplateRecord[],
  bindings: readonly ProjectWorkflowRecord[],
): readonly LaunchableAction[] {
  const out: LaunchableAction[] = [];
  const tplById = new Map(templates.map((t) => [t.id, t]));

  for (const b of bindings) {
    const tpl = tplById.get(b.template_id);
    if (!hasActionTrigger(tpl)) continue;
    out.push({
      id: `binding:${b.id}`,
      kind: 'binding',
      name: b.name,
      description: tpl?.description ?? '',
      projectId: b.project_id,
      templateId: b.template_id,
      bindingId: b.id,
      pinned: b.pinned_action,
    });
  }
  for (const t of templates) {
    if (!hasActionTrigger(t)) continue;
    out.push({
      id: `template:${t.id}`,
      kind: 'template',
      name: t.name,
      description: t.description,
      projectId: null,
      templateId: t.id,
      bindingId: null,
      pinned: false,
    });
  }
  return out;
}

function readFileAsBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.addEventListener(
      'load',
      () => {
        resolve(typeof reader.result === 'string' ? reader.result : '');
      },
      { once: true },
    );
    reader.addEventListener(
      'error',
      () => {
        reject(new Error(`Failed to read ${file.name}`));
      },
      { once: true },
    );
    reader.readAsDataURL(file);
  });
}

export class ActionLauncherControl {
  search = $state('');
  selectedId = $state<string | null>(null);
  notes = $state('');
  projectId = $state('');
  dryRun = $state(false);
  attachments = $state.raw<readonly UploadedAttachment[]>([]);
  uploading = $state(false);
  launching = $state(false);

  select(action: LaunchableAction, fallbackProjectId: string): void {
    this.selectedId = action.id;
    this.projectId = action.projectId ?? fallbackProjectId;
    this.notes = '';
    this.attachments = [];
  }

  async uploadFiles(store: WorkbenchStore, files: readonly File[], toaster: Toaster): Promise<void> {
    if (files.length === 0) return;
    this.uploading = true;
    try {
      const added = await Promise.all(
        files.map(async (file) => {
          const b64 = await readFileAsBase64(file);
          return store.workflows.api.uploadAttachment(file.name || 'pasted-image.png', b64, file.type || undefined);
        }),
      );
      this.attachments = [...this.attachments, ...added];
      toaster.show(`Attached ${String(added.length)} file(s)`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Attachment upload failed');
    } finally {
      this.uploading = false;
    }
  }

  removeAttachment(path: string): void {
    this.attachments = this.attachments.filter((a) => a.path !== path);
  }

  async launch(store: WorkbenchStore, action: LaunchableAction, toaster: Toaster): Promise<void> {
    this.launching = true;
    try {
      const files = this.attachments.map((a) => a.path);
      const run = await store.workflows.api.startRun({
        ...(action.bindingId === null ? { template_id: action.templateId } : { binding_id: action.bindingId }),
        project_id: this.projectId === '' ? null : this.projectId,
        trigger_kind: 'action',
        trigger_summary: this.notes.trim() === '' ? action.name : `${action.name}: ${this.notes.trim().slice(0, 60)}`,
        trigger_payload: { notes: this.notes.trim(), files },
        attachments: files,
        dry_run: this.dryRun,
      });
      this.notes = '';
      this.attachments = [];
      await store.workflows.loadRunDetail(run.id);
      toaster.show(`Started ${action.name}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to start action');
    } finally {
      this.launching = false;
    }
  }
}
