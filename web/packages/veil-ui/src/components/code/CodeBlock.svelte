<script lang="ts">
  import './code-block.css';

  let {
    text,
    label,
  }: {
    /** Shown exactly: whitespace is kept and the block scrolls rather than wraps. */
    text: string;
    label?: string;
  } = $props();
</script>

<pre class="vl-code-block" aria-label={label}>{text}</pre>
