<script lang="ts">
  import { Button } from '../button';
  import type { Snippet } from 'svelte';
  import type { IconName } from '../icon';
  import { PopoverControl } from './popover-control.svelte';
  import './popover.css';

  let {
    label,
    icon,
    leading,
    words = true,
    variant = 'secondary',
    size = 'md',
    title,
    align = 'start',
    onopen,
    children,
    foot,
  }: {
    /** The trigger's words, or its accessible name when it shows only its icon: "Filters". */
    label: string;
    icon?: IconName | undefined;
    /** Custom mark before the trigger's label (e.g. a brand glyph); replaces `icon`. */
    leading?: Snippet;
    /** Show the label on the trigger; without it the trigger is its icon alone. */
    words?: boolean;
    variant?: 'secondary' | 'ghost';
    size?: 'md' | 'sm';
    /** The card's own heading, which also names it. Absent, the trigger's label names it. */
    title?: string;
    /** Which edge of the trigger the card lines up with: the start, or the end for a trigger at a row's end. */
    align?: 'start' | 'end';
    /** Fires when the popover opens. */
    onopen?: () => void;
    /** The card's content; it receives `close` for a control that is done with it. */
    children: Snippet<[() => void]>;
    /** Its acts, the main one last: "Reset", "Apply". */
    foot?: Snippet<[() => void]>;
  } = $props();

  const id = $props.id();
  const titleId = `${id}-title`;
  const popover = new PopoverControl(
    () => align,
    () => onopen,
  );
</script>

{#if words || leading !== undefined}
  <Button
    {variant}
    {size}
    icon={leading === undefined ? icon : undefined}
    label={words ? undefined : label}
    popovertarget={id}
    haspopup="dialog"
    expanded={popover.open}
    bind:element={popover.trigger}
    >{#if leading !== undefined}{@render leading()}{/if}{#if words}<span class="vl-popover-label">{label}</span
      >{/if}</Button
  >
{:else}
  <Button
    {variant}
    {size}
    {icon}
    {label}
    popovertarget={id}
    haspopup="dialog"
    expanded={popover.open}
    bind:element={popover.trigger}
  />
{/if}
<div
  class="vl-popover"
  {id}
  popover="auto"
  role="dialog"
  tabindex="-1"
  aria-label={title === undefined ? label : undefined}
  aria-labelledby={title === undefined ? undefined : titleId}
  bind:this={popover.surface}
  ontoggle={popover.ontoggle}
  onfocusout={popover.onfocusout}
>
  {#if title !== undefined}<h2 class="vl-popover-title" id={titleId}>{title}</h2>{/if}
  <div class="vl-popover-body">{@render children(popover.close)}</div>
  {#if foot !== undefined}<div class="vl-popover-foot">{@render foot(popover.close)}</div>{/if}
</div>
