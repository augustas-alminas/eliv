<script lang="ts">
  import './switch.css';

  let {
    checked = $bindable(false),
    size = 'md',
    label,
    labelledby,
    disabled = false,
    onchange,
  }: {
    checked?: boolean;
    size?: 'md' | 'sm';
    /** The accessible name, or point at the row's title with `labelledby`. */
    label?: string;
    labelledby?: string;
    disabled?: boolean;
    onchange?: (checked: boolean) => void;
  } = $props();
</script>

<input
  class="vl-switch"
  data-size={size === 'md' ? undefined : size}
  type="checkbox"
  role="switch"
  bind:checked
  aria-label={label}
  aria-labelledby={labelledby}
  {disabled}
  onchange={() => onchange?.(checked)}
/>
