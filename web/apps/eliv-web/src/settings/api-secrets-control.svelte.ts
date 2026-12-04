/* oxlint-disable prefer-readonly-parameter-types -- Settings -> API & Secrets controller */
import type { Toaster } from 'veil-ui';
import type { ApiBackendKind, ApiBackendRecord, WorkbenchStore } from '$core';

export class ApiSecretsControl {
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

  secretDialogOpen = $state(false);
  secretName = $state('');
  secretValue = $state('');
  savingSecret = $state(false);

  async load(store: WorkbenchStore): Promise<void> {
    await store.workflows.ensureLoaded(true);
    await store.workflows.refreshSecrets();
  }

  startCreate(): void {
    this.creating = true;
    this.editingId = null;
    this.name = '';
    this.kind = 'openai_compatible';
    this.baseUrl = 'http://localhost:8000';
    this.secretRef = '';
    this.defaultModel = '';
    this.modelsCsv = '';
    this.maxConcurrent = '2';
    this.dailySpendCap = '';
  }

  openEdit(backend: ApiBackendRecord): void {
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
  }

  cancelEdit(): void {
    this.creating = false;
    this.editingId = null;
  }

  async saveBackend(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    if (this.name.trim() === '') {
      toaster.show('Backend name is required');
      return;
    }
    this.saving = true;
    try {
      const models = this.modelsCsv
        .split(',')
        .map((s) => s.trim())
        .filter((s) => s !== '');
      const maxConc = Math.max(0, Math.round(Number(this.maxConcurrent) || 0));
      const capRaw = this.dailySpendCap.trim();
      const cap = capRaw === '' ? null : Math.max(0, Math.round(Number(capRaw) || 0));
      const payload = {
        name: this.name.trim(),
        kind: this.kind,
        base_url: this.baseUrl.trim() === '' ? null : this.baseUrl.trim(),
        secret_ref: this.secretRef.trim() === '' ? null : this.secretRef.trim(),
        default_model: this.defaultModel.trim() === '' ? null : this.defaultModel.trim(),
        models,
        max_concurrent: maxConc,
        daily_spend_cap_cents: cap,
      };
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
    if (this.secretName.trim() === '' || this.secretValue.trim() === '') {
      toaster.show('Secret name and value are required');
      return;
    }
    this.savingSecret = true;
    try {
      await store.workflows.api.putSecret(this.secretName.trim(), this.secretValue);
      this.secretValue = '';
      this.secretDialogOpen = false;
      await store.workflows.refreshSecrets();
      toaster.show(`Saved secret {{secret.${this.secretName.trim()}}}`);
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
