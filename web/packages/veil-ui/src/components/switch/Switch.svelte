<script lang="ts">
  import './switch.css';

  let {
    checked = $bindable(false),
    label,
    labelledby,
    disabled = false,
    onchange,
  }: {
    checked?: boolean;
    /** The accessible name, or point at the row's title with `labelledby`. */
    label?: string;
    labelledby?: string;
    disabled?: boolean;
    onchange?: (checked: boolean) => void;
  } = $props();
</script>

<input
  class="vl-switch"
  type="checkbox"
  role="switch"
  bind:checked
  aria-label={label}
  aria-labelledby={labelledby}
  {disabled}
  onchange={() => onchange?.(checked)}
/>
