<script lang="ts">
  import { Button, Empty, JsonTree, Notice, Segmented, Status, Tag, Time, useToaster, type Segment } from 'veil-ui';
  import { parseGraphJson, startDragWidth, useWorkbench, type WorkflowRunStepRecord } from '$core';
  import { CanvasControl } from './canvas-control.svelte';
  import WorkflowCanvas from './WorkflowCanvas.svelte';

  const STEP_TABS: readonly Segment[] = [
    { value: 'overview', label: 'Overview' },
    { value: 'trace', label: 'Trace' },
    { value: 'io', label: 'I / O' },
  ];

  const store = useWorkbench();
  const toaster = useToaster();
  const canvasCtrl = new CanvasControl();

  const DEFAULT_INSPECTOR_WIDTH = 360;

  let inspectorOpen = $state(true);
  let inspectorWidth = $state(DEFAULT_INSPECTOR_WIDTH);
  let resizingInspector = $state(false);
  let stepTab = $state<'overview' | 'trace' | 'io'>('overview');
  let retrying = $state(false);

  function onResizeInspector(event: PointerEvent): void {
    if (event.button !== 0) return;
    event.preventDefault();
    resizingInspector = true;
    const maxW = Math.max(260, Math.min(680, Math.floor(globalThis.innerWidth * 0.55)));
    startDragWidth(
      event,
      inspectorWidth,
      -1,
      { min: 260, max: maxW },
      (w) => {
        inspectorWidth = w;
      },
      () => {
        resizingInspector = false;
      },
    );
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
        <Button variant={inspectorOpen ? 'secondary' : 'ghost'} size="sm" icon="sliders" onclick={() => (inspectorOpen = !inspectorOpen)}>
          Inspector
        </Button>
      </div>
    </header>

    {#if detail.run.error_message !== null}
      <div style:padding="8px 12px">
        <Notice tone="fail" title="Run failed">{detail.run.error_message}</Notice>
      </div>
    {/if}

    <div class="eliv-wf-studio-body" data-resizing={resizingInspector ? '' : undefined}>
      <WorkflowCanvas
        {graph}
        rootName={detail.run.trigger_summary}
        catalog={store.workflows.catalog}
        ctrl={canvasCtrl}
        readOnly
        {stepByNodeId}
      />

      {#if inspectorOpen}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class="eliv-wf-insp-handle"
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize step inspector"
          data-resizing={resizingInspector ? '' : undefined}
          onpointerdown={onResizeInspector}
          ondblclick={() => (inspectorWidth = DEFAULT_INSPECTOR_WIDTH)}
        ></div>
        <aside class="eliv-wf-inspector" aria-label="Step inspector" style:width={`${String(inspectorWidth)}px`}>
          <header class="eliv-wf-inspector-head">
            <div style:min-width="0">
              <div class="eliv-wf-inspector-title">{selectedStep?.node_id ?? 'Run summary'}</div>
              {#if selectedStep !== null}<Tag face="mono">{selectedStep.node_kind}</Tag>{/if}
            </div>
            <Button variant="ghost" size="sm" icon="x" label="Collapse inspector" onclick={() => (inspectorOpen = false)} />
          </header>

          <div class="eliv-wf-inspector-tabs">
            <Segmented
              label="Step inspector tab"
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
                <Status tone={statusTone(selectedStep.status)}>{selectedStep.status}</Status>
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
              <strong>Input</strong>
              <pre class="eliv-wf-pre">{JSON.stringify(selectedStep.input ?? {}, null, 2)}</pre>
              <strong>Output</strong>
              <pre class="eliv-wf-pre">{JSON.stringify(selectedStep.output ?? {}, null, 2)}</pre>
            {/if}
          </div>
        </aside>
      {/if}
    </div>
  {/if}
</div>
