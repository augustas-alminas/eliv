<script lang="ts">
  import type { Snippet } from 'svelte';
  import './dialog.css';

  let {
    open = $bindable(false),
    title,
    children,
    foot,
    onclose,
  }: {
    open?: boolean;
    /** A question the foot's buttons answer: "Delete this profile?" */
    title: string;
    /** What happens, plainly, including what cannot be undone. */
    children: Snippet;
    /** The answers, the safe one first and the act last. */
    foot: Snippet;
    onclose?: () => void;
  } = $props();

  const titleId = $props.id();
  let element = $state<HTMLDialogElement>();

  $effect(() => {
    if (element === undefined) return;
    if (open && !element.open) element.showModal();
    else if (!open && element.open) element.close();
  });
</script>

<dialog
  class="vl-dialog"
  aria-labelledby={titleId}
  bind:this={element}
  onclose={() => {
    open = false;
    onclose?.();
  }}
>
  <h2 class="vl-dialog-title" id={titleId}>{title}</h2>
  <div class="vl-dialog-body">{@render children()}</div>
  <div class="vl-dialog-foot">{@render foot()}</div>
</dialog>
