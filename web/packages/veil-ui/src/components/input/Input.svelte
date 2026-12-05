<script lang="ts">
  import type { FieldWiring } from '../field';
  import './input.css';

  let {
    value = $bindable(''),
    type = 'text',
    size = 'md',
    wiring,
    label,
    placeholder,
    mono = false,
    fit = false,
    disabled = false,
    readonly = false,
    autocomplete,
    spellcheck,
    oninput,
    onchange,
    onkeydown,
  }: {
    value?: string;
    type?: 'text' | 'search' | 'url' | 'email' | 'password' | 'number';
    size?: 'md' | 'sm' | 'xs';
    /** From a Field: the id, the description and the invalid state. */
    wiring?: FieldWiring;
    /** The accessible name when no Field labels this input. */
    label?: string;
    placeholder?: string;
    /** For identifiers, paths and figures. */
    mono?: boolean;
    /** As wide as its content rather than its column. */
    fit?: boolean;
    disabled?: boolean;
    readonly?: boolean;
    autocomplete?: HTMLInputElement['autocomplete'];
    spellcheck?: boolean;
    oninput?: (value: string) => void;
    onchange?: (value: string) => void;
    onkeydown?: (event: KeyboardEvent) => void;
  } = $props();
</script>

<input
  class="vl-input"
  data-size={size === 'md' ? undefined : size}
  data-mono={mono ? '' : undefined}
  data-fit={fit ? '' : undefined}
  {type}
  bind:value
  id={wiring?.id}
  aria-describedby={wiring?.describedBy}
  aria-invalid={wiring?.invalid === true ? 'true' : undefined}
  aria-label={label}
  {placeholder}
  {disabled}
  {readonly}
  {autocomplete}
  {spellcheck}
  oninput={() => oninput?.(value)}
  onchange={() => onchange?.(value)}
  {onkeydown}
/>
