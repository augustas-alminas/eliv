<script lang="ts">
  import { CopyButton } from '../copy-button';
  import './hash.css';

  let {
    value,
    label,
    grouped = true,
  }: {
    /** The full commit hash or digest: copied verbatim, and shown in the tooltip when shortened. */
    value: string;
    /** What it is, for the copy button: "the commit hash". */
    label: string;
    /** Show the first and last two groups of four for quick visual comparison. */
    grouped?: boolean;
  } = $props();

  const groups = $derived(value.replaceAll(/\s+/gu, '').match(/.{1,4}/gu) ?? []);
  const shown = $derived(
    grouped && groups.length > 4 ? `${groups.slice(0, 2).join(' ')} … ${groups.slice(-2).join(' ')}` : groups.join(' '),
  );
</script>

<span class="vl-hash">
  <span class="vl-hash-text" title={value}>{shown}</span>
  <CopyButton text={value} label={`Copy ${label}`} />
</span>
