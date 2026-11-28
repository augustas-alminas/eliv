<script lang="ts">
  import { Button, Dialog, useToaster } from 'veil-ui';
  import { useWorkbench } from '$core';

  const store = useWorkbench();
  const toaster = useToaster();

  let busy = $state(false);

  const targetId = $derived(store.cascadeConfirm?.kind === 'settle' ? store.cascadeConfirm.sessionId : null);
  const parent = $derived(targetId === null ? undefined : store.sessionById.get(targetId));
  const children = $derived(targetId === null ? [] : store.unsettledChildrenOf(targetId));
  const runningCount = $derived(
    children.filter((c) => c.delegation?.state === 'running' || c.delegation?.state === 'queued').length,
  );
  const idleCount = $derived(children.length - runningCount);
  const open = $derived(parent !== undefined);

  async function confirm(): Promise<void> {
    if (parent === undefined || busy) return;
    busy = true;
    try {
      await store.settleSession(parent.id, true, true);
      toaster.show(children.length > 0 ? 'Parent and child delegations settled' : 'Session settled');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Settle failed');
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  {open}
  title={parent === undefined ? 'Settle session?' : `Settle "${parent.title}"?`}
  onclose={() => (store.cascadeConfirm = null)}
>
  {#if parent?.compacted_at !== undefined}
    <p>This session was left at a compaction and has not been continued.</p>
  {/if}
  {#if runningCount > 0}
    <p>
      This session has {runningCount} active
      {runningCount === 1 ? 'delegation' : 'delegations'}{idleCount > 0
        ? ` and ${String(idleCount)} idle ${idleCount === 1 ? 'child' : 'children'}`
        : ''}. Settling will cancel active runs and settle all child sessions.
    </p>
  {:else if idleCount > 0}
    <p>
      This session has {idleCount} idle child {idleCount === 1 ? 'delegation' : 'delegations'}. Settling will also
      settle {idleCount === 1 ? 'that child session' : 'those child sessions'}.
    </p>
  {/if}

  {#snippet foot()}
    <Button variant="secondary" onclick={() => (store.cascadeConfirm = null)}>Cancel</Button>
    <Button variant={runningCount > 0 ? 'danger' : 'primary'} {busy} onclick={() => void confirm()}>
      {runningCount > 0 ? 'Cancel active & settle all' : children.length > 0 ? 'Settle all' : 'Settle'}
    </Button>
  {/snippet}
</Dialog>
