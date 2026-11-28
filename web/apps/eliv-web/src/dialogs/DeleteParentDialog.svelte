<script lang="ts">
  import { Button, Dialog, useToaster } from 'veil-ui';
  import { isActiveChild, useWorkbench } from '$core';

  const store = useWorkbench();
  const toaster = useToaster();

  let busy = $state(false);

  const targetId = $derived(store.cascadeConfirm?.kind === 'delete' ? store.cascadeConfirm.sessionId : null);
  const target = $derived(targetId === null ? undefined : store.sessionById.get(targetId));
  const children = $derived(targetId === null ? [] : (store.childrenByParent.get(targetId) ?? []));
  const activeCount = $derived(children.filter((c) => isActiveChild(c)).length);
  const open = $derived(target !== undefined);
  const runsLabel = $derived(`${String(children.length)} delegated ${children.length === 1 ? 'run' : 'runs'}`);

  async function confirm(): Promise<void> {
    if (target === undefined || busy) return;
    busy = true;
    try {
      await store.deleteSession(target.id);
      toaster.show(children.length > 0 ? `Session and ${runsLabel} deleted` : 'Session deleted');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Delete failed');
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  {open}
  title={target === undefined ? 'Delete session?' : `Delete "${target.title}"?`}
  onclose={() => (store.cascadeConfirm = null)}
>
  {#if children.length > 0}
    <p>
      This also deletes its {runsLabel}{activeCount > 0
        ? `, cancelling ${String(activeCount)} still in progress`
        : ''}. Their ELIV records and message logs are removed; the harnesses' own transcript files stay on disk.
    </p>
  {:else if target?.pty_alive === true}
    <p>
      Stops the running terminal and removes this session from ELIV. The harness's own transcript files stay on disk.
    </p>
  {:else}
    <p>Removes this session from ELIV. The harness's own transcript files stay on disk.</p>
  {/if}

  {#snippet foot()}
    <Button variant="secondary" onclick={() => (store.cascadeConfirm = null)}>Cancel</Button>
    <Button variant="danger" {busy} onclick={() => void confirm()}>
      {children.length > 0 ? 'Delete all' : 'Delete session'}
    </Button>
  {/snippet}
</Dialog>
