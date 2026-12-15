/* oxlint-disable prefer-readonly-parameter-types -- settings controller calling the live workbench store */
import type { SelectOption, Toaster } from 'veil-ui';
import type {
  HarnessKind,
  ProfilePublic,
  ProjectAction,
  ProjectActionMode,
  ProjectLaunchArgs,
  ProjectPatchInput,
  ProjectSettingsView,
  WorkbenchStore,
  WorkspaceLayout,
} from '$core';

const LAYOUT_LABELS: Readonly<Record<WorkspaceLayout, string>> = { single: 'Single repo', wrapper: 'Wrapper' };

export const ACTION_MODE_OPTIONS: readonly SelectOption[] = [
  { value: 'terminal', label: 'Terminal tab' },
  { value: 'background', label: 'Background' },
];

export function asActionMode(value: string): ProjectActionMode {
  return value === 'background' ? 'background' : 'terminal';
}

export function actionModeLabel(mode: ProjectActionMode): string {
  return mode === 'background' ? 'Background' : 'Terminal tab';
}

/** `auto` follows detection; the others pin the layout. */
export function layoutOptions(detected: WorkspaceLayout): readonly SelectOption[] {
  return [
    { value: 'auto', label: `Auto (${LAYOUT_LABELS[detected]})` },
    { value: 'single', label: LAYOUT_LABELS.single },
    { value: 'wrapper', label: LAYOUT_LABELS.wrapper },
  ];
}

export function asLayoutChoice(value: string): WorkspaceLayout | null {
  return value === 'single' || value === 'wrapper' ? value : null;
}

export function profileOptions(profiles: readonly ProfilePublic[]): readonly SelectOption[] {
  return [{ value: '', label: 'None' }, ...profiles.map((p) => ({ value: p.name, label: p.label }))];
}

function message(err: unknown, fallback: string): string {
  return err instanceof Error ? err.message : fallback;
}

export class ProjectSettingsControl {
  settings = $state.raw<ProjectSettingsView | null>(null);
  error = $state<string | null>(null);
  saving = $state<string | null>(null);
  nameDraft = $state('');
  baseDraft = $state('');
  actionLabel = $state('');
  actionCommand = $state('');
  actionCwd = $state('');
  actionMode = $state<ProjectActionMode>('terminal');
  confirmRemove = $state(false);

  async load(store: WorkbenchStore, id: string): Promise<void> {
    this.error = null;
    try {
      this.#apply(await store.api.getProjectSettings(id));
    } catch (err) {
      this.error = message(err, 'Could not load the project');
    }
  }

  async save(store: WorkbenchStore, key: string, patch: ProjectPatchInput, toaster: Toaster): Promise<boolean> {
    const project = this.settings?.project;
    if (project === undefined) return false;
    this.saving = key;
    try {
      this.#apply(await store.api.updateProject(project.id, patch));
      return true;
    } catch (err) {
      toaster.show(message(err, 'Could not save'));
      this.nameDraft = project.name;
      return false;
    } finally {
      this.saving = null;
    }
  }

  rename(store: WorkbenchStore, toaster: Toaster): void {
    const name = this.nameDraft.trim();
    if (this.settings === null || name === this.settings.project.name) return;
    void this.save(store, 'name', { name }, toaster);
  }

  setBases(store: WorkbenchStore, bases: readonly string[], toaster: Toaster): void {
    void this.save(store, 'bases', { base_branches: bases }, toaster);
  }

  addBase(store: WorkbenchStore, toaster: Toaster): void {
    const ref = this.baseDraft.trim();
    if (ref === '' || this.settings === null) return;
    this.baseDraft = '';
    this.setBases(store, [...this.settings.project.base_branches, ref], toaster);
  }

  setActions(store: WorkbenchStore, actions: readonly ProjectAction[], toaster: Toaster): void {
    void this.save(store, 'actions', { actions }, toaster);
  }

  setLaunchArgs(store: WorkbenchStore, launchArgs: ProjectLaunchArgs, toaster: Toaster): void {
    void this.save(store, 'launch_args', { launch_args: launchArgs }, toaster);
  }

  setEnv(store: WorkbenchStore, env: Readonly<Record<string, string>>, toaster: Toaster): void {
    void this.save(store, 'env', { env }, toaster);
  }

  addAction(store: WorkbenchStore, toaster: Toaster): void {
    const label = this.actionLabel.trim();
    const command = this.actionCommand.trim();
    if (label === '' || command === '' || this.settings === null) return;
    const cwd = this.actionCwd.trim();
    const next: ProjectAction = {
      id: '',
      label,
      command,
      cwd: cwd === '' ? null : cwd,
      mode: this.actionMode,
    };
    this.actionLabel = '';
    this.actionCommand = '';
    this.actionCwd = '';
    this.actionMode = 'terminal';
    this.setActions(store, [...this.settings.project.actions, next], toaster);
  }

  async setHook(store: WorkbenchStore, harness: HarnessKind, enable: boolean, toaster: Toaster): Promise<void> {
    const project = this.settings?.project;
    if (project === undefined) return;
    this.saving = `hook:${harness}`;
    try {
      await (enable ? store.enableProjectHook(project.id, harness) : store.removeProjectHook(project.id, harness));
    } catch (err) {
      toaster.show(message(err, 'Could not change the hook'));
    } finally {
      this.saving = null;
    }
  }

  showInSessionList(store: WorkbenchStore, projectId: string): void {
    store.railProjectFilter = projectId;
    if (store.railMode !== 'flat') store.setRailMode('flat');
    if (store.railCollapsed) store.toggleRail();
  }

  async remove(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    const project = this.settings?.project;
    if (project === undefined) return;
    try {
      await store.removeProject(project.id);
      this.confirmRemove = false;
      store.settingsProjectId = null;
      toaster.show(`${project.name} removed`);
    } catch (err) {
      toaster.show(message(err, 'Remove failed'));
    }
  }

  #apply(view: ProjectSettingsView): void {
    this.settings = view;
    this.nameDraft = view.project.name;
  }
}
