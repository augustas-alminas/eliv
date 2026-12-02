<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon, type IconName } from '../icon';
  import { Spinner } from '../spinner';
  import type { ControlKey } from '../../core/key/key';
  import './button.css';

  let {
    variant = 'secondary',
    size = 'md',
    type = 'button',
    href,
    icon,
    label,
    shortcut,
    keys,
    busy = false,
    disabled = false,
    describedby,
    popovertarget,
    haspopup,
    expanded,
    element = $bindable(),
    onclick,
    children,
  }: ControlKey & {
    /** primary: the one act a view is for · secondary: an ordinary act · ghost: a lesser act beside others · danger: a
     * destructive verb, inside its confirmation or its danger zone. */
    variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
    size?: 'md' | 'sm';
    type?: 'button' | 'submit';
    /** A button that goes somewhere is a link that looks like a button. */
    href?: string;
    icon?: IconName | undefined;
    /** The accessible name. Required when the button shows only its icon; otherwise the visible words name it. */
    label?: string | undefined;
    busy?: boolean;
    disabled?: boolean;
    /** A tooltip's id, or any words that describe the act beyond its name. */
    describedby?: string | undefined;
    /** The popover this button opens and closes, by id. */
    popovertarget?: string | undefined;
    /** What the button opens, for a screen reader: a menu, a dialog. */
    haspopup?: 'menu' | 'dialog' | undefined;
    /** Whether what it opens is open now. */
    expanded?: boolean | undefined;
    /** The element itself, for a surface placed against it. */
    element?: HTMLElement | undefined;
    onclick?: (event: MouseEvent) => void;
    children?: Snippet;
  } = $props();

  const iconOnly = $derived(children === undefined);
  // Busy stays focusable, so a keyboard press does not drop focus to the page; it only refuses the press.
  const press = (event: MouseEvent): void => {
    if (busy) {
      event.preventDefault();
      return;
    }
    onclick?.(event);
  };
</script>

{#snippet content()}
  {#if busy}<Spinner size={size === 'sm' ? 'sm' : 'md'} />{:else if icon !== undefined}<Icon name={icon} />{/if}
  {#if children !== undefined}{@render children()}{/if}
  {#if shortcut !== undefined && !iconOnly}<span class="vl-button-key" aria-hidden="true">{shortcut}</span>{/if}
{/snippet}

{#if href !== undefined && !disabled}
  <a
    class="vl-button"
    data-variant={variant}
    data-size={size}
    data-shape={iconOnly ? 'icon' : undefined}
    {href}
    aria-label={label}
    aria-describedby={describedby}
    aria-keyshortcuts={keys}
    bind:this={element}
    {onclick}>{@render content()}</a
  >
{:else}
  <button
    class="vl-button"
    data-variant={variant}
    data-size={size}
    data-shape={iconOnly ? 'icon' : undefined}
    {type}
    {disabled}
    aria-disabled={busy && !disabled ? 'true' : undefined}
    aria-busy={busy ? 'true' : undefined}
    aria-label={label}
    aria-describedby={describedby}
    aria-keyshortcuts={keys}
    aria-haspopup={haspopup}
    aria-expanded={expanded}
    {popovertarget}
    bind:this={element}
    onclick={press}>{@render content()}</button
  >
{/if}
