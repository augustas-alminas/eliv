<script lang="ts">
  import {
    ActivityRail,
    Button,
    Empty,
    JsonTree,
    Notice,
    Segmented,
    Status,
    Tag,
    Time,
    useToaster,
    type ActivityRailItem,
    type Segment,
  } from 'veil-ui';
  import { parseGraphJson, useWorkbench, type WorkflowRunStepRecord } from '$core';
  import { CanvasControl } from './canvas-control.svelte';
  import WorkflowCanvas from './WorkflowCanvas.svelte';

  const STEP_TABS: readonly Segment[] = [
    { value: 'overview', label: 'Overview' },
    { value: 'trace', label: 'Trace' },
    { value: 'io', label: 'I / O' },
  ];

  const INSPECTOR_ITEMS: readonly ActivityRailItem[] = [{ id: 'step', label: 'Step inspector', icon: 'sliders' }];

  const store = useWorkbench();
  const toaster = useToaster();
  const canvasCtrl = new CanvasControl();

  let inspectorOpen = $state(true);
  let inspectorWidth = $state(360);
  let stepTab = $state<'overview' | 'trace' | 'io'>('overview');
  let retrying = $state(false);
  let cancelling = $state(false);

  interface ManagedTraceSummary {
    readonly remoteId: string;
    readonly remoteStatus: string | null;
    readonly resumed: boolean;
    readonly activeDurationMs: number;
    readonly sessionCostCents: number;
    readonly costNotice: string | null;
  }

  function extractManagedTrace(step: WorkflowRunStepRecord | null): ManagedTraceSummary | null {
    const raw = step?.trace;
    if (raw === null || raw === undefined || typeof raw !== 'object' || Array.isArray(raw)) {
      return null;
    }
    const obj = raw as Record<string, unknown>;
    if (typeof obj['remote_id'] !== 'string' || obj['remote_id'].trim() === '') return null;
    return {
      remoteId: obj['remote_id'],
      remoteStatus: typeof obj['remote_status'] === 'string' ? obj['remote_status'] : null,
      resumed: obj['resumed'] === true,
      activeDurationMs: typeof obj['active_duration_ms'] === 'number' ? obj['active_duration_ms'] : 0,
      sessionCostCents: typeof obj['session_cost_cents'] === 'number' ? obj['session_cost_cents'] : 0,
      costNotice: typeof obj['cost_notice'] === 'string' ? obj['cost_notice'] : null,
    };
  }

  function formatDurationShort(ms: number): string {
    const secs = Math.max(1, Math.round(ms / 1000));
    if (secs < 60) return `${String(secs)}s`;
    const mins = Math.floor(secs / 60);
    const rem = secs % 60;
    return rem === 0 ? `${String(mins)}m` : `${String(mins)}m ${String(rem)}s`;
  }

  const detail = $derived(store.workflows.activeRunDetail);
  const graph = $derived(detail === null ? null : parseGraphJson(detail.run.graph_snapshot));
  const stepByNodeId = $derived.by(() => {
    const map = new Map<string, WorkflowRunStepRecord>();
    if (detail === null) return map;
    for (const s of detail.steps) map.set(s.node_id, s);
    return map;
  });
  const selectedStep = $derived.by(() => {
    if (detail === null) return null;
    if (canvasCtrl.primaryNodeId !== null) {
      return stepByNodeId.get(canvasCtrl.primaryNodeId) ?? null;
    }
    return detail.steps.at(-1) ?? null;
  });
  const pendingApproval = $derived(detail?.approvals.find((a) => a.status === 'pending') ?? null);
  const managedTrace = $derived(extractManagedTrace(selectedStep));
  const isCancellable = $derived(
    detail !== null && (detail.run.status === 'running' || detail.run.status === 'queued'),
  );

  function statusTone(status: string): 'ok' | 'warn' | 'fail' | 'info' | 'neutral' {
    if (status === 'succeeded') return 'ok';
    if (status === 'waiting_approval') return 'warn';
    if (status === 'failed') return 'fail';
    if (status === 'running' || status === 'queued') return 'info';
    return 'neutral';
  }

  async function retryRun(): Promise<void> {
    if (detail === null) return;
    retrying = true;
    try {
      await store.workflows.api.retryRun(detail.run.id);
      toaster.show('Retrying workflow from failed step…');
      await store.workflows.loadRunDetail(detail.run.id);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Retry failed');
    } finally {
      retrying = false;
    }
  }

  async function cancelRun(): Promise<void> {
    if (detail === null) return;
    cancelling = true;
    try {
      await store.workflows.api.cancelRun(detail.run.id);
      toaster.show('Cancelled workflow run');
      await store.workflows.loadRunDetail(detail.run.id);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Cancel failed');
    } finally {
      cancelling = false;
    }
  }
</script>

<div class="eliv-wf-stage">
  {#if detail === null || graph === null}
    <div class="eliv-wf-scroll">
      <Empty icon="activity" title="Select a workflow run">
        Pick a run from the left rail to inspect its execution graph and step outputs.
      </Empty>
    </div>
  {:else}
    <header class="eliv-wf-studio-bar">
      <div class="eliv-wf-row">
        <strong>{detail.run.trigger_summary}</strong>
        <Status tone={statusTone(detail.run.status)} live={detail.run.status === 'running'}>
          {detail.run.status.replaceAll('_', ' ')}
        </Status>
        {#if detail.run.dry_run}<Tag face="mono">dry-run</Tag>{/if}
        <Tag face="mono">{detail.run.total_input_tokens + detail.run.total_output_tokens} tok</Tag>
        {#if detail.run.est_cost_cents > 0}
          <Tag face="mono">${(detail.run.est_cost_cents / 100).toFixed(2)}</Tag>
        {/if}
      </div>

      <div class="eliv-wf-row">
        {#if pendingApproval !== null}
          <Button variant="primary" size="sm" icon="shield" onclick={() => store.workflows.openApprovalDrawer(pendingApproval.id)}>
            Review approval
          </Button>
        {/if}
        {#if detail.run.handoff_session_id !== null}
          <Button variant="primary" size="sm" icon="terminal" onclick={() => store.selectSession(detail.run.handoff_session_id ?? '')}>
            Open live session
          </Button>
        {/if}
        {#if isCancellable}
          <Button variant="secondary" size="sm" icon="x" disabled={cancelling} onclick={() => void cancelRun()}>
            Cancel
          </Button>
        {/if}
        {#if detail.run.status === 'failed'}
          <Button variant="secondary" size="sm" icon="refresh" disabled={retrying} onclick={() => void retryRun()}>
            Retry from step
          </Button>
        {/if}
      </div>
    </header>

    {#if detail.run.error_message !== null}
      <div class="eliv-wf-banner-pad">
        <Notice tone="fail" title="Run failed">{detail.run.error_message}</Notice>
      </div>
    {/if}

    <div class="eliv-wf-studio-body">
      <WorkflowCanvas
        {graph}
        rootName={detail.run.trigger_summary}
        catalog={store.workflows.catalog}
        ctrl={canvasCtrl}
        readOnly
        {stepByNodeId}
      />

      <ActivityRail
        side="right"
        items={INSPECTOR_ITEMS}
        bind:active={() => (inspectorOpen ? 'step' : null), (next) => (inspectorOpen = next !== null)}
        bind:width={inspectorWidth}
        minWidth={260}
        maxWidth={560}
        label="Step inspector"
        panelTitle={selectedStep?.node_id ?? 'Run summary'}
      >
        {#snippet children()}
          <div class="eliv-wf-drawer-pane">
            {#if selectedStep !== null}
              <div class="eliv-wf-insp-meta-head">
                <Tag face="mono">{selectedStep.node_kind}</Tag>
                <Status tone={statusTone(selectedStep.status)}>{selectedStep.status}</Status>
              </div>
            {/if}

            <div class="eliv-wf-drawer-pivot">
              <Segmented
                label="Step inspector tab"
                size="sm"
                full
                value={stepTab}
                segments={STEP_TABS}
                onchange={(v) => {
                  if (v === 'overview' || v === 'trace' || v === 'io') stepTab = v;
                }}
              />
            </div>

            <div class="eliv-wf-inspector-body">
              {#if selectedStep === null}
                <p class="eliv-wf-sub">Click any node in the graph to inspect its checkpoint.</p>
              {:else if stepTab === 'overview'}
                <div class="eliv-wf-row">
                  <Tag face="mono">attempt #{String(selectedStep.attempt)}</Tag>
                  {#if selectedStep.turns_used > 0}<Tag face="mono">{String(selectedStep.turns_used)} turns</Tag>{/if}
                </div>
                {#if selectedStep.selected_ports.length > 0}
                  <div class="eliv-wf-row">
                    <span class="eliv-wf-sub">Chosen exit:</span>
                    {#each selectedStep.selected_ports as port (port)}
                      <Tag face="mono">{port}</Tag>
                    {/each}
                  </div>
                {/if}
                {#if selectedStep.started_at !== null}
                  <div class="eliv-wf-sub">Started <Time value={selectedStep.started_at} mode="relative" /></div>
                {/if}
                {#if selectedStep.session_id !== null}
                  <Button variant="secondary" size="sm" icon="terminal" onclick={() => store.selectSession(selectedStep.session_id ?? '')}>
                    Inspect worker session
                  </Button>
                {/if}
                {#if managedTrace !== null}
                  <div class="eliv-wf-row">
                    <span class="eliv-wf-sub">Remote session:</span>
                    <Tag face="mono">{managedTrace.remoteId}</Tag>
                    {#if managedTrace.remoteStatus !== null}
                      <Tag face="mono">{managedTrace.remoteStatus}</Tag>
                    {/if}
                    {#if managedTrace.resumed}
                      <Tag face="ui">Resumed</Tag>
                    {/if}
                  </div>
                  {#if managedTrace.activeDurationMs > 0 || managedTrace.sessionCostCents > 0}
                    <div class="eliv-wf-row">
                      {#if managedTrace.activeDurationMs > 0}
                        <Tag face="mono">active {formatDurationShort(managedTrace.activeDurationMs)}</Tag>
                      {/if}
                      {#if managedTrace.sessionCostCents > 0}
                        <Tag face="mono">session fee ${(managedTrace.sessionCostCents / 100).toFixed(2)}</Tag>
                      {/if}
                    </div>
                  {/if}
                  {#if managedTrace.costNotice !== null}
                    <Notice tone="info" title="Cloud session billing">{managedTrace.costNotice}</Notice>
                  {/if}
                {/if}
                {#if selectedStep.error_message !== null}
                  <Notice tone="fail" title="Step failed">{selectedStep.error_message}</Notice>
                {/if}
              {:else if stepTab === 'trace'}
                {#if selectedStep.trace !== null && selectedStep.trace !== undefined}
                  <JsonTree label="Step execution trace" value={selectedStep.trace} />
                {:else}
                  <p class="eliv-wf-sub">No tool trace recorded for this step.</p>
                {/if}
              {:else}
                <span class="eliv-wf-insp-sec">Input</span>
                <pre class="eliv-wf-pre">{JSON.stringify(selectedStep.input ?? {}, null, 2)}</pre>
                <span class="eliv-wf-insp-sec">Output</span>
                <pre class="eliv-wf-pre">{JSON.stringify(selectedStep.output ?? {}, null, 2)}</pre>
              {/if}
            </div>
          </div>
        {/snippet}
      </ActivityRail>
    </div>
  {/if}
</div>
