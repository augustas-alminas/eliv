<script lang="ts">
  import { Icon } from 'veil-ui';
  import { renderReleaseNotesHtml } from './release-notes-render';
  import { formatReleaseDate } from './update-helpers';
  import './release-notes.css';

  let {
    notes,
    version = null,
    date = null,
    releaseUrl = null,
    compact = false,
  }: {
    readonly notes: string | null;
    readonly version?: string | null;
    readonly date?: string | null;
    readonly releaseUrl?: string | null;
    readonly compact?: boolean;
  } = $props();

  const html = $derived(renderReleaseNotesHtml(notes));
  const formattedDate = $derived(formatReleaseDate(date));
  const showHeader = $derived(!compact && (version !== null || formattedDate !== null || releaseUrl !== null));
</script>

<div class="eliv-release-card">
  {#if showHeader}
    <div class="eliv-release-head">
      <span class="eliv-release-meta">
        {version === null ? 'Release notes' : `What's new in v${version}`}
        {#if formattedDate !== null}
          <span class="eliv-release-date"> · {formattedDate}</span>
        {/if}
      </span>
      {#if releaseUrl !== null}
        <a class="eliv-release-link" href={releaseUrl} target="_blank" rel="noopener noreferrer">
          <span>GitHub Release</span>
          <Icon name="external" />
        </a>
      {/if}
    </div>
  {/if}

  {#if html !== ''}
    <div class="eliv-prose eliv-release-body" data-compact={compact ? '' : undefined}>{@html html}</div>
  {:else}
    <p class="eliv-release-empty">Signed release from GitHub Releases.</p>
  {/if}
</div>
