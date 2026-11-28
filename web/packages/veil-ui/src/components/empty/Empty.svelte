<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon, type IconName } from '../icon';
  import './empty.css';

  let {
    icon = 'inbox',
    title,
    compact = false,
    children,
    actions,
  }: {
    icon?: IconName;
    /** What is empty, as a fact: "No sessions yet". */
    title: string;
    /** One quiet line inside a group, rather than a page's empty state. */
    compact?: boolean;
    /** Why it is empty, and how it fills. */
    children?: Snippet;
    actions?: Snippet;
  } = $props();
</script>

<div class="vl-empty" data-compact={compact ? '' : undefined}>
  <Icon name={icon} size={compact ? 'lg' : 'xl'} />
  <div class="vl-empty-content">
    <div class="vl-empty-title">{title}</div>
    {#if children !== undefined}<div class="vl-empty-body">{@render children()}</div>{/if}
    {#if actions !== undefined}<div class="vl-empty-actions">{@render actions()}</div>{/if}
  </div>
</div>
