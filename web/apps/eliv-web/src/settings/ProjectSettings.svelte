<script lang="ts">
  import { Button, CopyButton, Dialog, Empty, Icon, Input, Row, Rows, Select, Status, useToaster } from 'veil-ui';
  import {
    HarnessMark,
    PathText,
    projectRelativePath,
    projectSessionCounts,
    sessionCountLabel,
    useWorkbench,
    type ProfilePublic,
  } from '$core';
  import BaseBranchesEditor from './BaseBranchesEditor.svelte';
  import ProjectActionsEditor from './ProjectActionsEditor.svelte';
  import {
    actionModeLabel,
    asLayoutChoice,
    layoutLabel,
    layoutOptions,
    profileOptions,
    ProjectSettingsControl,
  } from './projects-control.svelte';

  let { projectId }: { projectId: string } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new ProjectSettingsControl();
  const CONFIG_NOTE = 'Set in config.toml';
  const LAYOUT_NOTE = 'Single git repo, or folder of nested repos.';
  const BASES_NOTE = 'Compare Branch diffs against these refs first.';

  $effect(() => {
    void ctrl.load(store, projectId);
  });

  const view = $derived(ctrl.settings);
  const config = $derived(view?.config ?? null);
  const cfgName = $derived(config?.name ?? null);
  const cfgProfile = $derived(config?.default_profile ?? null);
  const cfgLayout = $derived(config?.layout ?? null);
  const cfgBases = $derived(config?.base_branches ?? null);
  const cfgActions = $derived(config?.actions ?? null);
  const count = $derived(
    projectSessionCounts(store.rootSessions).get(projectId) ?? { total: 0, live: 0, lastActivity: 0 },
  );
  const canImport = $derived(store.profiles.some((p) => p.supports_import));
  const countLabel = $derived(sessionCountLabel(count));

  function profileLabel(name: string | null): string {
    if (name === null) return 'None';
    return store.profiles.find((p) => p.name === name)?.label ?? name;
  }

  function harnessDesc(profile: ProfilePublic, projectRoot: string): string | undefined {
    if (!profile.available) return `${profile.binary} not found on PATH`;
    if (profile.hook_mode !== 'project_local') return undefined;
    const raw = store.providerStatusForProject(projectId, profile.harness)?.path;
    if (raw === null || raw === undefined) return '.agents/hooks.json';
    return projectRelativePath(raw, projectRoot) ?? raw;
  }
</script>

{#snippet fromConfig(value: string)}
  <span class="eliv-proj-locked" title={CONFIG_NOTE}><Icon name="lock" />{value}</span>
{/snippet}

{#snippet harnessControl(profile: ProfilePublic)}
  {@const hook = store.providerStatusForProject(projectId, profile.harness)}
  {@const busy = ctrl.saving === `hook:${profile.harness}`}
  <div class="eliv-set-inline">
    {#if !profile.available}
      <Status tone="neutral">Missing</Status>
    {:else if profile.hook_mode !== 'project_local'}
      <Status tone="ok">Ready</Status>
    {:else if hook?.ready === true}
      <Status tone="ok">Enabled</Status>
      <Button variant="ghost" size="sm" {busy} onclick={() => void ctrl.setHook(store, profile.harness, false, toaster)}>
        Remove
      </Button>
    {:else}
      {#if hook?.stale === true}
        <Status tone="warn">Sync needed</Status>
      {/if}
      <Button variant="primary" size="sm" {busy} onclick={() => void ctrl.setHook(store, profile.harness, true, toaster)}>
        {hook?.stale === true ? 'Sync' : 'Enable'}
      </Button>
    {/if}
  </div>
{/snippet}

{#if view === null}
  {#if ctrl.error !== null}
    <section class="eliv-set-card">
      <div class="eliv-set-card-pad">
        <Empty icon="alert" title="Project unavailable" compact>{ctrl.error}</Empty>
      </div>
    </section>
  {/if}
{:else}
  {@const project = view.project}
  <button class="eliv-proj-back" type="button" onclick={() => store.openSettings('projects')}>
    <Icon name="arrow-left" />Projects
  </button>
  <section class="eliv-set-card">
    <header class="eliv-set-card-head eliv-proj-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">{project.name}</h2>
        <p class="eliv-proj-path">
          <PathText path={project.root_path} class="eliv-proj-path-text" />
          <CopyButton text={project.root_path} label="Copy folder path" />
        </p>
      </div>
      <div class="eliv-proj-head-act">
        <Button variant="primary" size="sm" icon="plus" onclick={() => store.openNewSession(project.id)}>
          Start session
        </Button>
      </div>
    </header>
    <div class="eliv-set-card-body">
      <Rows>
        {#if cfgName === null}
          <Row title="Name">
            {#snippet control()}
              <div class="eliv-proj-name-field">
                <Input
                  bind:value={ctrl.nameDraft}
                  label="Project name"
                  disabled={ctrl.saving === 'name'}
                  onchange={() => ctrl.rename(store, toaster)}
                />
              </div>
            {/snippet}
          </Row>
        {/if}
        <Row title="Default profile">
          {#snippet control()}
            {#if cfgProfile !== null}
              {@render fromConfig(profileLabel(cfgProfile))}
            {:else}
              <Select
                label="Default profile"
                value={project.default_profile ?? ''}
                options={profileOptions(store.profiles)}
                fit
                disabled={ctrl.saving === 'profile'}
                onchange={(val) => void ctrl.save(store, 'profile', { default_profile: val === '' ? null : val }, toaster)}
              />
            {/if}
          {/snippet}
        </Row>
        <Row title="Layout" desc={LAYOUT_NOTE}>
          {#snippet control()}
            {#if cfgLayout !== null}
              {@render fromConfig(layoutLabel(cfgLayout))}
            {:else}
              <Select
                label="Layout"
                value={project.layout ?? 'auto'}
                options={layoutOptions(view.layout_detected)}
                fit
                disabled={ctrl.saving === 'layout'}
                onchange={(val) => void ctrl.save(store, 'layout', { layout: asLayoutChoice(val) }, toaster)}
              />
            {/if}
          {/snippet}
        </Row>
        <Row title="Base branches" desc={BASES_NOTE}>
          {#snippet control()}
            {#if cfgBases !== null}
              {@render fromConfig('config.toml')}
            {/if}
          {/snippet}
          {#snippet body()}
            {#if cfgBases !== null}
              <ol class="eliv-proj-base-list">
                {#each cfgBases as ref (ref)}
                  <li class="eliv-proj-base"><span class="eliv-proj-base-ref">{ref}</span></li>
                {/each}
              </ol>
            {:else}
              <BaseBranchesEditor {ctrl} />
            {/if}
          {/snippet}
        </Row>
      </Rows>
    </div>
  </section>

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Actions</h2>
        <p class="eliv-set-card-desc">
          Custom buttons shown in Activity and Command Palette for this project.
        </p>
      </div>
      {#if cfgActions !== null}
        {@render fromConfig('config.toml')}
      {/if}
    </header>
    <div class="eliv-set-card-pad">
      {#if cfgActions !== null}
        <ol class="eliv-proj-action-list">
          {#each cfgActions as action (action.id)}
            <li class="eliv-proj-action">
              <div class="eliv-proj-action-info">
                <div class="eliv-proj-action-top">
                  <span class="eliv-proj-action-label">{action.label}</span>
                  <span class="eliv-proj-action-mode" data-mode={action.mode}>{actionModeLabel(action.mode)}</span>
                </div>
                <div class="eliv-proj-action-cmd">{action.command}</div>
                {#if action.cwd !== null}
                  <div class="eliv-proj-action-cwd">in {action.cwd}</div>
                {/if}
              </div>
            </li>
          {/each}
        </ol>
      {:else}
        <ProjectActionsEditor {ctrl} />
      {/if}
    </div>
  </section>

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Profiles</h2>
      </div>
      {#if store.profiles.length === 0}
        <Button variant="secondary" size="sm" icon="plus" onclick={() => store.openSettings('profiles')}>
          Add profile
        </Button>
      {/if}
    </header>
    {#if store.profiles.length === 0}
      <div class="eliv-set-card-pad">
        <Empty icon="sliders" title="No profiles configured" compact>
          Add a CLI profile in Settings → Profiles to check hook readiness here.
        </Empty>
      </div>
    {:else}
      <div class="eliv-set-card-body">
        <Rows>
          {#each store.profiles as profile (profile.name)}
            <Row title={profile.label} desc={harnessDesc(profile, project.root_path)}>
              {#snippet lead()}
                <HarnessMark harness={profile.harness} size="md" badge={store.profileBadges.get(profile.name)} />
              {/snippet}
              {#snippet control()}
                {@render harnessControl(profile)}
              {/snippet}
            </Row>
          {/each}
        </Rows>
      </div>
    {/if}
  </section>

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Sessions</h2>
        <p class="eliv-set-card-desc">{countLabel}</p>
      </div>
      <div class="eliv-set-inline">
        {#if count.total > 0}
          <Button variant="secondary" size="sm" onclick={() => ctrl.showInSessionList(store, project.id)}>
            Show in session list
          </Button>
        {/if}
        {#if canImport}
          <Button variant="ghost" size="sm" icon="download" onclick={() => store.openImportSessions(project.id)}>
            Import sessions…
          </Button>
        {/if}
      </div>
    </header>
  </section>

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Remove project</h2>
        <p class="eliv-set-card-desc">Hides it from ELIV. Nothing on disk changes.</p>
      </div>
      <Button variant="danger" size="sm" onclick={() => (ctrl.confirmRemove = true)}>Remove…</Button>
    </header>
  </section>

  <Dialog bind:open={ctrl.confirmRemove} title={`Remove ${project.name}?`}>
    Its sessions and transcripts stay. Adding the folder again brings it back.
    {#if config !== null}
      It is listed in config.toml, so it also returns when ELIV restarts.
    {/if}
    {#snippet foot()}
      <Button variant="secondary" onclick={() => (ctrl.confirmRemove = false)}>Cancel</Button>
      <Button variant="danger" onclick={() => void ctrl.remove(store, toaster)}>Remove</Button>
    {/snippet}
  </Dialog>
{/if}
