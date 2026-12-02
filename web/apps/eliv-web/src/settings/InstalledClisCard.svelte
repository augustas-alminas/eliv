<script lang="ts">
  import { Button, Row, Rows, useToaster } from 'veil-ui';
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

  function binaryDesc(group: UpdatableBinaryGroup): string {
    if (group.profiles.length > 1) {
      return `Used by ${group.profiles.map((p) => p.name).join(', ')} · ${group.binaryPath}`;
    }
    return group.binaryPath;
  }

  function isGroupProbing(group: UpdatableBinaryGroup): boolean {
    return group.version === undefined && group.profiles.some((p) => store.profileUpdates.isProbing(p.name));
  }

  function isGroupBusy(group: UpdatableBinaryGroup): boolean {
    if (store.profileUpdates.runningForProfile(group.primaryProfile) !== undefined) return true;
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
    <div class="eliv-set-card-body">
      <Rows>
        {#each binaries as group (group.key)}
          {@const busy = isGroupBusy(group)}
          {@const probing = isGroupProbing(group)}
          <Row title={harnessDisplayName(group.harness, group.primaryProfile.label)} desc={binaryDesc(group)}>
            {#snippet lead()}
              <HarnessMark harness={group.harness} size="md" />
            {/snippet}
            {#snippet control()}
              <div class="eliv-set-inline">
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
                  {busy}
                  onclick={() => void ctrl.runProfileUpdate(store, group.primaryProfile.name, toaster)}
                >
                  {busy ? 'Updating…' : 'Check for updates'}
                </Button>
              </div>
            {/snippet}
          </Row>
        {/each}
      </Rows>
    </div>
  </section>
{/if}
