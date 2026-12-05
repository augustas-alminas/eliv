<script lang="ts">
  import { Icon } from '../icon';
  import type { FieldWiring } from '../field';
  import { stepped } from './number-input';
  import './number-input.css';

  let {
    value = $bindable(0),
    min = Number.NEGATIVE_INFINITY,
    max = Number.POSITIVE_INFINITY,
    step = 1,
    size = 'md',
    full = false,
    unit,
    wiring,
    label,
    disabled = false,
    onchange,
  }: {
    value?: number;
    min?: number;
    max?: number;
    step?: number;
    size?: 'md' | 'sm' | 'xs';
    /** Stretch across its column instead of hugging its content width. */
    full?: boolean;
    /** What the figure counts, after it: "min", "ms". */
    unit?: string;
    wiring?: FieldWiring;
    /** The accessible name when no Field labels it. */
    label?: string;
    disabled?: boolean;
    onchange?: (value: number) => void;
  } = $props();

  function applyStep(delta: number): void {
    const next = stepped(value, delta, min, max);
    if (next === value) return;
    value = next;
    onchange?.(next);
  }
</script>

<!-- A number: its figure in tabular sans with its unit, and square steps either side that keep it in bounds. -->
<span
  class="vl-number"
  data-size={size === 'md' ? undefined : size}
  data-full={full ? '' : undefined}
  data-disabled={disabled ? '' : undefined}
  data-invalid={wiring?.invalid === true ? '' : undefined}
>
  <button
    class="vl-number-step"
    type="button"
    aria-label={`Decrease by ${String(step)}`}
    disabled={disabled || value <= min}
    onclick={() => applyStep(-step)}><Icon name="minus" /></button
  >
  <input
    class="vl-number-input"
    type="number"
    bind:value
    {min}
    {max}
    {step}
    id={wiring?.id}
    aria-describedby={wiring?.describedBy}
    aria-invalid={wiring?.invalid === true ? 'true' : undefined}
    aria-label={label}
    {disabled}
    onchange={() => {
      if (Number.isFinite(value)) onchange?.(value);
    }}
  />
  {#if unit !== undefined}<span class="vl-number-unit">{unit}</span>{/if}
  <button
    class="vl-number-step"
    type="button"
    aria-label={`Increase by ${String(step)}`}
    disabled={disabled || value >= max}
    onclick={() => applyStep(step)}><Icon name="plus" /></button
  >
</span>
