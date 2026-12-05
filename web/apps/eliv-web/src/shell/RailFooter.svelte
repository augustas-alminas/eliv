<script lang="ts">
  import { Badge, Icon, Status } from 'veil-ui';
  import { desktopUpdates, useWorkbench } from '$core';

  const store = useWorkbench();
</script>

<footer class="eliv-rail-foot">
  {#if desktopUpdates.isApplying || (!store.connected && !store.loading)}
    <div class="eliv-rail-foot-status">
      <Status tone={desktopUpdates.isApplying ? 'info' : 'warn'}>
        {desktopUpdates.isApplying ? 'Restarting to update…' : 'Reconnecting…'}
      </Status>
    </div>
  {/if}
  {#if store.showWorkflowsChrome || store.view === 'workflows'}
    <button
      class="eliv-rail-foot-btn"
      type="button"
      data-active={store.view === 'workflows' ? '' : undefined}
      onclick={() => store.openWorkflows()}
    >
      <Icon name="layers" />
      <span>Workflows</span>
      {#if store.workflows.pendingApprovals.length > 0}
        <Badge value={store.workflows.pendingApprovals.length} tone="accent" />
      {/if}
    </button>
  {/if}
  <button
    class="eliv-rail-foot-btn"
    type="button"
    data-active={store.view === 'settings' ? '' : undefined}
    onclick={() => store.openSettings()}
  >
    <Icon name="sliders" />
    <span>Settings</span>
  </button>
</footer>
