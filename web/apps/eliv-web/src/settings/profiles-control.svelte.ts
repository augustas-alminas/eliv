/* oxlint-disable prefer-readonly-parameter-types -- settings controller calling the live workbench store */
import type { Toaster } from 'veil-ui';
import {
  upsertProfile,
  type CacheWarningRule,
  type CheckBinaryResponse,
  type CreateProfileInput,
  type HarnessKind,
  type ProfileDetails,
  type ProfilePreset,
  type ProfileSource,
  type UpdateProfileInput,
  type WorkbenchStore,
} from '$core';
import {
  cleanBadgeDraft,
  CONFIG_DIR_ENV_KEY,
  formatArgsLine,
  formatEnvLines,
  parseArgsLine,
  parseEnvLines,
  parseModelsLine,
  PROFILE_STARTERS,
  slugifyProfileId,
  toPublicFromDetails,
} from './profile-form';

export {
  CONFIG_DIR_ENV_KEY,
  CONFIG_DIR_PLACEHOLDER,
  EFFORT_SELECT_OPTIONS,
  findConfigDirConflicts,
  HARNESS_LABEL,
  HARNESS_OPTIONS,
} from './profile-form';

function toErrorMessage(err: unknown, fallback: string): string {
  return err instanceof Error ? err.message : fallback;
}

export class ProfilesControl {
  mode = $state<'list' | 'create' | 'edit'>('list');
  editingName = $state<string | null>(null);
  source = $state<ProfileSource>('db');
  presets = $state.raw<readonly ProfilePreset[]>([]);
  presetsLoading = $state(false);
  busyPresetId = $state<string | null>(null);
  loadingProfile = $state(false);
  saving = $state(false);
  deleting = $state(false);
  confirmDelete = $state(false);
  advancedOpen = $state(false);
  error = $state<string | null>(null);

  harness = $state<HarnessKind>('claude');
  name = $state('');
  idTouched = $state(false);
  label = $state('');
  binary = $state('');
  badge = $state('');
  configDir = $state('');
  allowDelegation = $state(false);
  model = $state('');
  modelsText = $state('');
  effort = $state('');
  interactiveArgsText = $state('');
  delegateArgsText = $state('');
  envText = $state('');
  cacheWarnMins = $state(0);
  cacheExpireMins = $state(60);
  cacheNotify = $state(true);

  binaryCheck = $state.raw<CheckBinaryResponse | null>(null);
  #checkTimer: ReturnType<typeof setTimeout> | undefined;
  #checkSeq = 0;

  get isLocked(): boolean {
    return this.mode === 'edit' && this.source === 'config';
  }

  get supportsDelegation(): boolean {
    return this.harness === 'claude' || this.harness === 'pi';
  }

  get isPromptArgHarness(): boolean {
    return this.harness === 'claude' || this.harness === 'agy';
  }

  async loadPresets(store: WorkbenchStore): Promise<void> {
    this.presetsLoading = true;
    try {
      this.presets = await store.api.listProfilePresets();
    } catch {
      this.presets = [];
    } finally {
      this.presetsLoading = false;
    }
  }

  async quickAddPreset(store: WorkbenchStore, preset: ProfilePreset, toaster: Toaster): Promise<void> {
    this.busyPresetId = preset.id;
    try {
      const created = await store.api.createProfile({
        name: preset.id,
        harness: preset.harness,
        label: preset.label,
        binary: preset.binary,
        allow_delegation: preset.default_allow_delegation,
        delegate_args: preset.delegate_args,
      });
      store.profiles = upsertProfile(store.profiles, toPublicFromDetails(created));
      toaster.show(`Added ${created.label}`);
      void this.loadPresets(store);
    } catch (err) {
      toaster.show(toErrorMessage(err, `Could not add ${preset.label}`));
    } finally {
      this.busyPresetId = null;
    }
  }

  startCreate(store: WorkbenchStore, preset?: ProfilePreset): void {
    const kind = preset?.harness ?? 'claude';
    const starter = PROFILE_STARTERS[kind];
    this.mode = 'create';
    this.editingName = null;
    this.source = 'db';
    this.error = null;
    this.advancedOpen = false;
    this.harness = kind;
    this.label = preset?.label ?? starter.label;
    this.name = preset?.id ?? slugifyProfileId(this.label);
    this.idTouched = false;
    this.binary = preset?.binary ?? starter.binary;
    this.badge = '';
    this.configDir = '';
    this.allowDelegation = preset?.default_allow_delegation ?? starter.allowDelegation;
    this.model = '';
    this.modelsText = '';
    this.effort = '';
    this.interactiveArgsText = '';
    this.delegateArgsText = preset === undefined ? starter.delegateArgs : formatArgsLine(preset.delegate_args);
    this.envText = '';
    this.cacheWarnMins = 0;
    this.cacheExpireMins = 60;
    this.cacheNotify = true;
    this.scheduleBinaryCheck(store);
  }

  setHarness(store: WorkbenchStore, next: HarnessKind): void {
    const prevStarter = PROFILE_STARTERS[this.harness];
    const nextStarter = PROFILE_STARTERS[next];
    this.harness = next;
    if (this.label === '' || this.label === prevStarter.label) {
      this.label = nextStarter.label;
      if (!this.idTouched) this.name = slugifyProfileId(this.label);
    }
    if (this.binary === '' || this.binary === prevStarter.binary) this.binary = nextStarter.binary;
    this.allowDelegation = nextStarter.allowDelegation;
    if (this.delegateArgsText === '' || this.delegateArgsText === prevStarter.delegateArgs) {
      this.delegateArgsText = nextStarter.delegateArgs;
    }
    this.scheduleBinaryCheck(store);
  }

  onLabelInput(value: string): void {
    this.label = value;
    if (this.mode === 'create' && !this.idTouched) this.name = slugifyProfileId(value);
  }

  onIdInput(value: string): void {
    this.idTouched = true;
    this.name = value;
  }

  onBadgeInput(value: string): void {
    this.badge = cleanBadgeDraft(value);
  }

  scheduleBinaryCheck(store: WorkbenchStore): void {
    clearTimeout(this.#checkTimer);
    const bin = this.binary.trim();
    if (bin === '') {
      this.binaryCheck = null;
      return;
    }
    const seq = ++this.#checkSeq;
    this.#checkTimer = setTimeout(() => {
      void store.api
        .checkBinary(bin)
        .then((res) => {
          if (seq === this.#checkSeq) this.binaryCheck = res;
        })
        .catch(() => {
          if (seq === this.#checkSeq) this.binaryCheck = null;
        });
    }, 220);
  }

  async openEdit(store: WorkbenchStore, name: string): Promise<void> {
    this.mode = 'edit';
    this.editingName = name;
    this.loadingProfile = true;
    this.error = null;
    this.advancedOpen = false;
    try {
      this.#hydrate(await store.api.getProfile(name));
    } catch (err) {
      this.error = toErrorMessage(err, 'Could not load profile');
    } finally {
      this.loadingProfile = false;
    }
  }

  backToList(store: WorkbenchStore): void {
    clearTimeout(this.#checkTimer);
    this.mode = 'list';
    this.editingName = null;
    this.error = null;
    this.confirmDelete = false;
    void this.loadPresets(store);
  }

  async save(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    if (this.saving || this.isLocked) return;
    this.saving = true;
    this.error = null;
    try {
      const saved =
        this.mode === 'create'
          ? await store.api.createProfile(this.#buildCreateInput())
          : await store.api.updateProfile(this.editingName ?? this.name, this.#buildUpdateInput());
      store.profiles = upsertProfile(store.profiles, toPublicFromDetails(saved));
      toaster.show(this.mode === 'create' ? `Created ${saved.label}` : `Saved ${saved.label}`);
      this.backToList(store);
    } catch (err) {
      this.error = toErrorMessage(err, 'Could not save profile');
    } finally {
      this.saving = false;
    }
  }

  async remove(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    const target = this.editingName;
    if (target === null || this.deleting) return;
    this.deleting = true;
    this.error = null;
    try {
      await store.api.deleteProfile(target);
      store.profiles = store.profiles.filter((p) => p.name !== target);
      toaster.show(`Deleted ${this.label || target}`);
      this.backToList(store);
    } catch (err) {
      this.confirmDelete = false;
      this.error = toErrorMessage(err, 'Could not delete profile');
    } finally {
      this.deleting = false;
    }
  }

  #hydrate(d: ProfileDetails): void {
    this.source = d.source;
    this.harness = d.harness;
    this.name = d.name;
    this.label = d.label;
    this.binary = d.binary;
    this.badge = d.badge ?? '';
    this.configDir = d.config_dir ?? '';
    this.allowDelegation = d.effective_allow_delegation;
    this.model = d.model ?? '';
    this.modelsText = d.models.join(', ');
    this.effort = d.effort ?? '';
    this.interactiveArgsText = formatArgsLine(d.interactive_args);
    this.delegateArgsText = formatArgsLine(d.delegate_args);
    this.envText = formatEnvLines(d.env, CONFIG_DIR_ENV_KEY[d.harness]);
    this.cacheWarnMins = d.cache_warning?.warn_after_mins ?? 0;
    this.cacheExpireMins = d.cache_warning?.expire_after_mins ?? 60;
    this.cacheNotify = d.cache_warning?.notify ?? true;
    this.binaryCheck = { available: d.available, is_batch_shim: d.is_batch_shim };
  }

  #cacheWarningPayload(): CacheWarningRule | null {
    if (this.cacheWarnMins <= 0) return null;
    return {
      warn_after_mins: this.cacheWarnMins,
      expire_after_mins: Math.max(this.cacheWarnMins + 1, this.cacheExpireMins),
      notify: this.cacheNotify,
    };
  }

  #buildCommonFields(): UpdateProfileInput {
    const badge = cleanBadgeDraft(this.badge);
    return {
      label: this.label.trim(),
      binary: this.binary.trim(),
      badge: badge === '' ? null : badge,
      config_dir: this.configDir.trim() === '' ? null : this.configDir.trim(),
      allow_delegation: this.supportsDelegation ? this.allowDelegation : false,
      model: this.model.trim() === '' ? null : this.model.trim(),
      models: parseModelsLine(this.modelsText),
      effort: this.effort === '' ? null : this.effort,
      interactive_args: parseArgsLine(this.interactiveArgsText),
      delegate_args: parseArgsLine(this.delegateArgsText),
      env: parseEnvLines(this.envText),
      cache_warning: this.#cacheWarningPayload(),
    };
  }

  #buildCreateInput(): CreateProfileInput {
    const trimmedId = this.name.trim();
    return {
      ...this.#buildCommonFields(),
      ...(trimmedId === '' ? {} : { name: trimmedId }),
      harness: this.harness,
      label: this.label.trim(),
      binary: this.binary.trim(),
    };
  }

  #buildUpdateInput(): UpdateProfileInput {
    return this.#buildCommonFields();
  }
}
