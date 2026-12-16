<script lang="ts">
  import { tick } from 'svelte';
  import { Button, CopyButton, Empty, Icon, Time, useToaster } from 'veil-ui';
  import {
    CompactedMark,
    formatCachePercent,
    groupTurnBlocks,
    HarnessMark,
    parseOsc8Link,
    sessionErrorDetail,
    useWorkbench,
  } from '$core';
  import TranscriptMarkdown from './TranscriptMarkdown.svelte';
  import {
    formatTokenCount,
    isNearBottom,
    laterTurns,
    TranscriptControl,
    turnPlainText,
  } from './transcript-control.svelte';
  import TranscriptWorkGroup from './TranscriptWorkGroup.svelte';
  import './transcript.css';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new TranscriptControl();

  const session = $derived(store.selectedSession);
  const profile = $derived(
    session === undefined ? undefined : store.profiles.find((p) => p.name === session.profile_name),
  );
  const isResuming = $derived(session !== undefined && store.resumingIds.has(session.id));
  const needsProjectHooks = $derived.by(
    () =>
      session !== undefined &&
      profile !== undefined &&
      profile.hook_mode === 'project_local' &&
      !store.isProfileReadyForProject(session.project_id, profile),
  );
  const errorDetail = $derived(
    session !== undefined && session.status === 'error' ? sessionErrorDetail(session) : null,
  );
  const hasTurns = $derived(ctrl.doc !== null && ctrl.doc.items.length > 0);
  const dockStateLabel = $derived.by(() => {
    if (session === undefined) return '';
    if (session.settled_at !== null) return 'Settled';
    return session.status === 'error' ? 'Error' : 'Stopped';
  });
  let scrollHost = $state<HTMLElement>();

  $effect(() => {
    const active = session;
    if (active === undefined) return;
    // A search hit for this session is taken once: the transcript opens at its turn instead of at the end.
    const anchor = store.search.anchor;
    if (anchor?.sessionId === active.id) {
      store.search.anchor = null;
      void ctrl.loadAround(store, active.id, anchor.line);
    } else {
      void ctrl.load(store, active.id);
    }
  });

  $effect(() => {
    const seq = ctrl.anchorSeq;
    const el = scrollHost;
    const id = ctrl.anchorId;
    if (seq === 0 || el === undefined || id === null) return;
    void tick().then(() => {
      const turn = el.querySelector(`[data-turn="${CSS.escape(id)}"]`);
      if (turn !== null) el.scrollTop += turn.getBoundingClientRect().top - el.getBoundingClientRect().top - 16;
    });
  });

  $effect(() => {
    const seq = ctrl.scrollBottomSeq;
    const el = scrollHost;
    if (seq === 0 || el === undefined) return;
    let cancelled = false;
    void tick().then(() => {
      if (cancelled) return;
      el.scrollTop = el.scrollHeight;
      requestAnimationFrame(() => {
        if (!cancelled) el.scrollTop = el.scrollHeight;
      });
    });
    return () => {
      cancelled = true;
    };
  });

  $effect(() => {
    const el = scrollHost;
    const active = session;
    if (el === undefined || active === undefined) return;
    const handleClick = (event: MouseEvent): void => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const anchor = target.closest<HTMLAnchorElement>('a[data-eliv-link]');
      if (anchor === null) return;
      event.preventDefault();
      const rawHref = anchor.dataset['elivLink'];
      if (rawHref === undefined) return;
      const parsed = parseOsc8Link(rawHref);
      if (parsed?.kind === 'file') {
        store.openPreviewFile(parsed.path, {
          line: parsed.line,
          sessionId: active.id,
          source: 'terminal_link',
        });
      }
    };
    el.addEventListener('click', handleClick);
    return () => el.removeEventListener('click', handleClick);
  });
</script>

{#if session !== undefined}
  <div class="eliv-tr">
    <div class="eliv-tr-scroll" bind:this={scrollHost}>
      {#key session.id}
        <div class="eliv-tr-col">
          {#if ctrl.loading && ctrl.doc === null}
            <div class="eliv-tr-notice">Loading transcript…</div>
          {:else if ctrl.error !== null}
            <div class="eliv-tr-notice">{ctrl.error}</div>
          {:else if ctrl.doc === null || ctrl.doc.items.length === 0}
            <div class="eliv-tr-empty">
              {#if errorDetail !== null}
                <Empty icon="alert" title="Session exited with an error">
                  <span class="eliv-tr-empty-error">{errorDetail}</span>
                  {#snippet actions()}
                    <CopyButton text={errorDetail} label="Copy error" />
                  {/snippet}
                </Empty>
              {:else}
                <Empty icon="book" title="No transcript recorded">
                  {#if session.harness === 'shell'}
                    Shell sessions do not write structured transcripts.
                  {:else}
                    No conversation history was captured for this session yet.
                  {/if}
                  {#snippet actions()}
                    {#if needsProjectHooks}
                      <Button
                        variant="secondary"
                        size="sm"
                        icon="sliders"
                        onclick={() => store.openSettings('projects', session.project_id)}
                      >
                        Project settings
                      </Button>
                    {/if}
                  {/snippet}
                </Empty>
              {/if}
            </div>
          {:else}
            <div class="eliv-tr-meta-line">
              <div class="eliv-tr-meta-facts">
                {#if ctrl.doc.model !== null}
                  <span class="eliv-tr-meta-mono">{ctrl.doc.model}</span>
                  <span aria-hidden="true">·</span>
                {/if}
                <span>{ctrl.doc.total_items} {ctrl.doc.total_items === 1 ? 'turn' : 'turns'}</span>
                {#if ctrl.doc.total_input_tokens > 0 || ctrl.doc.total_output_tokens > 0}
                  <span aria-hidden="true">·</span>
                  <span>
                    {formatTokenCount(ctrl.doc.total_input_tokens)} in / {formatTokenCount(ctrl.doc.total_output_tokens)}
                    out
                  </span>
                {/if}
                {#if (ctrl.doc.total_cache_read_tokens ?? 0) > 0 && ctrl.doc.total_input_tokens > 0}
                  <span aria-hidden="true">·</span>
                  <span>
                    {formatCachePercent((ctrl.doc.total_cache_read_tokens ?? 0) / ctrl.doc.total_input_tokens)} cache
                  </span>
                {/if}
              </div>
              <Button
                variant="ghost"
                size="sm"
                icon="refresh"
                label="Refresh transcript"
                busy={ctrl.loading}
                onclick={() => void ctrl.load(store, session.id, true, isNearBottom(scrollHost))}
              />
            </div>

            {#if ctrl.doc.has_more}
              <div class="eliv-tr-more">
                <Button
                  variant="secondary"
                  size="sm"
                  busy={ctrl.loadingEarlier}
                  onclick={() => void ctrl.loadEarlier(store, session.id, scrollHost)}
                >
                  Load earlier turns ({ctrl.doc.start_index} remaining)
                </Button>
              </div>
            {/if}

            <div class="eliv-tr-stream">
              {#each ctrl.doc.items as item (item.id)}
                {@const segments = groupTurnBlocks(item)}
                {@const copyable = turnPlainText(item) !== ''}
                <article
                  class="eliv-tr-turn"
                  data-role={item.role}
                  data-turn={item.id}
                  data-anchor={item.id === ctrl.anchorId ? '' : undefined}
                >
                  <div class="eliv-tr-body">
                    {#each segments as seg (seg.key)}
                      {#if seg.kind === 'text'}
                        <TranscriptMarkdown text={seg.text} sessionId={session.id} />
                      {:else if seg.kind === 'work'}
                        <TranscriptWorkGroup {seg} {ctrl} sessionId={session.id} />
                      {:else if seg.kind === 'compaction' && seg.summary !== null}
                        <details class="eliv-tr-compaction">
                          <summary class="eliv-tr-compaction-line">
                            <Icon name="chevron-right" /><CompactedMark />{seg.label}
                          </summary>
                          <TranscriptMarkdown text={seg.summary} sessionId={session.id} />
                        </details>
                      {:else if seg.kind === 'compaction'}
                        <div class="eliv-tr-compaction eliv-tr-compaction-line"><CompactedMark />{seg.label}</div>
                      {:else}
                        <div class="eliv-tr-notice">{seg.text}</div>
                      {/if}
                    {/each}
                  </div>

                  <footer class="eliv-tr-turn-foot">
                    {#if item.timestamp !== null}
                      <span class="eliv-tr-ts"><Time value={item.timestamp} mode="relative" tip={false} /></span>
                    {/if}
                    {#if copyable}
                      <button
                        class="eliv-tr-copy"
                        type="button"
                        title="Copy"
                        aria-label="Copy message"
                        onclick={() => void ctrl.copyTurn(item, toaster)}
                      >
                        <Icon name="copy" />
                      </button>
                    {/if}
                  </footer>
                </article>
              {/each}
            </div>

            {#if laterTurns(ctrl.doc) > 0}
              <div class="eliv-tr-more">
                <Button
                  variant="secondary"
                  size="sm"
                  busy={ctrl.loadingLater}
                  onclick={() => void ctrl.loadLater(store, session.id)}
                >
                  Load later turns ({laterTurns(ctrl.doc)} remaining)
                </Button>
              </div>
            {/if}
          {/if}
        </div>
      {/key}
    </div>

    {#if !session.pty_alive || (errorDetail !== null && hasTurns)}
      <div class="eliv-tr-dock-wrap">
        {#if errorDetail !== null && hasTurns}
          <div class="eliv-tr-error-banner" role="alert">
            <span class="eliv-tr-error-ico" aria-hidden="true"><Icon name="circle-x" /></span>
            <div class="eliv-tr-error-copy">
              <span class="eliv-tr-error-title">Session error</span>
              <p class="eliv-tr-error-msg">{errorDetail}</p>
            </div>
            <CopyButton text={errorDetail} label="Copy error" />
          </div>
        {/if}
        {#if !session.pty_alive}
          <div class="eliv-tr-dock">
            <div class="eliv-tr-dock-info">
              <HarnessMark harness={session.harness} size="sm" badge={store.profileBadges.get(session.profile_name)} />
              <span class="eliv-tr-dock-profile">{profile?.label ?? session.profile_name}</span>
              <span class="eliv-tr-dock-sep" aria-hidden="true">·</span>
              <span class="eliv-tr-dock-state" data-error={session.status === 'error' ? '' : undefined}
                >{dockStateLabel}</span
              >
            </div>
            <Button
              variant="primary"
              size="sm"
              icon="play"
              busy={isResuming}
              onclick={() => void ctrl.resume(store, session.id, toaster)}>Resume</Button
            >
          </div>
        {/if}
      </div>
    {/if}
  </div>
{/if}
