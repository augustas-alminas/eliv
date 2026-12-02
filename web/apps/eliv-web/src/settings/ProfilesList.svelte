<script lang="ts">
  import { Button, Empty, Icon, Row, Rows, Status, Tag, useToaster } from 'veil-ui';
  import { HarnessMark, useWorkbench, type ProfilePublic } from '$core';
  import CacheWarningsSection from './CacheWarningsSection.svelte';
  import type { ProfilesControl } from './profiles-control.svelte';
  import { hookModeLabel } from './settings-control.svelte';

  let { ctrl }: { ctrl: ProfilesControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const unconfiguredPresets = $derived(ctrl.presets.filter((p) => !p.already_configured));
  const hasAgentProfiles = $derived(store.profiles.some((p) => p.harness !== 'shell'));
  const hasUpdatableProfiles = $derived(
    store.profiles.some((p) => p.available && p.harness !== 'shell' && p.supports_update !== false),
  );
  const refreshingVersions = $derived(store.profileUpdates.probingNames.size > 0);

  function profileSubtitle(profile: ProfilePublic): string {
    if (!profile.available) return `${profile.binary} not found on PATH`;
    const parts = [profile.binary, hookModeLabel(profile.hook_mode, profile.harness)];
    if (profile.config_dir !== undefined) parts.push(profile.config_dir);
    return parts.join(' · ');
  }

  function canUpdate(profile: ProfilePublic): boolean {
    return profile.available && profile.harness !== 'shell' && profile.supports_update !== false;
  }

  async function refreshAllVersions(): Promise<void> {
    try {
      await store.profileUpdates.refreshVersions(store, true);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Could not refresh CLI versions');
    }
  }
</script>

<section class="eliv-set-card">
  <header class="eliv-set-card-head">
    <div class="eliv-set-card-copy">
      <h2 class="eliv-set-card-title">Profiles</h2>
      <p class="eliv-set-card-desc">
        Configured CLI instances and presets ELIV can launch. ELIV never modifies global configs (~/.claude, ~/.gemini,
        ~/.pi).
      </p>
    </div>
    <div class="eliv-set-inline">
      {#if hasUpdatableProfiles}
        <Button
          variant="ghost"
          size="sm"
          icon="refresh"
          label="Refresh installed CLI versions"
          busy={refreshingVersions}
          onclick={() => void refreshAllVersions()}
        />
      {/if}
      <Button variant="primary" size="sm" icon="plus" onclick={() => ctrl.startCreate(store)}>Add profile</Button>
    </div>
  </header>

  {#if store.profiles.length === 0}
    <div class="eliv-set-card-pad">
      <Empty icon="sliders" title="No profiles yet" compact>
        Add a detected CLI below, or create a custom profile for an API-key setup, flag preset, or alternate binary
        path.
      </Empty>
    </div>
  {:else}
    <ul class="eliv-proj-list">
      {#each store.profiles as profile (profile.name)}
        {@const updatable = canUpdate(profile)}
        {@const activeRun = store.profileUpdates.runningForProfile(profile)}
        {@const busyUpdate = activeRun !== undefined || store.profileUpdates.startingProfile === profile.name}
        {@const probing = store.profileUpdates.isProbing(profile.name) && profile.version === undefined}
        <li class="eliv-proj-list-row eliv-prof-row">
          <button
            class="eliv-prof-row-main"
            type="button"
            aria-label={`${profile.label} profile settings`}
            onclick={() => void ctrl.openEdit(store, profile.name)}
          >
            <span class="eliv-prof-row-mark" aria-hidden="true">
              <HarnessMark harness={profile.harness} size="md" badge={store.profileBadges.get(profile.name)} />
            </span>
            <span class="eliv-proj-item-main">
              <span class="eliv-proj-item-top">
                <span class="eliv-proj-item-name">{profile.label}</span>
                <Tag face="mono">{profile.name}</Tag>
                {#if profile.allow_delegation}
                  <Tag face="mono">delegate</Tag>
                {:else if profile.supports_delegation}
                  <Tag face="mono">opt-in</Tag>
                {/if}
              </span>
              <span class="eliv-prof-row-sub">{profileSubtitle(profile)}</span>
            </span>
            <span class="eliv-proj-item-end">
              {#if hasUpdatableProfiles}
                <span class="eliv-prof-ver">
                  {#if probing}
                    <span class="eliv-prof-ver-skel" aria-label="Checking version"></span>
                  {:else if profile.version !== undefined}
                    v{profile.version}
                  {/if}
                </span>
              {/if}
              {#if !profile.available}
                <Status tone="neutral">Missing</Status>
              {:else if profile.hook_mode === 'project_local'}
                <Status tone="info">Per-project</Status>
              {:else}
                <Status tone="ok">Ready</Status>
              {/if}
            </span>
          </button>
          <span class="eliv-prof-row-trail">
            {#if hasUpdatableProfiles}
              <span class="eliv-prof-row-act">
                {#if updatable}
                  <Button
                    variant="ghost"
                    size="sm"
                    busy={busyUpdate}
                    onclick={() => void ctrl.runProfileUpdate(store, profile.name, toaster)}
                  >
                    {busyUpdate ? 'Updating' : 'Update'}
                  </Button>
                {/if}
              </span>
            {/if}
            <button
              type="button"
              class="eliv-prof-row-chev"
              aria-label={`Open ${profile.label} settings`}
              onclick={() => void ctrl.openEdit(store, profile.name)}
            >
              <Icon name="chevron-right" />
            </button>
          </span>
        </li>
      {/each}
    </ul>
  {/if}
</section>

{#if unconfiguredPresets.length > 0 || (store.profiles.length === 0 && ctrl.presetsLoading)}
  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Detected on PATH</h2>
        <p class="eliv-set-card-desc">Add official CLIs with safe defaults in one click.</p>
      </div>
    </header>
    <div class="eliv-set-card-body">
      <Rows>
        {#each unconfiguredPresets as preset (preset.id)}
          <Row
            title={preset.label}
            desc={preset.detected ? (preset.resolved_path ?? preset.binary) : `${preset.binary} not found on PATH`}
          >
            {#snippet lead()}
              <HarnessMark harness={preset.harness} size="md" />
            {/snippet}
            {#snippet control()}
              <div class="eliv-set-inline">
                {#if preset.detected}
                  <Status tone="ok">Found</Status>
                  <Button
                    variant="secondary"
                    size="sm"
                    icon="plus"
                    busy={ctrl.busyPresetId === preset.id}
                    onclick={() => void ctrl.quickAddPreset(store, preset, toaster)}
                  >
                    Add
                  </Button>
                {:else}
                  <Status tone="neutral">Not found</Status>
                  <Button variant="ghost" size="sm" onclick={() => ctrl.startCreate(store, preset)}>Configure…</Button>
                {/if}
              </div>
            {/snippet}
          </Row>
        {/each}
      </Rows>
    </div>
  </section>
{/if}

{#if hasAgentProfiles}
  <CacheWarningsSection />
{/if}
