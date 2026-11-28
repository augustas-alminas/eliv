<script lang="ts">
  import './row-time.css';

  let {
    value,
    datetime,
  }: {
    /** As read: "2 h ago", "Oct 16". */
    value: string;
    /** Machine-readable. */
    datetime?: string;
  } = $props();
</script>

<time class="vl-row-time" {datetime}>{value}</time>
