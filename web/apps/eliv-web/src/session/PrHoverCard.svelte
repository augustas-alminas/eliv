<script lang="ts">
  import { Icon, Status, Tag, type IconName } from 'veil-ui';
  import { prChecksTone, type PullRequest } from '$core';
  import './pr-hover.css';

  let { pr }: { pr: PullRequest } = $props();

  const STATE_META: Readonly<Record<PullRequest['state'], { readonly label: string; readonly icon: IconName }>> = {
    open: { label: 'Open', icon: 'pr' },
    draft: { label: 'Draft', icon: 'pr-draft' },
    merged: { label: 'Merged', icon: 'pr-merged' },
    closed: { label: 'Closed', icon: 'pr-closed' },
  };

  const REVIEW_META: Readonly<
    Record<NonNullable<PullRequest['review']>, { readonly label: string; readonly tone: 'ok' | 'fail' | 'neutral' }>
  > = {
    approved: { label: 'Approved', tone: 'ok' },
    changes_requested: { label: 'Changes requested', tone: 'fail' },
    review_required: { label: 'Review required', tone: 'neutral' },
  };

  const CHECKS_LABELS: Readonly<Record<PullRequest['checks'], string>> = {
    passing: 'Checks passing',
    failing: 'Checks failing',
    pending: 'Checks pending',
    none: '',
  };

  function formatUpdated(iso: string): string {
    const ms = Date.parse(iso);
    if (Number.isNaN(ms)) return iso;
    return new Intl.DateTimeFormat(undefined, {
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
    }).format(new Date(ms));
  }

  const active = $derived(pr.state === 'open' || pr.state === 'draft');
  const stateMeta = $derived(STATE_META[pr.state]);
  const reviewMeta = $derived(active && pr.review !== null ? REVIEW_META[pr.review] : null);
  const checksLabel = $derived(active ? CHECKS_LABELS[pr.checks] : '');
  const updatedLabel = $derived(pr.updated_at === '' ? '' : formatUpdated(pr.updated_at));
</script>

<div class="eliv-prhov">
  <header class="eliv-prhov-head">
    <div class="eliv-prhov-title">{pr.title}</div>
    <div class="eliv-prhov-badges">
      <span class="eliv-prhov-state" data-state={pr.state}>
        <Icon name={stateMeta.icon} />
        <span>{stateMeta.label}</span>
      </span>
      {#if reviewMeta !== null}
        {#if reviewMeta.tone === 'neutral'}
          <Tag face="ui">{reviewMeta.label}</Tag>
        {:else}
          <Status tone={reviewMeta.tone}>{reviewMeta.label}</Status>
        {/if}
      {/if}
      {#if checksLabel !== ''}
        <Status tone={prChecksTone(pr.checks)}>{checksLabel}</Status>
      {/if}
    </div>
  </header>

  <div class="eliv-prhov-facts">
    <div class="eliv-prhov-row">
      <span class="eliv-prhov-icon"><Icon name={stateMeta.icon} /></span>
      <span class="eliv-prhov-mono">{pr.repo} #{pr.number}</span>
    </div>

    {#if pr.head_branch !== ''}
      <div class="eliv-prhov-row">
        <span class="eliv-prhov-icon"><Icon name="branch" /></span>
        <span class="eliv-prhov-mono">{pr.head_branch}</span>
      </div>
    {/if}

    {#if updatedLabel !== ''}
      <div class="eliv-prhov-row">
        <span class="eliv-prhov-icon"><Icon name="clock" /></span>
        <span class="eliv-prhov-val">Updated {updatedLabel}</span>
      </div>
    {/if}
  </div>

  <footer class="eliv-prhov-foot">
    <span>Click to open on GitHub</span>
    {#if !pr.own}
      <span>Referenced</span>
    {/if}
  </footer>
</div>
