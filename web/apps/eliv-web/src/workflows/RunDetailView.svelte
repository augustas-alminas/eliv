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
