<script lang="ts">
  import { useWorkbench } from '$core';
  import ActionExplorerView from './ActionExplorerView.svelte';
  import AutomationsView from './AutomationsView.svelte';
  import RunDetailView from './RunDetailView.svelte';
  import StudioView from './StudioView.svelte';

  const store = useWorkbench();

  $effect(() => {
    void store.workflows.ensureLoaded();
  });
</script>

{#if store.workflows.section === 'actions'}
  <ActionExplorerView />
{:else if store.workflows.section === 'automations'}
  <AutomationsView />
{:else if store.workflows.section === 'studio'}
  <StudioView />
{:else}
  <RunDetailView />
{/if}
