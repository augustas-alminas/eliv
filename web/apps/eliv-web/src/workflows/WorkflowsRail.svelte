<script lang="ts">
  import { Badge, Icon, ListItem, NavItem, NavList, Popover, Search, Status, Time } from 'veil-ui';
  import { useWorkbench, type WorkflowRunRecord } from '$core';

  type RunFilter = 'all' | 'waiting' | 'running' | 'done';

  const FILTER_OPTIONS: readonly { readonly id: RunFilter; readonly label: string }[] = [
    { id: 'all', label: 'All runs' },
    { id: 'waiting', label: 'Waiting approval' },
    { id: 'running', label: 'Running' },
    { id: 'done', label: 'Finished' },
  ];

  const store = useWorkbench();
  let runQuery = $state('');
  let statusFilter = $state<RunFilter>('all');

  const waitingSessionsCount = $derived(store.waitingSessions.length);
  const enabledAutomationsCount = $derived(store.workflows.bindings.filter((b) => b.enabled).length);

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

  function statusTone(status: WorkflowRunRecord['status']): 'ok' | 'warn' | 'fail' | 'info' | 'neutral' {
    if (status === 'succeeded') return 'ok';
    if (status === 'waiting_approval') return 'warn';
    if (status === 'failed') return 'fail';
    if (status === 'running' || status === 'queued') return 'info';
    return 'neutral';
  }
</script>

{#snippet runCard(run: WorkflowRunRecord)}
  <ListItem
    title={run.trigger_summary}
    dense
    current={store.workflows.section === 'run' && store.workflows.selectedRunId === run.id}
    onselect={() => void store.workflows.loadRunDetail(run.id)}
  >
    {#snippet meta()}
      <span class="eliv-wf-run-meta-row">
        <Status tone={statusTone(run.status)} live={run.status === 'running'}>
          {run.status.replaceAll('_', ' ')}
        </Status>
        <Time value={run.started_at} mode="relative" tip={false} />
      </span>
    {/snippet}
  </ListItem>
{/snippet}

<aside class="eliv-wf-rail" aria-label="Workflows navigation">
  <div class="eliv-wf-rail-top">
    <NavItem
      icon="arrow-left"
      onclick={() => {
        if (store.selectedSessionId !== null) store.selectSession(store.selectedSessionId);
        else store.openOverview();
      }}
    >
      Sessions
      {#snippet end()}
        {#if waitingSessionsCount > 0}<Badge value={waitingSessionsCount} tone="accent" />{/if}
      {/snippet}
    </NavItem>
  </div>

  <div class="eliv-wf-rail-nav">
    <NavList label="Workflows sections">
      <NavItem
        icon="play"
        current={store.workflows.section === 'actions'}
        onclick={() => (store.workflows.section = 'actions')}
      >
        Run Action
      </NavItem>
      <NavItem
        icon="clock"
        current={store.workflows.section === 'automations'}
        onclick={() => (store.workflows.section = 'automations')}
      >
        Automations
        {#snippet end()}
          {#if enabledAutomationsCount > 0}<Badge value={enabledAutomationsCount} />{/if}
        {/snippet}
      </NavItem>
      <NavItem
        icon="layers"
        current={store.workflows.section === 'studio'}
        onclick={() => (store.workflows.section = 'studio')}
      >
        Templates &amp; Studio
      </NavItem>
    </NavList>
  </div>

  <div class="eliv-wf-rail-runs-head">
    <div class="eliv-wf-rail-label">
      <span>Workflow Runs</span>
      {#if store.workflows.pendingApprovals.length > 0}
        <Badge value={store.workflows.pendingApprovals.length} tone="accent" />
      {/if}
    </div>
    <div class="eliv-wf-quiet-search">
      <Search bind:value={runQuery} quiet label="Search workflow runs" placeholder="Search" />
      <Popover
        label="Filter runs"
        icon="filter"
        words={false}
        variant={statusFilter === 'all' ? 'ghost' : 'secondary'}
        size="sm"
        align="end"
      >
        {#snippet children(close)}
          <div class="eliv-wf-filter-pop" role="menu" aria-label="Filter runs by status">
            {#each FILTER_OPTIONS as opt (opt.id)}
              <button
                type="button"
                role="menuitemradio"
                aria-checked={statusFilter === opt.id}
                class="eliv-wf-filter-opt"
                data-active={statusFilter === opt.id ? '' : undefined}
                onclick={() => {
                  statusFilter = opt.id;
                  close();
                }}
              >
                <span>{opt.label}</span>
                {#if statusFilter === opt.id}<Icon name="check" />{/if}
              </button>
            {/each}
          </div>
        {/snippet}
      </Popover>
    </div>
  </div>

  <div class="eliv-wf-rail-runs">
    {#if filteredRuns.length === 0}
      <p class="eliv-wf-sub eliv-wf-pad-sm">No matching workflow runs.</p>
    {:else}
      {#if waitingRuns.length > 0}
        <div class="eliv-wf-rail-group">
          <div class="eliv-wf-rail-group-head">
            <span>Waiting approval</span>
            <Badge value={waitingRuns.length} tone="accent" />
          </div>
          <ul class="eliv-wf-list">
            {#each waitingRuns as run (run.id)}
              {@render runCard(run)}
            {/each}
          </ul>
        </div>
      {/if}

      {#if runningRuns.length > 0}
        <div class="eliv-wf-rail-group">
          <div class="eliv-wf-rail-group-head">
            <span>Running</span>
            <Badge value={runningRuns.length} />
          </div>
          <ul class="eliv-wf-list">
            {#each runningRuns as run (run.id)}
              {@render runCard(run)}
            {/each}
          </ul>
        </div>
      {/if}

      {#if recentRuns.length > 0}
        <div class="eliv-wf-rail-group">
          {#if waitingRuns.length > 0 || runningRuns.length > 0}
            <div class="eliv-wf-rail-group-head"><span>Recent</span></div>
          {/if}
          <ul class="eliv-wf-list">
            {#each recentRuns as run (run.id)}
              {@render runCard(run)}
            {/each}
          </ul>
        </div>
      {/if}
    {/if}
  </div>
</aside>
