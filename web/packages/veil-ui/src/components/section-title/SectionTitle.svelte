<script lang="ts">
  import './section-title.css';

  let {
    title,
    desc,
    id,
  }: {
    title: string;
    desc?: string;
    /** For a group to name itself by. */
    id?: string;
  } = $props();
</script>

<h2 class="vl-section-title" {id}>{title}</h2>
{#if desc !== undefined}<p class="vl-section-desc">{desc}</p>{/if}
