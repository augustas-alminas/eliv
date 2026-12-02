<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Button, Notice, Status, Tag, useToaster } from 'veil-ui';
  import {
    formatUpdateDuration,
    harnessDisplayName,
    HarnessMark,
    liveSessionsUsingBinary,
    useWorkbench,
    type ProfileUpdateView,
  } from '$core';
  import './profile-update-dialog.css';

  let { terminal }: { readonly terminal: Snippet<[string]> } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const titleId = $props.id();

  let element = $state<HTMLDialogElement>();
  let nowMs = $state(Date.now());
  let actionError = $state<string | null>(null);
  let retrying = $state(false);

  const run = $derived(store.profileUpdates.activeRun);
  const running = $derived(run?.state === 'running');
  const upgraded = $derived(
    run?.state === 'succeeded' &&
      run.version_before !== undefined &&
      run.version_after !== undefined &&
      run.version_before !== run.version_after,
  );
  const affectedSessions = $derived(
    run === undefined ? [] : liveSessionsUsingBinary(store.liveSessions, store.profiles, run.binary_path, run.shared_profiles),
  );

  $effect(() => {
    store.profileUpdates.setBackgroundFinishHandler((finished) => {
      const name = harnessDisplayName(finished.harness, finished.profile_label);
      const verb = finished.state === 'failed' ? 'failed' : finished.state === 'cancelled' ? 'cancelled' : 'finished';
      toaster.show(`${name} update ${verb}`, {
        label: 'View',
        act: () => store.profileUpdates.openRun(finished.run_id),
      });
    });
    return () => {
      store.profileUpdates.setBackgroundFinishHandler(null);
    };
  });

  $effect(() => {
    void run?.run_id;
    actionError = null;
  });

  $effect(() => {
    const el = element;
    if (el === undefined) return;
    if (run !== undefined && !el.open) el.showModal();
    else if (run === undefined && el.open) el.close();
  });

  $effect(() => {
    if (!running) return;
    nowMs = Date.now();
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 250);
    return () => {
      clearInterval(timer);
    };
  });

  function statusOf(current: ProfileUpdateView): {
    readonly tone: 'info' | 'ok' | 'fail' | 'neutral';
    readonly label: string;
  } {
    if (current.state === 'running') return { tone: 'info', label: 'Updating' };
    if (current.state === 'failed') return { tone: 'fail', label: 'Failed' };
    if (current.state === 'cancelled') return { tone: 'neutral', label: 'Cancelled' };
    if (current.version_before !== undefined && current.version_after !== undefined) {
      return current.version_before === current.version_after
        ? { tone: 'ok', label: 'Up to date' }
        : { tone: 'ok', label: 'Updated' };
    }
    return { tone: 'ok', label: 'Finished' };
  }

  function footerMeta(current: ProfileUpdateView): string {
    const dur = formatUpdateDuration(current.started_at, current.finished_at, nowMs);
    if (current.state === 'running') return `Running · ${dur}`;
    if (current.state === 'cancelled') return `Cancelled · ${dur}`;
    if (current.exit_code !== undefined) return `Finished in ${dur} · exit ${String(current.exit_code)}`;
    return `Finished in ${dur}`;
  }

  async function onClose(): Promise<void> {
    if (run === undefined) return;
    await store.profileUpdates.closeOrDismiss(run.run_id);
  }

  async function onCancel(): Promise<void> {
    if (run === undefined) return;
    actionError = null;
    try {
      await store.profileUpdates.cancel(run.run_id);
    } catch (err) {
      actionError = err instanceof Error ? err.message : 'Could not cancel update';
    }
  }

  async function onRetry(): Promise<void> {
    if (run === undefined || retrying) return;
    const profileName = run.profile_name;
    const prevRunId = run.run_id;
    actionError = null;
    retrying = true;
    try {
      await store.profileUpdates.start(profileName);
      void store.profileUpdates.dismissFinished(prevRunId);
    } catch (err) {
      actionError = err instanceof Error ? err.message : 'Could not restart update';
    } finally {
      retrying = false;
    }
  }

  function jumpToSession(sessionId: string): void {
    if (run !== undefined) void store.profileUpdates.closeOrDismiss(run.run_id);
    store.selectSession(sessionId);
  }
</script>

<dialog
  class="eliv-upd-dlg"
  aria-labelledby={titleId}
  bind:this={element}
  onclose={() => {
    if (element?.open === true) return;
    void onClose();
  }}
>
  {#if run !== undefined}
    {@const st = statusOf(run)}
    {@const heading = harnessDisplayName(run.harness, run.profile_label)}
    {@const displayedVersion = run.version_after ?? run.version_before}
    <header class="eliv-upd-dlg-head">
      <div class="eliv-upd-dlg-lead">
        <span class="eliv-upd-dlg-icon" aria-hidden="true">
          <HarnessMark harness={run.harness} size="lg" />
        </span>
        <div class="eliv-upd-dlg-copy">
          <h2 class="eliv-upd-dlg-title" id={titleId}>
            <span>Update {heading}</span>
            {#if upgraded && run.version_before !== undefined && run.version_after !== undefined}
              <Tag face="mono">
                v{run.version_before}<span class="eliv-upd-dlg-ver-arrow">→</span><span class="eliv-upd-dlg-ver-new"
                  >v{run.version_after}</span
                >
              </Tag>
            {:else if displayedVersion !== undefined}
              <Tag face="mono">v{displayedVersion}</Tag>
            {/if}
          </h2>
          <p class="eliv-upd-dlg-path">{run.binary_path}</p>
          {#if run.shared_profiles.length > 1}
            <p class="eliv-upd-dlg-shared">
              Shared by {run.shared_profiles.join(', ')} · env from <code>{run.profile_name}</code>
            </p>
          {/if}
        </div>
      </div>
      <Status tone={st.tone} tinted live={running}>{st.label}</Status>
    </header>

    <div class="eliv-upd-dlg-body">
      {#if actionError !== null}
        <Notice tone="fail" title="Update action failed">{actionError}</Notice>
      {/if}
      {#if running && affectedSessions.length > 0}
        <Notice
          tone="warn"
          title={`${String(affectedSessions.length)} live ${affectedSessions.length === 1 ? 'session uses' : 'sessions use'} this binary`}
        >
          <p class="eliv-upd-dlg-notice-copy">
            Active terminals are never stopped automatically. Stop &amp; Resume them after updating to switch versions.
          </p>
          <ul class="eliv-upd-dlg-chips">
            {#each affectedSessions.slice(0, 4) as sess (sess.id)}
              <li>
                <button
                  type="button"
                  class="eliv-upd-dlg-chip"
                  title={`Open ${sess.title}`}
                  onclick={() => jumpToSession(sess.id)}
                >
                  <span class="eliv-upd-dlg-chip-dot" data-state={sess.status} aria-hidden="true"></span>
                  <span class="eliv-upd-dlg-chip-name">{sess.title}</span>
                </button>
              </li>
            {/each}
          </ul>
        </Notice>
      {:else if upgraded && run.version_after !== undefined && affectedSessions.length > 0}
        <Notice tone="ok" title={`Updated to v${run.version_after}`}>
          <p class="eliv-upd-dlg-notice-copy">
            New sessions will launch v{run.version_after} automatically. Stop &amp; Resume your {String(
              affectedSessions.length,
            )} open {affectedSessions.length === 1 ? 'session' : 'sessions'} when ready.
          </p>
        </Notice>
      {/if}

      <div class="eliv-upd-dlg-pty">
        <div class="eliv-upd-dlg-pty-bar">
          <span>$ {run.command_display}</span>
          {#if run.exit_code !== undefined}
            <span class="eliv-upd-dlg-pty-exit" data-fail={run.exit_code !== 0 ? '' : undefined}>
              exit {String(run.exit_code)}
            </span>
          {:else}
            <span>PTY</span>
          {/if}
        </div>
        <div class="eliv-upd-dlg-term-wrap">
          {#key run.pty_id}
            {@render terminal(run.pty_id)}
          {/key}
        </div>
      </div>
    </div>

    <footer class="eliv-upd-dlg-foot">
      <span class="eliv-upd-dlg-foot-meta">{footerMeta(run)}</span>
      <div class="eliv-upd-dlg-foot-acts">
        {#if running}
          <Button variant="ghost" size="sm" onclick={() => void onClose()}>Run in background</Button>
          <Button
            variant="danger"
            size="sm"
            busy={store.profileUpdates.cancellingId === run.run_id}
            onclick={() => void onCancel()}
          >
            Cancel
          </Button>
        {:else if run.state === 'failed' || run.state === 'cancelled'}
          <Button variant="ghost" size="sm" onclick={() => void onClose()}>Close</Button>
          <Button variant="secondary" size="sm" busy={retrying} onclick={() => void onRetry()}>Retry</Button>
        {:else}
          <Button variant="primary" size="sm" onclick={() => void onClose()}>Done</Button>
        {/if}
      </div>
    </footer>
  {/if}
</dialog>
