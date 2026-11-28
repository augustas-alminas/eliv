<script lang="ts">
  import { Button, Dialog, Input, useToaster } from 'veil-ui';
  import { useWorkbench } from '$core';

  let {
    sessionId = $bindable(null),
    draft = $bindable(''),
  }: {
    sessionId?: string | null;
    draft?: string;
  } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const session = $derived(sessionId === null ? undefined : store.sessionById.get(sessionId));
  let busy = $state(false);
  let field = $state<HTMLDivElement>();

  $effect(() => {
    if (session === undefined || field === undefined) return;
    const input = field.querySelector('input');
    const raf = requestAnimationFrame(() => {
      input?.focus();
      input?.select();
    });
    return () => cancelAnimationFrame(raf);
  });

  async function save(): Promise<void> {
    const title = draft.trim();
    if (session === undefined || title === '' || busy) return;
    if (title !== session.title) {
      busy = true;
      try {
        await store.renameSession(session.id, title);
      } catch (err) {
        toaster.show(err instanceof Error ? err.message : 'Rename failed');
        return;
      } finally {
        busy = false;
      }
    }
    sessionId = null;
  }
</script>

<Dialog open={session !== undefined} title="Rename session" onclose={() => (sessionId = null)}>
  <div bind:this={field}>
    <Input
      bind:value={draft}
      label="Session name"
      onkeydown={(event: KeyboardEvent) => {
        if (event.key === 'Enter') void save();
      }}
    />
  </div>

  {#snippet foot()}
    <Button variant="secondary" onclick={() => (sessionId = null)}>Cancel</Button>
    <Button variant="primary" {busy} disabled={draft.trim() === ''} onclick={() => void save()}>Rename</Button>
  {/snippet}
</Dialog>
