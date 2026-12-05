<script lang="ts">
  import { Button, Dialog, Textarea } from 'veil-ui';

  let {
    open,
    title,
    subtitle,
    value,
    variables = [],
    onApply,
    onClose,
  }: {
    open: boolean;
    title: string;
    subtitle: string;
    value: string;
    variables?: readonly string[];
    onApply: (next: string) => void;
    onClose: () => void;
  } = $props();

  let draft = $state('');

  $effect(() => {
    if (open) draft = value;
  });

  const stats = $derived.by(() => {
    const chars = draft.length;
    const lines = draft === '' ? 0 : draft.split('\n').length;
    const estTokens = Math.ceil(chars / 4);
    return `${String(chars)} chars · ${String(lines)} lines · ~${String(estTokens)} tokens`;
  });

  function insertVar(expr: string): void {
    draft = `${draft}{{${expr}}}`;
  }
</script>

<Dialog {open} {title} onclose={onClose}>
  <div class="eliv-wf-big-body">
    {#if subtitle !== ''}
      <p class="eliv-wf-sub">{subtitle}</p>
    {/if}

    {#if variables.length > 0}
      <div class="eliv-wf-big-vars">
        <span class="eliv-wf-sub">Insert variable:</span>
        {#each variables as v (v)}
          <Button variant="secondary" size="sm" onclick={() => insertVar(v)}>
            {`{{${v}}}`}
          </Button>
        {/each}
      </div>
    {/if}

    <Textarea label={title} mono rows={14} bind:value={draft} />
    <span class="eliv-wf-sub">{stats}</span>
  </div>

  {#snippet foot()}
    <Button variant="secondary" onclick={onClose}>Cancel</Button>
    <Button variant="primary" onclick={() => onApply(draft)}>Apply</Button>
  {/snippet}
</Dialog>
