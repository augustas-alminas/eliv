<script lang="ts">
  import { Icon } from 'veil-ui';
  import type { ContextMenuItem } from './canvas-context-menu';

  const MENU_W = 224;

  let {
    x,
    y,
    items,
    onClose,
  }: {
    x: number;
    y: number;
    items: readonly ContextMenuItem[];
    onClose: () => void;
  } = $props();

  let menuEl = $state<HTMLDivElement | null>(null);
  let measuredH = $state(0);

  $effect(() => {
    void items;
    if (menuEl !== null) {
      measuredH = menuEl.offsetHeight;
      menuEl.focus();
    }
  });

  const pos = $derived.by(() => {
    const estH = measuredH > 0 ? measuredH : items.length * 30 + 12;
    return {
      left: Math.max(8, Math.min(globalThis.innerWidth - MENU_W - 8, Math.round(x))),
      top: Math.max(8, Math.min(globalThis.innerHeight - estH - 8, Math.round(y))),
    };
  });

  function onKeyDown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="eliv-wf-ctx-backdrop"
  onpointerdown={(e) => {
    if (e.target === e.currentTarget) {
      e.preventDefault();
      onClose();
    }
  }}
  oncontextmenu={(e) => {
    e.preventDefault();
    onClose();
  }}
>
  <div
    bind:this={menuEl}
    class="eliv-wf-ctx-menu"
    role="menu"
    tabindex="-1"
    style:left={`${String(pos.left)}px`}
    style:top={`${String(pos.top)}px`}
    onkeydown={onKeyDown}
    onpointerdown={(e) => e.stopPropagation()}
  >
    {#each items as item (item.id)}
      {#if item.kind === 'sep'}
        <div class="eliv-wf-ctx-sep" role="separator"></div>
      {:else}
        <button
          type="button"
          role="menuitem"
          class="eliv-wf-ctx-item"
          data-danger={item.danger ? '' : undefined}
          disabled={item.disabled}
          onclick={() => {
            onClose();
            item.run();
          }}
        >
          <span class="eliv-wf-ctx-lead">
            <span class="eliv-wf-ctx-icon" aria-hidden="true">
              {#if item.checked === true}
                <Icon name="check" />
              {:else if item.icon !== undefined}
                <Icon name={item.icon} />
              {/if}
            </span>
            <span>{item.label}</span>
          </span>
          {#if item.shortcut !== undefined}
            <span class="eliv-wf-ctx-kbd">{item.shortcut}</span>
          {/if}
        </button>
      {/if}
    {/each}
  </div>
</div>
