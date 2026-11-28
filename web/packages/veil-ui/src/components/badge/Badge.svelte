<script lang="ts">
  import './badge.css';

  let {
    value,
    tone = 'neutral',
    label,
  }: {
    value: string | number;
    /** accent: something waits for the user · fail: something broke. */
    tone?: 'neutral' | 'accent' | 'fail';
    /** What the figure counts, for a screen reader: "3 waiting". */
    label?: string;
  } = $props();
</script>

<span class="vl-badge" data-tone={tone} aria-label={label}>{value}</span>
