<script lang="ts">
  import { Icon, type IconName } from '../icon';
  import './cell.css';

  let {
    title,
    sub,
    href,
    icon,
    mono = false,
    strong = true,
  }: {
    title: string;
    /** A second line: what the row is, or where it came from. */
    sub?: string | undefined;
    /** The row's own record: the name opens it, without reading as a link. */
    href?: string | undefined;
    /** An icon before the word: a status, a branch. */
    icon?: IconName;
    mono?: boolean;
    strong?: boolean;
  } = $props();
</script>

<span class="vl-cell" data-mono={mono ? '' : undefined} data-strong={strong ? '' : undefined}>
  <span class="vl-cell-line">
    {#if icon !== undefined}<Icon name={icon} />{/if}
    {#if href !== undefined}<a class="vl-cell-title" {href}>{title}</a>{:else}<span class="vl-cell-title">{title}</span>{/if}
  </span>
  {#if sub !== undefined}<span class="vl-cell-sub">{sub}</span>{/if}
</span>
