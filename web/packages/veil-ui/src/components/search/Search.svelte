<script lang="ts">
  import { Icon } from '../icon';
  import { Kbd } from '../kbd';
  import type { ControlKey } from '../../core/key/key';
  import './search.css';

  let {
    value = $bindable(''),
    size = 'md',
    quiet = false,
    label,
    placeholder,
    shortcut,
    keys,
    element = $bindable(),
    onkeydown,
  }: ControlKey & {
    value?: string;
    size?: 'md' | 'sm';
    /** Borderless inline search for rails and sidebars. */
    quiet?: boolean;
    /** The accessible name: what is searched ("Filter runs"). */
    label: string;
    placeholder?: string;
    /** The field itself, which the view focuses when its key is pressed; a shown `shortcut` sits at the field's end. */
    element?: HTMLInputElement | undefined;
    onkeydown?: (event: KeyboardEvent) => void;
  } = $props();
</script>

<span
  class="vl-search"
  data-size={size === 'sm' ? 'sm' : undefined}
  data-quiet={quiet ? '' : undefined}
  data-keyed={shortcut === undefined ? undefined : ''}
>
  <span class="vl-search-glyph"><Icon name="search" /></span>
  <input
    class="vl-search-input"
    type="search"
    bind:value
    bind:this={element}
    aria-label={label}
    aria-keyshortcuts={keys}
    {placeholder}
    {onkeydown}
  />
  {#if shortcut !== undefined}<span class="vl-search-key" aria-hidden="true"><Kbd keys={[shortcut]} /></span>{/if}
</span>
