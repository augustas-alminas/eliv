<script lang="ts">
  import { Button, Status, Tag, Time, useToaster } from 'veil-ui';
  import { delegationStatePresentation, useWorkbench } from '$core';

  const store = useWorkbench();
  const toaster = useToaster();

  let cancellingId = $state<string | null>(null);

  async function cancelRun(id: string): Promise<void> {
    if (cancellingId !== null) return;
    cancellingId = id;
    try {
      await store.cancelDelegation(id);
      toaster.show('Delegation cancelled');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Cancel failed');
    } finally {
      cancellingId = null;
    }
  }
</script>

{#if store.delegatedSessions.length > 0}
  <section class="eliv-ov-panel" aria-label="Delegations">
    <header class="eliv-ov-panel-head">
      <div class="eliv-ov-panel-title-wrap">
        <h2 class="eliv-ov-panel-title">Delegations</h2>
        <span class="eliv-ov-count">{store.delegatedSessions.length}</span>
      </div>
    </header>
    <div class="eliv-ov-del-list">
      {#each store.delegatedSessions as run (run.id)}
        {@const info = delegationStatePresentation(run)}
        {@const parent = run.parent_session_id === null ? undefined : store.sessionById.get(run.parent_session_id)}
        {@const queued = run.delegation?.queued_messages ?? 0}
        {@const active = run.delegation?.state === 'running' || run.delegation?.state === 'queued'}
        <div class="eliv-ov-del-row">
          <div class="eliv-ov-del-copy">
            <button class="eliv-ov-sess-btn" type="button" title={run.title} onclick={() => store.selectSession(run.id)}>
              <span class="eliv-ov-ellipsis">{run.title}</span>
            </button>
            <span class="eliv-ov-del-meta">
              {#if parent !== undefined}
                <span>from</span>
                <button class="eliv-ov-del-parent" type="button" onclick={() => store.selectSession(parent.id)}>
                  {parent.title}
                </button>
                <span aria-hidden="true">·</span>
              {/if}
              <Time value={run.delegation?.started_at ?? run.created_at} mode="relative" tip={false} />
            </span>
          </div>

          <div class="eliv-ov-acts">
            <Tag face="mono">{run.profile_name}</Tag>
            <Status tone={info.tone} live={info.live}>{info.label}</Status>
            {#if queued > 0}
              <span class="eliv-ov-del-queued">{queued} queued</span>
            {/if}
            <Button variant="secondary" size="sm" onclick={() => store.selectSession(run.id)}>Open</Button>
            {#if active}
              <Button
                variant="ghost"
                size="sm"
                icon="stop"
                label="Cancel delegation"
                busy={cancellingId === run.id}
                onclick={() => void cancelRun(run.id)}
              />
            {/if}
          </div>
        </div>
      {/each}
    </div>
  </section>
{/if}
