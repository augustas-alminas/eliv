<script lang="ts">
  import { Button, Spinner, Tag, useToaster } from 'veil-ui';
  import {
    deduplicatedUpdatableBinaries,
    harnessDisplayName,
    HarnessMark,
    useWorkbench,
    type UpdatableBinaryGroup,
  } from '$core';
  import type { ProfilesControl } from './profiles-control.svelte';

  let { ctrl }: { ctrl: ProfilesControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const binaries = $derived(deduplicatedUpdatableBinaries(store.profiles));
  const refreshing = $derived(store.profileUpdates.probingNames.size > 0);

  function isGroupProbing(group: UpdatableBinaryGroup): boolean {
    return group.version === undefined && group.profiles.some((p) => store.profileUpdates.isProbing(p.name));
  }

  function isGroupRunning(group: UpdatableBinaryGroup): boolean {
    return store.profileUpdates.runningForProfile(group.primaryProfile) !== undefined;
  }

  function isGroupStarting(group: UpdatableBinaryGroup): boolean {
    return group.profiles.some((p) => store.profileUpdates.startingProfile === p.name);
  }

  async function refreshAllVersions(): Promise<void> {
    try {
      await store.profileUpdates.refreshVersions(store, true);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Could not refresh CLI versions');
    }
  }
</script>

{#if binaries.length > 0}
  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Installed CLIs</h2>
        <p class="eliv-set-card-desc">
          Official CLI binaries used by your profiles. Updates run each harness's own updater in an ephemeral terminal.
        </p>
      </div>
      <Button
        variant="ghost"
        size="sm"
        icon="refresh"
        label="Refresh installed CLI versions"
        busy={refreshing}
        onclick={() => void refreshAllVersions()}
      />
    </header>
    <ul class="eliv-proj-list">
      {#each binaries as group (group.key)}
        {@const running = isGroupRunning(group)}
        {@const starting = !running && isGroupStarting(group)}
        {@const probing = isGroupProbing(group)}
        <li class="eliv-proj-list-row eliv-cli-row">
          <span class="eliv-prof-row-mark" aria-hidden="true">
            <HarnessMark harness={group.harness} size="md" />
          </span>
          <div class="eliv-proj-item-main">
            <div class="eliv-proj-item-top">
              <span class="eliv-proj-item-name">
                {harnessDisplayName(group.harness, group.primaryProfile.label)}
              </span>
              {#each group.profiles as profile (profile.name)}
                <Tag face="mono">{profile.name}</Tag>
              {/each}
            </div>
            <span class="eliv-prof-row-sub" title={group.binaryPath}>{group.binaryPath}</span>
          </div>
          <div class="eliv-proj-item-end">
            <span class="eliv-prof-ver">
              {#if probing}
                <span class="eliv-prof-ver-skel" aria-label="Checking version"></span>
              {:else if group.version !== undefined}
                v{group.version}
              {/if}
            </span>
            <Button
              variant="secondary"
              size="sm"
              busy={starting}
              onclick={() => void ctrl.runProfileUpdate(store, group.primaryProfile.name, toaster)}
            >
              {#if running}
                <Spinner size="xs" tone="info" />View update…
              {:else}
                Check for updates
              {/if}
            </Button>
          </div>
        </li>
      {/each}
    </ul>
  </section>
{/if}
