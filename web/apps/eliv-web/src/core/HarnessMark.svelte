<script lang="ts">
  import type { HarnessKind } from './types';
  import './harness-mark.css';

  let {
    harness,
    size = 'md',
    badge = null,
  }: {
    harness: HarnessKind;
    size?: 'sm' | 'md' | 'lg';
    /** Optional 1–2 char profile badge (e.g. `1`/`2` when multiple profiles share a harness). */
    badge?: string | null | undefined;
  } = $props();

  const hasBadge = $derived(badge !== null && badge !== undefined && badge !== '');
</script>

{#snippet glyph()}
  <svg
    class="eliv-hmark"
    data-size={size}
    data-harness={harness}
    viewBox="0 0 20 20"
    fill="none"
    aria-hidden="true"
    focusable="false"
  >
    {#if harness === 'claude'}
      <g fill="currentColor">
        <rect x="8.9" y="2" width="2.2" height="16" rx="1.1" />
        <rect x="8.9" y="2" width="2.2" height="16" rx="1.1" transform="rotate(45 10 10)" />
        <rect x="8.9" y="2" width="2.2" height="16" rx="1.1" transform="rotate(90 10 10)" />
        <rect x="8.9" y="2" width="2.2" height="16" rx="1.1" transform="rotate(135 10 10)" />
      </g>
    {:else if harness === 'codex'}
      <g stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
        <rect x="2" y="3" width="16" height="14" rx="4" />
        <path d="m6 7 3 3-3 3m5 0h3" />
      </g>
    {:else if harness === 'agy'}
      <path
        fill="currentColor"
        fill-rule="evenodd"
        d="M10 2.3c.72 0 1.32.42 1.62 1.08l5.55 12.4c.46 1.03-.3 2.22-1.44 2.22h-.56c-.64 0-1.22-.38-1.48-.97l-1.2-2.75a5.6 5.6 0 0 0-4.98 0l-1.2 2.75c-.26.59-.84.97-1.48.97h-.56c-1.14 0-1.9-1.19-1.44-2.22l5.55-12.4C8.68 2.72 9.28 2.3 10 2.3Zm0 4.6-1.78 4.2a7.5 7.5 0 0 1 3.56 0L10 6.9Z"
      />
    {:else if harness === 'pi'}
      <g fill="currentColor">
        <rect x="2.5" y="3.8" width="15" height="2.3" rx="1.15" />
        <rect x="5.5" y="5" width="2.3" height="11.5" rx="1.15" />
        <path d="M12.1 5h2.3v8.15c0 1.05.5 1.5 1.4 1.5h.45a1.15 1.15 0 0 1 0 2.3h-.7c-2.2 0-3.45-1.28-3.45-3.65V5Z" />
      </g>
    {:else}
      <path
        d="M3.8 6l4.6 4-4.6 4"
        stroke="currentColor"
        stroke-width="2.1"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <rect x="10.2" y="13.4" width="6.3" height="2.1" rx="1.05" fill="currentColor" />
    {/if}
  </svg>
{/snippet}

{#if hasBadge}
  <span class="eliv-hmark-wrap" data-size={size}>
    {@render glyph()}
    <span class="eliv-hmark-badge" aria-hidden="true">{badge}</span>
  </span>
{:else}
  {@render glyph()}
{/if}
