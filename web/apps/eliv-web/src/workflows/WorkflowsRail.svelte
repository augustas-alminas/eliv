<script lang="ts">
  import { Badge, Icon, Search, Segmented, Time, type Segment } from 'veil-ui';
  import { useWorkbench, type WorkflowRunRecord } from '$core';
  import StudioRailNodes from './StudioRailNodes.svelte';
  import StudioRailTemplates from './StudioRailTemplates.svelte';

  type RunFilter = 'all' | 'waiting' | 'running' | 'done';

  const STUDIO_RAIL_TABS: readonly Segment[] = [
    { value: 'templates', label: 'Templates' },
    { value: 'nodes', label: 'Nodes' },
    { value: 'runs', label: 'Runs' },
  ];

  const store = useWorkbench();
  let runQuery = $state('');
  let statusFilter = $state<RunFilter>('all');

  const waitingSessionsCount = $derived(store.waitingSessions.length);
  const enabledAutomationsCount = $derived(store.workflows.bindings.filter((b) => b.enabled).length);
  const showStudioTabs = $derived(store.workflows.section === 'studio');

  const filteredRuns = $derived.by((): readonly WorkflowRunRecord[] => {
    const q = runQuery.trim().toLowerCase();
    return store.workflows.runs.filter((r) => {
      if (statusFilter === 'waiting' && r.status !== 'waiting_approval') return false;
      if (statusFilter === 'running' && r.status !== 'running' && r.status !== 'queued') return false;
      if (statusFilter === 'done' && r.status !== 'succeeded' && r.status !== 'failed' && r.status !== 'cancelled') {
        return false;
      }
      if (q === '') return true;
      return r.trigger_summary.toLowerCase().includes(q) || r.status.toLowerCase().includes(q);
    });
  });

  const waitingRuns = $derived(filteredRuns.filter((r) => r.status === 'waiting_approval'));
  const runningRuns = $derived(filteredRuns.filter((r) => r.status === 'running' || r.status === 'queued'));
  const recentRuns = $derived(
    filteredRuns.filter((r) => r.status !== 'waiting_approval' && r.status !== 'running' && r.status !== 'queued'),
  );
</script>

{#snippet runCard(run: WorkflowRunRecord)}
  <button
    type="button"
    class="eliv-wf-run-item"
    data-status={run.status}
    data-active={store.workflows.section === 'run' && store.workflows.selectedRunId === run.id ? '' : undefined}
    onclick={() => void store.workflows.loadRunDetail(run.id)}
  >
    <span class="eliv-wf-run-top">
      <span class="eliv-wf-dot" data-status={run.status}></span>
      <span class="eliv-wf-run-title">{run.trigger_summary}</span>
    </span>
    <span class="eliv-wf-run-meta">
      <span>{run.status.replaceAll('_', ' ')}</span>
      <Time value={run.started_at} mode="relative" tip={false} />
    </span>
  </button>
{/snippet}

<aside class="eliv-wf-rail" aria-label="Workflows navigation">
  <div class="eliv-wf-rail-top">
    <button type="button" class="eliv-wf-back-btn" data-grow="" onclick={() => store.openOverview()}>
      <Icon name="arrow-left" />
      <span>Sessions</span>
      {#if waitingSessionsCount > 0}
        <Badge value={waitingSessionsCount} tone="accent" />
      {/if}
    </button>
    <button
      type="button"
      class="eliv-wf-back-btn"
      title="Workflows settings"
      aria-label="Workflows settings"
      onclick={() => store.openSettings('workflows')}
    >
      <Icon name="sliders" />
    </button>
  </div>

  <nav class="eliv-wf-rail-nav" aria-label="Workflows sections">
    <button
      type="button"
      class="eliv-wf-nav-btn"
      data-active={store.workflows.section === 'actions' ? '' : undefined}
      onclick={() => (store.workflows.section = 'actions')}
    >
      <span class="eliv-wf-nav-lead"><Icon name="play" /><span>Run Action</span></span>
    </button>
    <button
      type="button"
      class="eliv-wf-nav-btn"
      data-active={store.workflows.section === 'automations' ? '' : undefined}
      onclick={() => (store.workflows.section = 'automations')}
    >
      <span class="eliv-wf-nav-lead"><Icon name="clock" /><span>Automations</span></span>
      {#if enabledAutomationsCount > 0}
        <Badge value={enabledAutomationsCount} />
      {/if}
    </button>
    <button
      type="button"
      class="eliv-wf-nav-btn"
      data-active={store.workflows.section === 'studio' ? '' : undefined}
      onclick={() => (store.workflows.section = 'studio')}
    >
      <span class="eliv-wf-nav-lead"><Icon name="layers" /><span>Templates &amp; Studio</span></span>
    </button>
  </nav>

  {#if showStudioTabs}
    <div class="eliv-wf-rail-tabs">
      <Segmented
        label="Studio sidebar"
        value={store.workflows.studioRailTab}
        segments={STUDIO_RAIL_TABS}
        onchange={(v) => {
          if (v === 'templates' || v === 'nodes' || v === 'runs') store.workflows.studioRailTab = v;
        }}
      />
    </div>
  {/if}

  {#if showStudioTabs && store.workflows.studioRailTab === 'templates'}
    <StudioRailTemplates />
  {:else if showStudioTabs && store.workflows.studioRailTab === 'nodes'}
    <StudioRailNodes />
  {:else}
    <div class="eliv-wf-rail-runs-head">
      <div class="eliv-wf-rail-label">
        <span>Workflow Runs</span>
        {#if store.workflows.pendingApprovals.length > 0}
          <Badge value={store.workflows.pendingApprovals.length} tone="accent" />
        {/if}
      </div>
      <Search bind:value={runQuery} label="Search workflow runs" placeholder="Filter runs…" />
      <div class="eliv-wf-filter-row" role="tablist" aria-label="Filter runs by status">
        {#each [
          { id: 'all', label: 'All' },
          { id: 'waiting', label: 'Waiting' },
          { id: 'running', label: 'Running' },
          { id: 'done', label: 'Done' },
        ] as chip (chip.id)}
          <button
            type="button"
            class="eliv-wf-chip"
            data-active={statusFilter === chip.id ? '' : undefined}
            onclick={() => (statusFilter = chip.id as RunFilter)}
          >
            {chip.label}
          </button>
        {/each}
      </div>
    </div>

    <div class="eliv-wf-rail-runs">
      {#if filteredRuns.length === 0}
        <p class="eliv-wf-sub" style:padding="8px">No matching workflow runs.</p>
      {:else}
        {#if waitingRuns.length > 0}
          <div class="eliv-wf-rail-group">
            <div class="eliv-wf-rail-group-head">
              <span>Waiting approval</span>
              <Badge value={waitingRuns.length} tone="accent" />
            </div>
            {#each waitingRuns as run (run.id)}
              {@render runCard(run)}
            {/each}
          </div>
        {/if}

        {#if runningRuns.length > 0}
          <div class="eliv-wf-rail-group">
            <div class="eliv-wf-rail-group-head">
              <span>Running</span>
              <Badge value={runningRuns.length} />
            </div>
            {#each runningRuns as run (run.id)}
              {@render runCard(run)}
            {/each}
          </div>
        {/if}

        {#if recentRuns.length > 0}
          <div class="eliv-wf-rail-group">
            {#if waitingRuns.length > 0 || runningRuns.length > 0}
              <div class="eliv-wf-rail-group-head"><span>Recent</span></div>
            {/if}
            {#each recentRuns as run (run.id)}
              {@render runCard(run)}
            {/each}
          </div>
        {/if}
      {/if}
    </div>
  {/if}
</aside>
