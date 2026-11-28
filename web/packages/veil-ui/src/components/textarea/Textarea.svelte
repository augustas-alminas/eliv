<script lang="ts">
  import type { FieldWiring } from '../field';
  import './textarea.css';

  let {
    value = $bindable(''),
    wiring,
    label,
    placeholder,
    rows = 4,
    mono = false,
    disabled = false,
  }: {
    value?: string;
    wiring?: FieldWiring;
    label?: string;
    placeholder?: string;
    rows?: number;
    mono?: boolean;
    disabled?: boolean;
  } = $props();
</script>

<textarea
  class="vl-textarea"
  data-mono={mono ? '' : undefined}
  bind:value
  id={wiring?.id}
  aria-describedby={wiring?.describedBy}
  aria-invalid={wiring?.invalid === true ? 'true' : undefined}
  aria-label={label}
  {placeholder}
  {rows}
  {disabled}
></textarea>
