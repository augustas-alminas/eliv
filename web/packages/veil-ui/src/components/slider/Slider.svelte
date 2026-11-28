<script lang="ts">
  import type { FieldWiring } from '../field';
  import './slider.css';

  let {
    value = $bindable(0),
    min = 0,
    max = 1,
    step = 0.01,
    wiring,
    label,
    format = String,
    disabled = false,
  }: {
    value?: number;
    min?: number;
    max?: number;
    step?: number;
    /** From a Field: the id, the description and the invalid state. */
    wiring?: FieldWiring;
    /** The accessible name when no Field labels it. */
    label?: string;
    /** The value as read beside the track: "0.70", "16 px". */
    format?: (value: number) => string;
    disabled?: boolean;
  } = $props();

  const filled = $derived(`${String(((value - min) / (max - min || 1)) * 100)}%`);
</script>

<!-- A slider: a hairline track filling in the accent's mark up to a square thumb, its value read out beside it. -->
<span class="vl-slider" data-disabled={disabled ? '' : undefined}>
  <input
    class="vl-slider-input"
    type="range"
    {min}
    {max}
    {step}
    bind:value
    id={wiring?.id}
    aria-describedby={wiring?.describedBy}
    aria-label={label}
    aria-valuetext={format(value)}
    {disabled}
    style:--vl-slider-filled={filled}
  />
  <output class="vl-slider-value" for={wiring?.id}>{format(value)}</output>
</span>
