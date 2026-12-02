<script lang="ts">
  import { useWorkbench } from '$core';
  import ProfileEditor from './ProfileEditor.svelte';
  import ProfilesList from './ProfilesList.svelte';
  import { ProfilesControl } from './profiles-control.svelte';
  import './profiles.css';

  const store = useWorkbench();
  const ctrl = new ProfilesControl();

  $effect(() => {
    void ctrl.loadPresets(store);
    void store.profileUpdates.refreshVersions(store, false).catch(() => {});
  });
</script>

{#if ctrl.mode === 'list'}
  <ProfilesList {ctrl} />
{:else}
  <ProfileEditor {ctrl} />
{/if}
