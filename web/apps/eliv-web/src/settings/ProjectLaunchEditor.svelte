<script lang="ts">
  import { useToaster } from 'veil-ui';
  import {
    groupArgTokens,
    HarnessMark,
    initialLaunchHarness,
    LAUNCH_HARNESSES,
    launchShimConflict,
    useWorkbench,
    withLaunchArgs,
    type LaunchHarness,
  } from '$core';
  import ArgListEditor from './ArgListEditor.svelte';
  import CodexContextEditor from './CodexContextEditor.svelte';
  import EnvVarsEditor from './EnvVarsEditor.svelte';
  import type { ProjectSettingsControl } from './projects-control.svelte';

  let { ctrl }: { ctrl: ProjectSettingsControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const HARNESS_TAB_LABEL: Readonly<Record<LaunchHarness, string>> = {
    claude: 'Claude',
    codex: 'Codex',
    agy: 'Antigravity',
    pi: 'Pi',
  };

  const HARNESS_PLACEHOLDER: Readonly<Record<LaunchHarness, string>> = {
    claude: 'e.g. --add-dir D:/docs',
    codex: 'e.g. --profile work --add-dir ../shared',
    agy: 'e.g. --flag value',
    pi: 'e.g. --append-system-prompt D:/docs/system.md',
  };

  let activeHarness = $state<LaunchHarness>('claude');
  let initializedProjectId = $state<string | null>(null);

  const view = $derived(ctrl.settings);
  const launchArgs = $derived(view?.launch_args ?? {});
  const env = $derived(view?.env ?? {});
  const busyArgs = $derived(ctrl.saving === 'launch_args');
  const busyEnv = $derived(ctrl.saving === 'env');

  $effect(() => {
    const project = view?.project;
    if (project === undefined || initializedProjectId === project.id) return;
    initializedProjectId = project.id;
    activeHarness = initialLaunchHarness(store.profiles, view?.launch_args ?? {}, project.default_profile);
  });

  const activeArgs = $derived(launchArgs[activeHarness] ?? []);
  const activeLabel = $derived(HARNESS_TAB_LABEL[activeHarness]);
  const shimConflict = $derived(launchShimConflict(store.profiles, activeHarness, activeArgs));
  const shimWarning = $derived(
    shimConflict === null
      ? null
      : `${shimConflict.profile} runs through a .cmd/.bat shim and will reject arguments containing "${shimConflict.char}". Point its Binary at the executable directly or remove the character.`,
  );

  function saveArgs(next: readonly string[]): void {
    ctrl.setLaunchArgs(store, withLaunchArgs(launchArgs, activeHarness, next), toaster);
  }

  function saveEnv(next: Readonly<Record<string, string>>): void {
    ctrl.setEnv(store, next, toaster);
  }

  async function pickFolder(): Promise<string | null> {
    try {
      const res = await store.api.pickFolder();
      return res.path;
    } catch {
      toaster.show('Folder picker unavailable');
      return null;
    }
  }
</script>

<div class="eliv-launch-card">
  <div class="eliv-launch-tabs" role="tablist" aria-label="Harness launch arguments">
    {#each LAUNCH_HARNESSES as harness (harness)}
      {@const count = groupArgTokens(launchArgs[harness] ?? []).length}
      <button
        type="button"
        role="tab"
        class="eliv-launch-tab"
        aria-selected={activeHarness === harness}
        onclick={() => (activeHarness = harness)}
      >
        <HarnessMark {harness} size="sm" />
        <span>{HARNESS_TAB_LABEL[harness]}</span>
        {#if count > 0}
          <span class="eliv-launch-tab-count">{count}</span>
        {/if}
      </button>
    {/each}
  </div>

  <div class="eliv-launch-section" role="tabpanel" aria-label={`${activeLabel} launch arguments`}>
    <div class="eliv-launch-subhead">
      <h3 class="eliv-launch-subtitle">{activeLabel} arguments</h3>
      <p class="eliv-launch-note">Appended after profile flags on interactive, resumed, and delegated runs</p>
    </div>

    {#key activeHarness}
      <ArgListEditor
        args={activeArgs}
        onchange={saveArgs}
        label={`${activeLabel} arguments`}
        placeholder={HARNESS_PLACEHOLDER[activeHarness]}
        previewLabel="Appends"
        {shimWarning}
        disabled={busyArgs}
        onPickFolder={pickFolder}
      />
    {/key}
  </div>

  {#if activeHarness === 'codex' && view !== null && view.codex_context.length > 0}
    {#key view.project.id}
      <CodexContextEditor
        sources={view.codex_context ?? []}
        args={activeArgs}
        disabled={ctrl.saving !== null}
        onPickFolder={pickFolder}
        onsave={(next) => ctrl.save(store, 'codex_context', { codex_context: next }, toaster)}
      />
    {/key}
  {/if}

  <div class="eliv-launch-section">
    <div class="eliv-launch-subhead">
      <h3 class="eliv-launch-subtitle">Environment</h3>
      <p class="eliv-launch-note">Overrides profile env; also passed to side terminals and actions</p>
    </div>

    <EnvVarsEditor
      {env}
      onchange={saveEnv}
      disabled={busyEnv}
      keyPlaceholder="KEY (or paste KEY=value)"
      valuePlaceholder="value"
    />
  </div>
</div>
