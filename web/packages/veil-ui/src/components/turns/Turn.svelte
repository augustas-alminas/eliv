<script lang="ts">
  import type { Snippet } from 'svelte';
  import './turn.css';

  let {
    number,
    role,
    children,
  }: {
    number: number;
    /** "user", "assistant", "system" */
    role: string;
    children: Snippet;
  } = $props();
</script>

<li class="vl-turn">
  <span class="vl-turn-role"><b class="vl-turn-number">Turn {number}</b>{role}</span>
  <div class="vl-turn-text">{@render children()}</div>
</li>
