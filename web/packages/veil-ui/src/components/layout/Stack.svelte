<script lang="ts">
  import type { Snippet } from 'svelte';
  import { SPACE, type SpaceStep } from './space';
  import './stack.css';

  let { gap = 3, children }: { gap?: SpaceStep; children: Snippet } = $props();
</script>

<div class="vl-stack" style:--vl-stack-gap={SPACE[gap]}>{@render children()}</div>
