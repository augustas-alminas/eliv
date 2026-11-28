<script lang="ts">
  import { splitDisplayPath } from './markdown-helpers';
  import './path-text.css';

  let {
    path,
    title = path,
    class: className = '',
  }: {
    path: string;
    title?: string | undefined;
    class?: string;
  } = $props();

  const parts = $derived(splitDisplayPath(path));
</script>

<span class={`eliv-path ${className}`.trim()} {title}
  >{#if parts.head !== ''}<span class="eliv-path-head">{parts.head}</span>{/if}<span class="eliv-path-tail"
    >{parts.tail}</span
  ></span
>
