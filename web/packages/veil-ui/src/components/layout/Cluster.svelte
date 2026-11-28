<script lang="ts">
  import type { Snippet } from 'svelte';
  import { SPACE, type SpaceStep } from './space';
  import './cluster.css';

  let { gap = 2, children }: { gap?: SpaceStep; children: Snippet } = $props();
</script>

<div class="vl-cluster" style:--vl-cluster-gap={SPACE[gap]}>{@render children()}</div>
