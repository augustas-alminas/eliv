<script lang="ts">
  import { splitMatches } from '../../core/log/match';
  import type { LogLine } from './line';
  import './log.css';

  let {
    lines,
    label,
    highlight = '',
    wrap = true,
    height,
    element = $bindable(),
  }: {
    lines: readonly LogLine[];
    /** Whose log it is: "Daemon output log". */
    label: string;
    /** Text to mark wherever it occurs in a message. */
    highlight?: string;
    /** Long messages wrap; unwrapped, the log scrolls sideways. */
    wrap?: boolean;
    /** A bounded height ("24rem"): the log scrolls inside itself, as a viewer that follows its tail needs. */
    height?: string | undefined;
    /** The scrolling element, for a viewer that follows the tail. */
    element?: HTMLElement | undefined;
  } = $props();
</script>

<div
  class="vl-log"
  role="log"
  aria-label={label}
  data-nowrap={wrap ? undefined : ''}
  data-bounded={height === undefined ? undefined : ''}
  style:--vl-log-height={height}
  bind:this={element}
>
  {#each lines as line, index (index)}
    <div class="vl-log-line" data-level={line.level}>
      <span class="vl-log-time">{line.time}</span>
      <span class="vl-log-level">{line.level}</span>
      <span class="vl-log-source"
        >{#each splitMatches(line.source, highlight) as run, at (at)}{#if run.match}<mark class="vl-log-match">{run.text}</mark
            >{:else}{run.text}{/if}{/each}</span
      >
      <span class="vl-log-message"
        >{#each splitMatches(line.message, highlight) as run, at (at)}{#if run.match}<mark class="vl-log-match">{run.text}</mark
            >{:else}{run.text}{/if}{/each}</span
      >
    </div>
  {/each}
</div>
