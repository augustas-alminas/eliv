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
  import AdditionalFolders from './AdditionalFolders.svelte';
  import BaseBranchesEditor from './BaseBranchesEditor.svelte';
  import ProjectActionsEditor from './ProjectActionsEditor.svelte';
  import ProjectLaunchEditor from './ProjectLaunchEditor.svelte';
  import {
    asLayoutChoice,
    layoutOptions,
    profileOptions,
    ProjectSettingsControl,
  } from './projects-control.svelte';

  let { projectId }: { projectId: string } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new ProjectSettingsControl();
  const LAYOUT_NOTE = 'Single git repo, or folder of nested repos.';
  const BASES_NOTE = 'Compare Branch diffs against these refs first.';

  $effect(() => {
    void ctrl.load(store, projectId);
  });

  const view = $derived(ctrl.settings);
  const count = $derived(
    projectSessionCounts(store.rootSessions).get(projectId) ?? { total: 0, live: 0, lastActivity: 0 },
  );
  const canImport = $derived(store.profiles.some((p) => p.supports_import));
  const countLabel = $derived(sessionCountLabel(count));

  function harnessDesc(profile: ProfilePublic, projectRoot: string): string | undefined {
    if (!profile.available) return `${profile.binary} not found on PATH`;
    if (profile.hook_mode !== 'project_local') return undefined;
    const raw = store.providerStatusForProject(projectId, profile.harness)?.path;
    if (raw === null || raw === undefined) return '.agents/hooks.json';
    return projectRelativePath(raw, projectRoot) ?? raw;
  }
</script>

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
        <Row title="Default profile">
          {#snippet control()}
            <Select
              label="Default profile"
              value={project.default_profile ?? ''}
              options={profileOptions(store.profiles)}
              fit
              disabled={ctrl.saving === 'profile'}
              onchange={(val) => void ctrl.save(store, 'profile', { default_profile: val === '' ? null : val }, toaster)}
            />
          {/snippet}
        </Row>
        <Row title="Layout" desc={LAYOUT_NOTE}>
          {#snippet control()}
            <Select
              label="Layout"
              value={project.layout ?? 'auto'}
              options={layoutOptions(view.layout_detected)}
              fit
              disabled={ctrl.saving === 'layout'}
              onchange={(val) => void ctrl.save(store, 'layout', { layout: asLayoutChoice(val) }, toaster)}
            />
          {/snippet}
        </Row>
        <Row title="Base branches" desc={BASES_NOTE}>
          {#snippet body()}
            <BaseBranchesEditor {ctrl} />
          {/snippet}
        </Row>
        <AdditionalFolders {ctrl} />
      </Rows>
    </div>
  </section>

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Launch</h2>
        <p class="eliv-set-card-desc">
          Extra CLI arguments and environment variables applied when launching sessions in this project.
        </p>
      </div>
    </header>
    <ProjectLaunchEditor {ctrl} />
  </section>

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Actions</h2>
        <p class="eliv-set-card-desc">
          Custom buttons shown in Activity and Command Palette for this project.
        </p>
      </div>
    </header>
    <div class="eliv-set-card-pad">
      <ProjectActionsEditor {ctrl} />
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
    {#snippet foot()}
      <Button variant="secondary" onclick={() => (ctrl.confirmRemove = false)}>Cancel</Button>
      <Button variant="danger" onclick={() => void ctrl.remove(store, toaster)}>Remove</Button>
    {/snippet}
  </Dialog>
{/if}
