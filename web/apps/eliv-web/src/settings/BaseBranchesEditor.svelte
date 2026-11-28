<script lang="ts">
  import { Button, Input, useToaster } from 'veil-ui';
  import { moveItem, useWorkbench } from '$core';
  import type { ProjectSettingsControl } from './projects-control.svelte';

  let { ctrl }: { ctrl: ProjectSettingsControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const bases = $derived(ctrl.settings?.project.base_branches ?? []);
  const busy = $derived(ctrl.saving === 'bases');
</script>

<div class="eliv-proj-bases">
  {#if bases.length > 0}
    <ol class="eliv-proj-base-list">
      {#each bases as ref, index (ref)}
        <li class="eliv-proj-base">
          <span class="eliv-proj-base-ref">{ref}</span>
          <span class="eliv-proj-base-acts">
            <Button
              variant="ghost"
              size="sm"
              icon="chevron-up"
              label={`Move ${ref} up`}
              disabled={busy || index === 0}
              onclick={() => ctrl.setBases(store, moveItem(bases, index, -1), toaster)}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="chevron-down"
              label={`Move ${ref} down`}
              disabled={busy || index === bases.length - 1}
              onclick={() => ctrl.setBases(store, moveItem(bases, index, 1), toaster)}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="x"
              label={`Remove ${ref}`}
              disabled={busy}
              onclick={() =>
                ctrl.setBases(
                  store,
                  bases.filter((_, i) => i !== index),
                  toaster,
                )}
            />
          </span>
        </li>
      {/each}
    </ol>
  {/if}
  <div class="eliv-set-inline">
    <Input
      bind:value={ctrl.baseDraft}
      label="Base branch"
      placeholder="origin/main"
      mono
      fit
      onkeydown={(event) => {
        if (event.key === 'Enter') ctrl.addBase(store, toaster);
      }}
    />
    <Button
      variant="secondary"
      size="sm"
      {busy}
      disabled={ctrl.baseDraft.trim() === ''}
      onclick={() => ctrl.addBase(store, toaster)}
    >
      Add
    </Button>
  </div>
</div>
