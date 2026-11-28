<script lang="ts">
  import { Icon } from 'veil-ui';
  import { useWorkbench, type RenderSegment, type ToolWorkStep } from '$core';
  import { renderMarkdown } from './markdown';
  import { formatArgs, type TranscriptControl } from './transcript-control.svelte';

  type WorkSegment = Extract<RenderSegment, { readonly kind: 'work' }>;

  let {
    seg,
    ctrl,
    sessionId,
  }: {
    seg: WorkSegment;
    ctrl: TranscriptControl;
    sessionId: string;
  } = $props();

  const store = useWorkbench();
  const single = $derived(seg.steps.length === 1 ? seg.steps[0] : undefined);
  const open = $derived(ctrl.expandedKeys.has(seg.key));

  function openFile(path: string): void {
    store.openPreviewFile(path, { sessionId, source: 'terminal_link' });
  }
</script>

{#snippet toolDetail(step: ToolWorkStep)}
  <div class="eliv-tr-detail">
    {#if step.detailKind === 'command' && step.commandText !== null}
      <div class="eliv-tr-detail-block">
        <div class="eliv-tr-detail-label">Command</div>
        <pre class="eliv-tr-pre eliv-tr-cmd">$ {step.commandText}</pre>
      </div>
    {:else if step.detailKind === 'diff'}
      <div class="eliv-tr-detail-block">
        {#if step.filePath !== null}
          <button class="eliv-tr-file-btn" type="button" onclick={() => openFile(step.filePath ?? '')}>
            <Icon name="file" />
            <span>{step.filePath}</span>
          </button>
        {/if}
        <div class="eliv-tr-diff">
          {#each step.diffLines as line, idx (idx)}
            <div class="eliv-tr-diff-line" data-kind={line.kind}>
              <span class="eliv-tr-diff-sign">{line.kind === 'add' ? '+' : '-'}</span>
              <span class="eliv-tr-diff-text">{line.text}</span>
            </div>
          {/each}
        </div>
      </div>
    {:else if step.detailKind === 'write' && step.writeContent !== null}
      <div class="eliv-tr-detail-block">
        {#if step.filePath !== null}
          <button class="eliv-tr-file-btn" type="button" onclick={() => openFile(step.filePath ?? '')}>
            <Icon name="file" />
            <span>{step.filePath}</span>
          </button>
        {/if}
        <pre class="eliv-tr-pre">{step.writeContent}</pre>
      </div>
    {:else if step.detailKind === 'kv'}
      <div class="eliv-tr-kv-card">
        <div class="eliv-tr-detail-label">Input</div>
        <dl class="eliv-tr-kv">
          {#each step.inputFields as field (field.label)}
            <dt class="eliv-tr-kv-k">{field.label}</dt>
            <dd class="eliv-tr-kv-v">
              {#if step.filePath !== null && field.value === step.filePath}
                <button class="eliv-tr-file-inline" type="button" onclick={() => openFile(field.value)}>
                  {field.value}
                </button>
              {:else}
                {field.value}
              {/if}
            </dd>
          {/each}
        </dl>
      </div>
    {:else if step.args !== null}
      <div class="eliv-tr-detail-block">
        <div class="eliv-tr-detail-label">Input</div>
        <pre class="eliv-tr-pre">{formatArgs(step.args)}</pre>
      </div>
    {/if}

    {#if step.output !== null && step.output !== '' && !(step.category === 'skill' && !step.isError && step.output.startsWith('Launching skill:'))}
      <div class="eliv-tr-detail-block">
        <div class="eliv-tr-detail-label" data-error={step.isError ? '' : undefined}>
          {step.isError ? 'Error' : 'Output'}
        </div>
        <pre class="eliv-tr-pre" data-error={step.isError ? '' : undefined}>{step.output}</pre>
      </div>
    {/if}
  </div>
{/snippet}

<div class="eliv-tr-fold">
  <button
    class="eliv-tr-work-btn"
    type="button"
    aria-expanded={open}
    onclick={() => ctrl.toggleExpanded(seg.key)}
  >
    <span class="eliv-tr-work-head">{seg.headline}</span>
    {#if seg.toolCount > 0 && seg.thoughtCount > 0}
      <span class="eliv-tr-work-sub">
        · {seg.thoughtCount} {seg.thoughtCount === 1 ? 'thought' : 'thoughts'}
      </span>
    {/if}
    {#if seg.addedLines > 0 || seg.removedLines > 0}
      <span class="eliv-tr-delta">
        {#if seg.addedLines > 0}<span class="eliv-tr-ins">+{seg.addedLines}</span>{/if}
        {#if seg.removedLines > 0}<span class="eliv-tr-del">-{seg.removedLines}</span>{/if}
      </span>
    {/if}
    {#if seg.errorCount > 0}
      <span class="eliv-tr-failed-head"><span class="eliv-tr-work-comma">,</span> {seg.errorCount} failed</span>
    {/if}
    <span class="eliv-tr-chev" data-open={open ? '' : undefined}>
      <Icon name="chevron-right" />
    </span>
  </button>

  {#if open}
    {#if single !== undefined && single.kind === 'thought'}
      <pre class="eliv-tr-thinking">{single.text}</pre>
    {:else if single !== undefined && single.kind === 'tool'}
      <div class="eliv-tr-single-detail">
        {@render toolDetail(single)}
      </div>
    {:else}
      <div class="eliv-tr-work-box">
        {#each seg.steps as step (step.key)}
          {#if step.kind === 'note'}
            <div class="eliv-tr-work-row">
              <div class="eliv-prose eliv-tr-work-note">{@html renderMarkdown(step.text)}</div>
            </div>
          {:else}
            {@const stepOpen = ctrl.expandedKeys.has(step.key)}
            <div class="eliv-tr-work-row">
              <button
                class="eliv-tr-work-step"
                type="button"
                aria-expanded={stepOpen}
                onclick={() => ctrl.toggleExpanded(step.key)}
              >
                {#if step.kind === 'thought'}
                  <span class="eliv-tr-step-verb">Thought</span>
                  {#if step.preview !== ''}
                    <span class="eliv-tr-step-summary">{step.preview}</span>
                  {/if}
                {:else}
                  {#if step.verb !== ''}
                    <span class="eliv-tr-step-verb">{step.verb}</span>
                  {/if}
                  {#if step.target !== null}
                    <span
                      class="eliv-tr-step-target"
                      data-code={step.codeTarget ? '' : undefined}
                      title={step.targetTitle ?? step.target}
                    >
                      {step.target}
                    </span>
                  {/if}
                  {#if step.lineRange !== null}
                    <span class="eliv-tr-step-range">{step.lineRange}</span>
                  {/if}
                  {#if step.addedLines > 0 || step.removedLines > 0}
                    <span class="eliv-tr-delta">
                      {#if step.addedLines > 0}<span class="eliv-tr-ins">+{step.addedLines}</span>{/if}
                      {#if step.removedLines > 0}<span class="eliv-tr-del">-{step.removedLines}</span>{/if}
                    </span>
                  {/if}
                  {#if step.isError}
                    <span class="eliv-tr-failed-inline">Failed</span>
                  {/if}
                {/if}
                <span class="eliv-tr-chev eliv-tr-chev-step" data-open={stepOpen ? '' : undefined}>
                  <Icon name="chevron-right" />
                </span>
              </button>
              {#if stepOpen}
                {#if step.kind === 'thought'}
                  <pre class="eliv-tr-thinking eliv-tr-step-body">{step.text}</pre>
                {:else}
                  <div class="eliv-tr-step-body">
                    {@render toolDetail(step)}
                  </div>
                {/if}
              {/if}
            </div>
          {/if}
        {/each}
      </div>
    {/if}
  {/if}
</div>
