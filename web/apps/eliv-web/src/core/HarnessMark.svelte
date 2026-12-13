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
      <path
        fill="currentColor"
        transform={size === 'sm' ? 'translate(1.6 1.6) scale(0.7)' : 'translate(0.5 0.5) scale(0.79167)'}
        d="M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z"
      />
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
