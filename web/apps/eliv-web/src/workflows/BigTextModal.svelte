<script lang="ts">
  import { Button } from 'veil-ui';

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
  let textareaEl = $state<HTMLTextAreaElement | null>(null);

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
    const token = `{{${expr}}}`;
    const el = textareaEl;
    if (el === null) {
      draft += token;
      return;
    }
    const start = el.selectionStart ?? draft.length;
    const end = el.selectionEnd ?? start;
    draft = `${draft.slice(0, start)}${token}${draft.slice(end)}`;
    requestAnimationFrame(() => {
      el.focus();
      const pos = start + token.length;
      el.setSelectionRange(pos, pos);
    });
  }
</script>

{#if open}
  <div
    class="eliv-wf-browser-scrim"
    data-dim=""
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) onClose();
    }}
  >
    <div
      class="eliv-wf-big-modal"
      role="dialog"
      aria-modal="true"
      aria-label={title}
      tabindex="-1"
      onkeydown={(e) => {
        if (e.key === 'Escape') onClose();
        if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
          e.preventDefault();
          onApply(draft);
        }
      }}
    >
      <header class="eliv-wf-card-head">
        <div>
          <h2 class="eliv-wf-card-title">{title}</h2>
          <p class="eliv-wf-sub" style:margin-top="2px">{subtitle}</p>
        </div>
        <Button variant="ghost" size="sm" icon="x" label="Close editor" onclick={onClose} />
      </header>

      {#if variables.length > 0}
        <div class="eliv-wf-big-vars">
          <span class="eliv-wf-w-area-name">Insert variable:</span>
          {#each variables as v (v)}
            <button type="button" class="eliv-wf-var-chip" onclick={() => insertVar(v)}>
              {`{{${v}}}`}
            </button>
          {/each}
        </div>
      {/if}

      <textarea
        bind:this={textareaEl}
        class="eliv-wf-big-editor"
        aria-label={title}
        spellcheck="false"
        bind:value={draft}
      ></textarea>

      <footer class="eliv-wf-browser-foot">
        <span>{stats}</span>
        <div class="eliv-wf-row">
          <Button variant="ghost" size="sm" onclick={onClose}>Cancel</Button>
          <Button variant="primary" size="sm" onclick={() => onApply(draft)}>Apply (Ctrl+Enter)</Button>
        </div>
      </footer>
    </div>
  </div>
{/if}
