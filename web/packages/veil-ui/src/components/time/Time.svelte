<script lang="ts">
  import { day, exact, machine, refreshIn, relative, toDate, type Moment } from '../../core/time/time';
  import { Tooltip } from '../tooltip';
  import './time.css';

  let {
    value,
    mode = 'exact',
    now,
    tip = true,
  }: {
    value: Moment;
    /** exact: "2026-10-19 14:02", in a table · date: "19 Oct 2026" · relative: "2 min ago", where recency is the point. */
    mode?: 'exact' | 'date' | 'relative';
    /** The moment a relative time is read against. Absent, it is the clock, and the words follow it as it moves. */
    now?: Moment;
    /** A relative time shows its exact value on hover and on focus. Off inside a control, which cannot hold
     * a focusable time of its own. */
    tip?: boolean;
  } = $props();

  const date = $derived(toDate(value));
  let tick = $state(Date.now());
  const reference = $derived(now === undefined ? new Date(tick) : toDate(now));
  const label = $derived(mode === 'exact' ? exact(date) : mode === 'date' ? day(date) : relative(date, reference));
  const datetime = $derived(machine(date, mode === 'date' ? 'day' : 'instant'));

  // Against the clock, the label is read again exactly when its words could next change, and not before.
  $effect(() => {
    if (mode !== 'relative' || now !== undefined) return;
    const wait = refreshIn(date, new Date(tick));
    if (wait === null) return;
    const timer = setTimeout(() => (tick = Date.now()), wait);
    return () => clearTimeout(timer);
  });
</script>

{#if mode === 'relative' && tip}
  <Tooltip text={exact(date)}>
    {#snippet children(id)}
      <!-- Focusable so a keyboard reaches the exact value hover shows; it does nothing when pressed. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <time class="vl-time" data-tip="" {datetime} tabindex="0" aria-describedby={id}>{label}</time>
    {/snippet}
  </Tooltip>
{:else}
  <time class="vl-time" {datetime}>{label}</time>
{/if}
