<script lang="ts">
  import type { FieldWiring } from '../field';
  import './textarea.css';

  let {
    value = $bindable(''),
    size = 'md',
    wiring,
    label,
    placeholder,
    rows = 4,
    mono = false,
    disabled = false,
    readonly = false,
    oninput,
    onchange,
  }: {
    value?: string;
    size?: 'md' | 'sm' | 'xs';
    wiring?: FieldWiring;
    label?: string;
    placeholder?: string;
    rows?: number;
    mono?: boolean;
    disabled?: boolean;
    readonly?: boolean;
    oninput?: (value: string) => void;
    onchange?: (value: string) => void;
  } = $props();
</script>

<textarea
  class="vl-textarea"
  data-size={size === 'md' ? undefined : size}
  data-mono={mono ? '' : undefined}
  bind:value
  id={wiring?.id}
  aria-describedby={wiring?.describedBy}
  aria-invalid={wiring?.invalid === true ? 'true' : undefined}
  aria-label={label}
  {placeholder}
  {rows}
  {disabled}
  {readonly}
  oninput={() => oninput?.(value)}
  onchange={() => onchange?.(value)}
></textarea>
