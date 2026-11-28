<script lang="ts">
  import { Button } from 'veil-ui';
  import {
    HarnessMark,
    prChecksTone,
    prReviewBadge,
    selectSessionsWithOpenPrs,
    sessionStatusPresentation,
    useWorkbench,
  } from '$core';
  import './sessions-prs.css';

  const LIMIT = 8;

  const store = useWorkbench();
  let expanded = $state(false);
  let refreshing = $state(false);

  const items = $derived(selectSessionsWithOpenPrs(store.sessions));
  const visible = $derived(expanded ? items : items.slice(0, LIMIT));

  async function refresh(): Promise<void> {
    refreshing = true;
    try {
      await store.api.refreshPrs(true);
    } catch {
      // Without gh or a login the panel stays hidden or unchanged.
    } finally {
      refreshing = false;
    }
  }
</script>

{#if items.length > 0}
  <section class="eliv-ov-panel" aria-label="Sessions with open pull requests">
    <header class="eliv-ov-panel-head">
      <div class="eliv-ov-panel-title-wrap">
        <h2 class="eliv-ov-panel-title">Sessions with open PRs</h2>
        <span class="eliv-ov-count">{items.length}</span>
      </div>
      <Button
        variant="ghost"
        size="sm"
        icon="refresh"
        label="Refresh pull requests"
        busy={refreshing}
        onclick={() => void refresh()}
      />
    </header>
    <div class="eliv-ov-panel-pad eliv-ov-spr-wrap">
      <ul class="eliv-ov-spr-list">
        {#each visible as item (item.session.id)}
          {@const session = item.session}
          {@const status = sessionStatusPresentation(session.status, session.pty_alive)}
          <li class="eliv-ov-spr-row">
            <button
              class="eliv-ov-spr-sess"
              type="button"
              title={`${session.title} (${session.profile_name})`}
              onclick={() => store.selectSession(session.id)}
            >
              <span
                class="eliv-ov-spr-sdot"
                data-tone={status.tone}
                data-live={status.live ? '' : undefined}
                aria-hidden="true"
              ></span>
              <span class="eliv-ov-spr-mark" aria-hidden="true">
                <HarnessMark harness={session.harness} size="sm" badge={store.profileBadges.get(session.profile_name)} />
              </span>
              <span class="eliv-ov-spr-title">{session.title}</span>
              {#if session.status === 'settled'}
                <span class="eliv-ov-spr-settled">Settled</span>
              {/if}
            </button>
            <div class="eliv-ov-spr-prs">
              {#each item.prs as pr (pr.url)}
                {@const repoName = pr.repo.split('/').at(-1) ?? pr.repo}
                {@const badge = prReviewBadge(pr)}
                <a
                  class="eliv-ov-spr-pr"
                  href={pr.url}
                  target="_blank"
                  rel="noopener noreferrer"
                  title={`${pr.title} · ${pr.repo} #${String(pr.number)}`}
                >
                  {#if pr.checks !== 'none'}
                    <span class="eliv-ov-pr-dot" data-tone={prChecksTone(pr.checks)} title={`Checks ${pr.checks}`}></span>
                  {/if}
                  <span class="eliv-ov-spr-num">{repoName}#{pr.number}</span>
                  {#if badge !== null}
                    <span class="eliv-ov-spr-badge" data-tone={badge.tone}>{badge.label}</span>
                  {/if}
                </a>
              {/each}
            </div>
          </li>
        {/each}
      </ul>
      {#if items.length > LIMIT}
        <button class="eliv-ov-spr-more" type="button" onclick={() => (expanded = !expanded)}>
          {expanded ? 'Show fewer' : `Show all ${String(items.length)}`}
        </button>
      {/if}
    </div>
  </section>
{/if}
