<script lang="ts">
  import { Checkbox } from '../checkbox';
  import { Log, type LogLine } from '../log';
  import { Search } from '../search';
  import { Segmented } from '../segmented';
  import { Toolbar } from '../toolbar';
  import { LogViewerControl } from './log-viewer.svelte';
  import './log-viewer.css';

  let {
    lines,
    label,
    height = '24rem',
    live = true,
  }: {
    lines: readonly LogLine[];
    /** Whose log it is: "Daemon log". */
    label: string;
    /** The viewer's height; it scrolls inside itself. */
    height?: string;
    /** A log still being written, whose tail the viewer can follow. A log that arrived whole (one attached to a
     * report) has no Follow and opens at its first line. */
    live?: boolean;
  } = $props();

  const view = new LogViewerControl();
  $effect.pre(() => {
    if (!live) view.follow = false;
  });
  const shown = $derived(view.shown(lines));
  $effect(() => {
    void shown.length;
    view.keepUp();
  });
  $effect(() => {
    const element = view.element;
    element?.addEventListener('scroll', view.onscroll, { passive: true });
    return () => element?.removeEventListener('scroll', view.onscroll);
  });
</script>

<!-- A log viewer: the log under a toolbar that searches it, filters it by level, wraps it and, live, follows its tail. -->
<div class="vl-log-viewer">
  <Toolbar label={`Filter ${label}`}>
    <Search bind:value={view.query} label={`Search ${label}`} placeholder="Search the log" />
    <Segmented
      label="Levels shown"
      value={view.level}
      segments={[
        { value: 'all', label: 'All' },
        { value: 'warn', label: 'Warnings and errors' },
        { value: 'error', label: 'Errors' },
      ]}
      onchange={(value) => view.setLevel(value)}
    />
    {#snippet end()}
      <span class="vl-log-viewer-count">{shown.length} of {lines.length} lines</span>
      <Checkbox bind:checked={view.wrap}>Wrap</Checkbox>
      {#if live}<Checkbox bind:checked={view.follow} onchange={() => view.keepUp()}>Follow</Checkbox>{/if}
    {/snippet}
  </Toolbar>
  <Log lines={shown} {label} highlight={view.query} wrap={view.wrap} {height} bind:element={view.element} />
</div>
