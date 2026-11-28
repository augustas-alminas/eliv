<script lang="ts">
  import './progress.css';

  let {
    value,
    label,
    tone = 'accent',
  }: {
    /** 0 to 1; absent for work whose end is unknown. */
    value?: number | undefined;
    /** What is progressing: "Indexing transcripts", "Installing update". */
    label: string;
    tone?: 'accent' | 'ok' | 'warn' | 'fail';
  } = $props();

  const percent = $derived(value === undefined ? undefined : Math.round(Math.min(1, Math.max(0, value)) * 100));
</script>

<div
  class="vl-progress"
  data-tone={tone}
  data-indeterminate={percent === undefined ? '' : undefined}
  role="progressbar"
  aria-label={label}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={percent}
  style:--vl-progress-value={percent === undefined ? undefined : `${percent}%`}
>
  <span class="vl-progress-bar"></span>
</div>
