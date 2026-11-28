<script lang="ts">
  import { Progress } from '../progress';
  import './meter.css';

  let {
    label,
    figure,
    value,
    tone = 'accent',
  }: {
    label: string;
    /** The figure as read: "240 MB of 1.0 GB", "0:42". */
    figure: string;
    value?: number;
    tone?: 'accent' | 'ok' | 'warn' | 'fail';
  } = $props();
</script>

<div class="vl-meter">
  <div class="vl-meter-head"><span>{label}</span><span class="vl-meter-figure">{figure}</span></div>
  <Progress {value} {label} {tone} />
</div>
