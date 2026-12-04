<script lang="ts">
  import { Button, Icon, useToaster } from 'veil-ui';
  import { useWorkbench, type ProjectAction, type ProjectRecord } from '$core';

  let {
    project,
    open = true,
    onToggle,
  }: {
    project: ProjectRecord;
    open?: boolean;
    onToggle?: () => void;
  } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const pinnedWorkflows = $derived(
    store.workflows.pinnedActionBindings.filter((b) => b.project_id === null || b.project_id === project.id),
  );
  const totalCount = $derived(project.actions.length + pinnedWorkflows.length);

  function actionTitle(action: ProjectAction): string {
    const where = action.cwd === null ? '' : ` (in ${action.cwd})`;
    return `${action.command}${where}`;
  }
</script>

{#if totalCount > 0}
  <section class="eliv-ss-section">
    <div class="eliv-ss-sec-head">
      <button type="button" class="eliv-ss-collapse-head" aria-expanded={open} onclick={() => onToggle?.()}>
        <span class="eliv-ss-chev" data-open={open ? '' : undefined}>
          <Icon name="chevron-right" />
        </span>
        <span class="eliv-ss-heading">
          Actions
          <span class="eliv-ss-count">{totalCount}</span>
        </span>
      </button>
      <Button
        variant="ghost"
        size="sm"
        icon="sliders"
        label="Configure project actions"
        onclick={() => store.openSettings('projects', project.id)}
      />
    </div>

    {#if open}
      <div class="eliv-ss-actions">
      {#each project.actions as action (action.id)}
        {@const busy = store.companions.isRunning(project.id, action.id)}
        {@const result = store.companions.resultFor(project.id, action.id)}
        <div class="eliv-ss-act-item">
          <button
            type="button"
            class="eliv-ss-act-btn"
            disabled={busy}
            title={actionTitle(action)}
            onclick={() => void store.runProjectAction(project, action, toaster)}
          >
            <span class="eliv-ss-act-ico" data-mode={action.mode} aria-hidden="true">
              <Icon name={action.mode === 'terminal' ? 'terminal' : 'play'} />
            </span>
            <span class="eliv-ss-act-label">{action.label}</span>
            {#if busy}
              <span class="eliv-ss-act-meta">Running…</span>
            {:else if action.mode === 'background'}
              <span class="eliv-ss-act-meta">bg</span>
            {/if}
          </button>

          {#if result !== undefined && !result.ok}
            <div class="eliv-ss-act-err">
              <div class="eliv-ss-act-err-head">
                <span class="eliv-ss-act-err-code">Exit {result.exit_code}</span>
                <div class="eliv-ss-act-err-acts">
                  <button
                    type="button"
                    class="eliv-ss-act-err-btn"
                    onclick={() => {
                      store.companions.clearResult(project.id, action.id);
                      void store.runProjectAction(project, action, toaster, true);
                    }}
                  >
                    Run in terminal
                  </button>
                  <button
                    type="button"
                    class="eliv-ss-act-err-btn"
                    onclick={() => store.companions.clearResult(project.id, action.id)}
                  >
                    Dismiss
                  </button>
                </div>
              </div>
              {#if result.output !== ''}
                <pre class="eliv-ss-act-pre">{result.output}</pre>
              {/if}
            </div>
          {/if}
        </div>
      {/each}
      {#each pinnedWorkflows as wf (wf.id)}
        <div class="eliv-ss-act-item">
          <button
            type="button"
            class="eliv-ss-act-btn"
            onclick={() => store.openWorkflows('actions', wf.id)}
          >
            <span class="eliv-ss-act-ico" aria-hidden="true">
              <Icon name="layers" />
            </span>
            <span class="eliv-ss-act-label">{wf.name}</span>
            <span class="eliv-ss-act-meta">workflow</span>
          </button>
        </div>
      {/each}
    </div>
    {/if}
  </section>
{/if}
