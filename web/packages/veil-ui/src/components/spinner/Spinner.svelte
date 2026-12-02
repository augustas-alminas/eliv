<script module lang="ts">
  export type SpinnerTone = 'current' | 'neutral' | 'accent' | 'info' | 'ok' | 'warn' | 'fail';
  export type SpinnerSize = 'xs' | 'sm' | 'md' | 'lg';
</script>

<script lang="ts">
  import './spinner.css';

  let {
    tone = 'current',
    size = 'md',
    label,
  }: {
    /** current inherits the surrounding ink; semantic tones hold 3:1 contrast against every ground. */
    tone?: SpinnerTone;
    size?: SpinnerSize;
    /** Silent beside a word ("Working"); named when standing alone. */
    label?: string | undefined;
  } = $props();
</script>

<span
  class="vl-spinner"
  data-tone={tone}
  data-size={size}
  role={label === undefined ? undefined : 'img'}
  aria-label={label}
  aria-hidden={label === undefined ? 'true' : undefined}
  title={label}
>
  <span class="vl-spinner-cell"></span>
  <span class="vl-spinner-cell"></span>
  <span class="vl-spinner-cell"></span>
  <span class="vl-spinner-cell"></span>
</span>
