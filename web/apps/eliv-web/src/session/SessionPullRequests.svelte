<script lang="ts">
  import { untrack } from 'svelte';
  import { Button, Icon, useHoverCard, type IconName } from 'veil-ui';
  import { prChecksTone, useWorkbench, type PullRequest, type SessionView } from '$core';
  import PrHoverCard from './PrHoverCard.svelte';

  let {
    session,
    visible,
    open = true,
    onToggle,
  }: {
    session: SessionView;
    visible: boolean;
    open?: boolean;
    onToggle?: () => void;
  } = $props();

  const store = useWorkbench();
  const hover = useHoverCard();
  const prs = $derived(session.prs ?? []);
  const showRepoName = $derived(
    session.work !== undefined ||
      store.projectById.get(session.project_id)?.layout === 'wrapper' ||
      new Set(prs.map((pr) => pr.repo)).size > 1,
  );
  let asking = $state(false);

  const STATE_ICON: Readonly<Record<PullRequest['state'], IconName>> = {
    open: 'pr',
    draft: 'pr-draft',
    merged: 'pr-merged',
    closed: 'pr-closed',
  };

  function compactPrStatus(pr: PullRequest): { readonly label: string; readonly tone: string } {
    if (pr.state === 'merged') return { label: 'Merged', tone: 'merged' };
    if (pr.state === 'closed') return { label: 'Closed', tone: 'closed' };
    if (pr.state === 'draft') return { label: 'Draft', tone: 'draft' };
    if (pr.review === 'changes_requested') return { label: 'Changes', tone: 'changes' };
    if (pr.review === 'approved') return { label: 'Approved', tone: 'open' };
    return { label: 'Open', tone: 'open' };
  }

  // The daemon fetches in the background (cached for two minutes); results arrive with the session's next upsert.
  $effect(() => {
    const id = session.id;
    if (!visible) return;
    untrack(() => {
      store.api.refreshSessionPrs(id).catch(() => null);
    });
  });

  async function refresh(): Promise<void> {
    asking = true;
    try {
      await store.api.refreshSessionPrs(session.id, true);
    } catch {
      // Without gh or a login the section simply stays as it is.
    } finally {
      asking = false;
    }
  }
</script>

{#if prs.length > 0}
  <section class="eliv-ss-section">
    <div class="eliv-ss-sec-head">
      <button type="button" class="eliv-ss-collapse-head" aria-expanded={open} onclick={() => onToggle?.()}>
        <span class="eliv-ss-chev" data-open={open ? '' : undefined}>
          <Icon name="chevron-right" />
        </span>
        <span class="eliv-ss-heading">
          Pull requests
          <span class="eliv-ss-count">{prs.length}</span>
        </span>
      </button>
      <div class="eliv-ss-sec-acts">
        <Button
          variant="ghost"
          size="sm"
          icon="refresh"
          label="Refresh pull requests"
          busy={asking}
          onclick={() => void refresh()}
        />
      </div>
    </div>
    {#if open}
      <div class="eliv-ss-prs">
      {#each prs as pr (pr.url)}
        {@const active = pr.state === 'open' || pr.state === 'draft'}
        {@const badge = compactPrStatus(pr)}
        {@const refLabel = showRepoName
          ? `${pr.repo.split('/').at(-1) ?? pr.repo}#${String(pr.number)}`
          : `#${String(pr.number)}`}
        {#snippet preview()}
          <PrHoverCard {pr} />
        {/snippet}
        <a
          class="eliv-ss-pr"
          href={pr.url}
          target="_blank"
          rel="noopener noreferrer"
          aria-label={`${pr.repo} #${String(pr.number)} ${pr.title}`}
          onpointerenter={(event) => {
            if (event.pointerType !== 'touch') {
              hover.enter(event.currentTarget, preview, { side: 'left', align: 'start' });
            }
          }}
          onpointerleave={() => hover.leave()}
          onpointerdown={() => hover.close()}
          onclick={() => hover.close()}
        >
          <span class="eliv-ss-pr-top">
            <span class="eliv-ss-pr-ico" data-state={pr.state} aria-hidden="true">
              <Icon name={STATE_ICON[pr.state]} />
            </span>
            <span class="eliv-ss-pr-title">{pr.title}</span>
          </span>
          <span class="eliv-ss-pr-meta">
            <span class="eliv-ss-pr-num">{refLabel}</span>
            <span class="eliv-ss-pr-end">
              {#if active && pr.checks !== 'none'}
                <span class="eliv-ss-pr-dot" data-tone={prChecksTone(pr.checks)}></span>
              {/if}
              <span class="eliv-ss-pr-state" data-tone={badge.tone}>{badge.label}</span>
            </span>
          </span>
        </a>
      {/each}
    </div>
    {/if}
  </section>
{/if}
