<script lang="ts">
  import { untrack } from 'svelte';
  import { Button, CopyButton, Tag, Time, useToaster } from 'veil-ui';
  import {
    formatCachePercent,
    formatCompactTokens,
    formatUsd,
    HarnessMark,
    pathBaseName,
    projectRelativePath,
    sessionErrorDetail,
    useWorkbench,
    type SessionUsageSummary,
    type SessionView,
  } from '$core';

  let { session }: { session: SessionView } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  let restarting = $state(false);
  let usage = $state<SessionUsageSummary | null>(null);

  const sessionId = $derived(session.id);
  const sessionHarness = $derived(session.harness);

  $effect(() => {
    const id = sessionId;
    const harness = sessionHarness;
    void store.usageRevision;
    if (harness === 'shell') {
      usage = null;
      return;
    }
    untrack(() => {
      if (usage !== null && usage.session_id !== id) {
        usage = null;
      }
    });
    let cancelled = false;
    void store.api.usage
      .sessionUsage(id)
      .then((res) => {
        if (!cancelled) usage = res;
      })
      .catch(() => {
        if (!cancelled) usage = null;
      });
    return () => {
      cancelled = true;
    };
  });

  const projectRoot = $derived(store.projectById.get(session.project_id)?.root_path ?? null);
  // '' is the project root; null is a folder outside the project, shown whole.
  const folder = $derived(projectRoot === null ? null : projectRelativePath(session.cwd, projectRoot));
  const shortId = $derived(session.native_session_id?.slice(0, 8) ?? null);
  const canOpenTranscript = $derived(session.pty_alive && store.sessionMode === 'terminal');
  const transcriptName = $derived(
    session.transcript_path === null ? null : pathBaseName(session.transcript_path),
  );
  const errorDetail = $derived(sessionErrorDetail(session));
  const spawnedVersion = $derived(session.spawned_version ?? null);
  const diskVersion = $derived(store.profiles.find((p) => p.name === session.profile_name)?.version ?? null);
  const hasNewerBinary = $derived(
    session.pty_alive && spawnedVersion !== null && diskVersion !== null && diskVersion !== spawnedVersion,
  );
  const canRestartOnNewBinary = $derived(session.kind !== 'delegated' && session.status !== 'working');

  async function revealFolder(): Promise<void> {
    try {
      await store.api.revealInExplorer({ path: session.cwd, session_id: session.id });
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to open folder');
    }
  }

  async function restartOnNewBinary(): Promise<void> {
    if (restarting || !canRestartOnNewBinary) return;
    restarting = true;
    try {
      // Kill via API directly so we stay on the terminal view instead of flashing to Overview.
      await store.api.killSession(session.id);
      store.unread.clear(session.id);
      await store.resumeSession(session.id);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Could not restart session');
    } finally {
      restarting = false;
    }
  }
</script>

<dl class="eliv-ss-dl">
  <dt class="eliv-ss-dt">Profile</dt>
  <dd class="eliv-ss-dd">
    <HarnessMark harness={session.harness} size="sm" badge={store.profileBadges.get(session.profile_name)} />
    <span class="eliv-ss-dd-text">{session.profile_name}</span>
    {#if spawnedVersion !== null}
      <Tag face="mono">v{spawnedVersion}</Tag>
    {/if}
  </dd>

  {#if hasNewerBinary && diskVersion !== null}
    <div class="eliv-ss-ver-hint">
      <span>v{diskVersion} is installed on disk.</span>
      {#if canRestartOnNewBinary}
        <Button variant="ghost" size="sm" busy={restarting} onclick={() => void restartOnNewBinary()}>
          Stop &amp; Resume
        </Button>
      {/if}
    </div>
  {/if}

  <dt class="eliv-ss-dt">Folder</dt>
  <dd class="eliv-ss-dd">
    <span class="eliv-ss-dd-text" title={session.cwd}>{folder === '' ? 'Project root' : (folder ?? session.cwd)}</span>
    <Button
      variant="ghost"
      size="sm"
      icon="folder-open"
      label="Open folder in Explorer"
      onclick={() => void revealFolder()}
    />
    <CopyButton text={session.cwd} label="Copy folder path" />
  </dd>

  <dt class="eliv-ss-dt">Started</dt>
  <dd class="eliv-ss-dd">
    <span class="eliv-ss-dd-text"><Time value={session.created_at} /></span>
  </dd>

  <dt class="eliv-ss-dt">Last active</dt>
  <dd class="eliv-ss-dd">
    <span class="eliv-ss-dd-text"><Time value={session.last_activity_at} mode="relative" /></span>
  </dd>

  {#if errorDetail !== null}
    <div class="eliv-ss-err" role="alert">
      <div class="eliv-ss-err-head">
        <span class="eliv-ss-err-label">Error</span>
        <CopyButton text={errorDetail} label="Copy error" />
      </div>
      <p class="eliv-ss-err-msg">{errorDetail}</p>
    </div>
  {/if}

  {#if session.native_session_id !== null}
    <dt class="eliv-ss-dt">Session ID</dt>
    <dd class="eliv-ss-dd">
      <span class="eliv-ss-dd-text" title={session.native_session_id}>{shortId}</span>
      <CopyButton text={session.native_session_id} label="Copy session ID" />
    </dd>
  {/if}

  {#if session.transcript_path !== null}
    <dt class="eliv-ss-dt">Transcript</dt>
    <dd class="eliv-ss-dd">
      <span class="eliv-ss-dd-text" title={session.transcript_path}>{transcriptName}</span>
      {#if canOpenTranscript}
        <Button variant="ghost" size="sm" onclick={() => store.setSessionMode('transcript')}>Open</Button>
      {/if}
      <CopyButton text={session.transcript_path} label="Copy transcript path" />
    </dd>
  {/if}

  {#if usage !== null && usage.available && usage.session_id === sessionId}
    {@const ut = usage.totals}
    {@const modelList = usage.models.map((m) => m.model).join(', ')}
    {#if modelList !== ''}
      <dt class="eliv-ss-dt">Model</dt>
      <dd class="eliv-ss-dd">
        <span class="eliv-ss-dd-text" title={modelList}>{usage.primary_model ?? modelList}</span>
      </dd>
    {/if}

    <dt class="eliv-ss-dt">Tokens</dt>
    <dd class="eliv-ss-dd">
      <span
        class="eliv-ss-dd-text"
        title={`${formatCompactTokens(ut.uncached_input_tokens)} uncached · ${formatCompactTokens(ut.cache_read_tokens)} cache read · ${formatCompactTokens(ut.cache_write_tokens)} cache write · ${formatCompactTokens(ut.output_tokens)} out`}
      >
        {formatCompactTokens(ut.total_tokens)}
      </span>
      <span class="eliv-ss-dd-sub">{formatCompactTokens(ut.output_tokens)} out</span>
    </dd>

    {#if ut.cache_read_tokens > 0 || ut.cache_write_tokens > 0}
      <dt class="eliv-ss-dt">Cache hit</dt>
      <dd class="eliv-ss-dd">
        <span class="eliv-ss-dd-text eliv-ss-dd-ok">{formatCachePercent(ut.cache_hit_rate)}</span>
        {#if ut.cache_savings_usd > 0}
          <span class="eliv-ss-dd-sub">{formatUsd(ut.cache_savings_usd)} saved</span>
        {/if}
      </dd>
    {/if}

    <dt class="eliv-ss-dt">Est. cost</dt>
    <dd class="eliv-ss-dd">
      <span class="eliv-ss-dd-text">
        {ut.cost_usd > 0 || ut.unpriced_tokens === 0 ? formatUsd(ut.cost_usd) : 'Unpriced'}
      </span>
      <span class="eliv-ss-dd-sub">· {ut.turns} {ut.turns === 1 ? 'turn' : 'turns'}</span>
    </dd>
  {/if}
</dl>
