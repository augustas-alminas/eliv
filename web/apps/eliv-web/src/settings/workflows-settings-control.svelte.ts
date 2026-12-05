/* oxlint-disable prefer-readonly-parameter-types -- Settings -> Workflows controller */
import type { SelectOption, Toaster } from 'veil-ui';
import type {
  ApiBackendKind,
  ApiBackendRecord,
  ApiProviderDescriptor,
  CreateApiBackendInput,
  WorkbenchStore,
} from '$core';

function isApiBackendKind(value: string): value is ApiBackendKind {
  return (
    value === 'openai_compatible' ||
    value === 'anthropic_messages' ||
    value === 'gemini_interactions' ||
    value === 'claude_managed' ||
    value === 'gemini_managed'
  );
}

/** Looks up a backend provider descriptor from the live workflow catalog. */
export function findApiProvider(store: WorkbenchStore, kind: ApiBackendKind): ApiProviderDescriptor | null {
  return store.workflows.catalog?.api_providers?.find((p) => p.kind === kind) ?? null;
}

/** Human-readable short protocol label sourced from the backend provider registry. */
export function apiBackendKindLabel(store: WorkbenchStore, kind: ApiBackendKind): string {
  return findApiProvider(store, kind)?.short_label ?? kind;
}

function defaultProviderConfig(provider: ApiProviderDescriptor | null): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const field of provider?.extra_fields ?? []) {
    if (field.default !== undefined) out[field.id] = field.default;
  }
  return out;
}

export class WorkflowsSettingsControl {
  subtab = $state<string>('general');

  editingId = $state<string | null>(null);
  creating = $state(false);
  saving = $state(false);

  name = $state('');
  kind = $state<ApiBackendKind>('openai_compatible');
  baseUrl = $state('');
  secretRef = $state('');
  defaultModel = $state('');
  modelsCsv = $state('');
  maxConcurrent = $state('2');
  dailySpendCap = $state('');
  providerConfig = $state<Record<string, unknown>>({});

  secretDialogOpen = $state(false);
  secretName = $state('');
  secretValue = $state('');
  savingSecret = $state(false);

  async load(store: WorkbenchStore): Promise<void> {
    await store.workflows.ensureLoaded(true);
    await store.workflows.refreshSecrets();
  }

  editorProviderOptions(store: WorkbenchStore): readonly SelectOption[] {
    const all = store.workflows.catalog?.api_providers ?? [];
    const usable = all.filter((p) => p.execution_mode === 'direct_chat' || p.kind === this.kind);
    return usable.map((p) => ({ value: p.kind, label: p.label }));
  }

  activeProvider(store: WorkbenchStore): ApiProviderDescriptor | null {
    return findApiProvider(store, this.kind);
  }

  setKind(value: string, store: WorkbenchStore): void {
    if (!isApiBackendKind(value) || value === this.kind) return;
    this.kind = value;
    const provider = findApiProvider(store, value);
    this.providerConfig = defaultProviderConfig(provider);
    if (this.creating) {
      this.baseUrl = provider?.requires_base_url === true ? 'http://localhost:8000' : '';
    }
  }

  setProviderField(fieldId: string, value: unknown): void {
    this.providerConfig = { ...this.providerConfig, [fieldId]: value };
  }

  startCreate(store: WorkbenchStore): void {
    this.subtab = 'backends';
    this.creating = true;
    this.editingId = null;
    this.name = '';
    const first = store.workflows.catalog?.api_providers?.find((p) => p.execution_mode === 'direct_chat') ?? null;
    this.kind = first?.kind ?? 'openai_compatible';
    this.baseUrl = first?.requires_base_url === false ? '' : 'http://localhost:8000';
    this.secretRef = '';
    this.defaultModel = '';
    this.modelsCsv = '';
    this.maxConcurrent = '2';
    this.dailySpendCap = '';
    this.providerConfig = defaultProviderConfig(first);
  }

  openEdit(backend: ApiBackendRecord, store: WorkbenchStore): void {
    this.subtab = 'backends';
    this.creating = false;
    this.editingId = backend.id;
    this.name = backend.name;
    this.kind = backend.kind;
    this.baseUrl = backend.base_url ?? '';
    this.secretRef = backend.secret_ref ?? '';
    this.defaultModel = backend.default_model ?? '';
    this.modelsCsv = backend.models.join(', ');
    this.maxConcurrent = String(backend.max_concurrent);
    this.dailySpendCap = backend.daily_spend_cap_cents === null ? '' : String(backend.daily_spend_cap_cents);
    this.providerConfig = {
      ...defaultProviderConfig(findApiProvider(store, backend.kind)),
      ...backend.provider_config,
    };
  }

  cancelEdit(): void {
    this.creating = false;
    this.editingId = null;
  }

  buildBackendPayload(): CreateApiBackendInput {
    const models = this.modelsCsv
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s !== '');
    const maxConc = Math.max(0, Math.round(Number(this.maxConcurrent) || 0));
    const capRaw = this.dailySpendCap.trim();
    const cap = capRaw === '' ? null : Math.max(0, Math.round(Number(capRaw) || 0));
    return {
      name: this.name.trim(),
      kind: this.kind,
      base_url: this.baseUrl.trim() === '' ? null : this.baseUrl.trim(),
      secret_ref: this.secretRef.trim() === '' ? null : this.secretRef.trim(),
      default_model: this.defaultModel.trim() === '' ? null : this.defaultModel.trim(),
      models,
      max_concurrent: maxConc,
      daily_spend_cap_cents: cap,
      provider_config: { ...this.providerConfig },
    };
  }

  async saveBackend(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    if (this.name.trim() === '') {
      toaster.show('Backend name is required');
      return;
    }
    this.saving = true;
    try {
      const payload = this.buildBackendPayload();
      if (this.creating) {
        await store.workflows.api.createApiBackend(payload);
        toaster.show(`Added backend ${payload.name}`);
      } else if (this.editingId !== null) {
        await store.workflows.api.updateApiBackend(this.editingId, payload);
        toaster.show(`Saved backend ${payload.name}`);
      }
      this.cancelEdit();
      await store.workflows.ensureLoaded(true);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to save API backend');
    } finally {
      this.saving = false;
    }
  }

  async deleteBackend(store: WorkbenchStore, id: string, toaster: Toaster): Promise<void> {
    try {
      await store.workflows.api.deleteApiBackend(id);
      this.cancelEdit();
      await store.workflows.ensureLoaded(true);
      toaster.show('Deleted API backend');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Delete failed');
    }
  }

  openAddSecret(presetName = ''): void {
    this.secretName = presetName;
    this.secretValue = '';
    this.secretDialogOpen = true;
  }

  async saveSecret(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    const trimmedName = this.secretName.trim();
    if (trimmedName === '' || this.secretValue.trim() === '') {
      toaster.show('Secret name and value are required');
      return;
    }
    this.savingSecret = true;
    try {
      await store.workflows.api.putSecret(trimmedName, this.secretValue);
      this.secretValue = '';
      this.secretDialogOpen = false;
      await store.workflows.refreshSecrets();
      if ((this.creating || this.editingId !== null) && this.secretRef === '') {
        this.secretRef = `{{secret.${trimmedName}}}`;
      }
      toaster.show(`Saved secret {{secret.${trimmedName}}}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to store secret');
    } finally {
      this.savingSecret = false;
    }
  }

  async deleteSecret(store: WorkbenchStore, name: string, toaster: Toaster): Promise<void> {
    try {
      await store.workflows.api.deleteSecret(name);
      await store.workflows.refreshSecrets();
      toaster.show(`Removed secret ${name}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to delete secret');
    }
  }
}
