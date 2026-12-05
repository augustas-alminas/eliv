<script lang="ts">
  import { ContextMenu } from 'veil-ui';
  import type { RailContextControl } from './context-control.svelte';

  let { ctx }: { ctx: RailContextControl } = $props();
</script>

<ContextMenu control={ctx.menu} />
