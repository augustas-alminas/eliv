<script lang="ts">
  import type { Snippet } from 'svelte';
  import './checkbox.css';

  let {
    checked = $bindable(false),
    indeterminate = $bindable(false),
    type = 'checkbox',
    size = 'md',
    name,
    value,
    group = $bindable(),
    disabled = false,
    label,
    onchange,
    children,
  }: {
    checked?: boolean;
    /** Some of a set chosen: a checkbox over a group of them. */
    indeterminate?: boolean;
    /** radio: one of a set sharing `name`, bound through `group`. */
    type?: 'checkbox' | 'radio';
    size?: 'md' | 'sm' | 'xs';
    name?: string;
    value?: string;
    group?: string;
    disabled?: boolean;
    /** The accessible name, when the choice has no words of its own (a table row's checkbox). */
    label?: string;
    onchange?: (event: Event) => void;
    /** The choice's words: the whole line is the target. */
    children?: Snippet;
  } = $props();
</script>

<label class="vl-choice" data-size={size === 'md' ? undefined : size} data-disabled={disabled ? '' : undefined}>
  {#if type === 'radio'}
    <input class="vl-choice-mark" type="radio" {name} {value} bind:group {disabled} aria-label={label} />
  {:else}
    <input
      class="vl-choice-mark"
      type="checkbox"
      {name}
      {value}
      bind:checked
      bind:indeterminate
      {disabled}
      aria-label={label}
      {onchange}
    />
  {/if}
  {#if children !== undefined}<span class="vl-choice-words">{@render children()}</span>{/if}
</label>
