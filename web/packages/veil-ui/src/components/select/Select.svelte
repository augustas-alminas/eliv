<script module lang="ts">
  export interface SelectOption {
    readonly value: string;
    readonly label: string;
    readonly disabled?: boolean;
  }
</script>

<script lang="ts">
  import type { FieldWiring } from '../field';
  import { Icon } from '../icon';
  import { SelectControl } from './select-control.svelte';
  import './select.css';

  let {
    value = $bindable(''),
    options,
    size = 'md',
    wiring,
    label,
    fit = false,
    quiet = false,
    disabled = false,
    onchange,
  }: {
    value?: string;
    options: readonly SelectOption[];
    size?: 'md' | 'sm' | 'xs';
    wiring?: FieldWiring;
    /** The accessible name when no Field labels this select. */
    label?: string;
    /** As wide as its longest option rather than its column. */
    fit?: boolean;
    /** Borderless inline trigger for dense toolbars. */
    quiet?: boolean;
    disabled?: boolean;
    onchange?: (value: string) => void;
  } = $props();

  const listId = $props.id();
  const ctrl = new SelectControl();

  const currentLabel = $derived(
    options.find((opt) => opt.value === value)?.label ?? options[0]?.label ?? '',
  );

  function pick(next: string): void {
    ctrl.close();
    if (next === value) return;
    value = next;
    onchange?.(next);
  }
</script>

<span
  class="vl-select"
  data-size={size === 'md' ? undefined : size}
  data-fit={fit ? '' : undefined}
  data-quiet={quiet ? '' : undefined}
>
  <button
    class="vl-select-control"
    type="button"
    role="combobox"
    id={wiring?.id}
    popovertarget={listId}
    aria-haspopup="listbox"
    aria-expanded={ctrl.open}
    aria-controls={listId}
    aria-describedby={wiring?.describedBy}
    aria-invalid={wiring?.invalid === true ? 'true' : undefined}
    aria-label={label}
    {disabled}
    bind:this={ctrl.trigger}
  >
    <span class="vl-select-value">{currentLabel}</span>
    <span class="vl-select-glyph"><Icon name="chevron-down" /></span>
  </button>

  <div
    class="vl-select-list"
    id={listId}
    popover="auto"
    role="listbox"
    tabindex="-1"
    aria-label={label ?? 'Options'}
    bind:this={ctrl.surface}
    ontoggle={ctrl.ontoggle}
    onkeydown={ctrl.onkeydown}
  >
    {#each options as option (option.value)}
      {@const selected = option.value === value}
      <button
        class="vl-select-option"
        type="button"
        role="option"
        aria-selected={selected}
        data-selected={selected ? '' : undefined}
        disabled={option.disabled === true}
        onclick={() => pick(option.value)}
      >
        <span class="vl-select-option-label">{option.label}</span>
        {#if selected}
          <span class="vl-select-check"><Icon name="check" /></span>
        {/if}
      </button>
    {/each}
  </div>
</span>
