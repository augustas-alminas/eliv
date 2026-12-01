<script lang="ts">
  import { Button, Icon, Notice, Popover, Progress, Status, type IconName } from 'veil-ui';
  import {
    classifyLiveSessions,
    desktopUpdates,
    formatDownloadProgress,
    formatReleaseDate,
    isDesktopHost,
    ReleaseNotesView,
    UpdateSessionNotice,
    useWorkbench,
  } from '$core';
  import './update-menu.css';

  let { hasTools = false }: { readonly hasTools?: boolean } = $props();

  const store = useWorkbench();
  const inDesktop = isDesktopHost();

  let wrapEl = $state<HTMLDivElement>();
  let confirmingBusy = $state(false);

  const version = $derived(desktopUpdates.availableVersion ?? '');
  const currentVersion = $derived(desktopUpdates.currentVersion || store.version || '0.1.0');
  const releaseDateLabel = $derived(formatReleaseDate(desktopUpdates.releaseDate));
  const liveBreakdown = $derived(classifyLiveSessions(store.liveSessions));
  const progressLabel = $derived(formatDownloadProgress(desktopUpdates.downloadedBytes, desktopUpdates.totalBytes));
  const progressPct = $derived(
    desktopUpdates.progressRatio === undefined ? null : Math.round(desktopUpdates.progressRatio * 100),
  );

  const pillIcon = $derived<IconName>(
    desktopUpdates.status === 'ready'
      ? 'arrow-up'
      : desktopUpdates.status === 'applying'
        ? 'refresh'
        : 'download',
  );

  const pillLabel = $derived.by(() => {
    if (desktopUpdates.status === 'ready') return 'Restart to update';
    if (desktopUpdates.status === 'applying') return 'Updating…';
    if (desktopUpdates.status === 'downloading') {
      return progressPct === null ? 'Downloading…' : `Downloading ${String(progressPct)}%`;
    }
    return `Update v${version}`;
  });

  $effect(() =>
    desktopUpdates.registerPopoverOpener(() => {
      const btn = wrapEl?.querySelector<HTMLButtonElement>('[popovertarget]');
      btn?.click();
    }),
  );

  function requestRestart(close: () => void): void {
    if (liveBreakdown.busy.length > 0) {
      confirmingBusy = true;
      return;
    }
    close();
    void desktopUpdates.apply();
  }

  function confirmStopAndRestart(close: () => void): void {
    confirmingBusy = false;
    close();
    void desktopUpdates.apply();
  }
</script>

{#if inDesktop && desktopUpdates.showTitlebarPill}
  <div
    class="eliv-tb-upd"
    data-state={desktopUpdates.status}
    data-has-tools={hasTools ? '' : undefined}
    bind:this={wrapEl}
  >
    <Popover
      label={pillLabel}
      icon={pillIcon}
      variant="secondary"
      size="sm"
      align="end"
      onopen={() => {
        confirmingBusy = false;
      }}
    >
      {#snippet children(close)}
        <div class="eliv-upd-pop-head">
          <div class="eliv-upd-pop-copy">
            <h2 class="eliv-upd-pop-title">ELIV v{version}</h2>
            <span class="eliv-upd-pop-delta">
              v{currentVersion} → v{version}{#if releaseDateLabel !== null}{' · '}{releaseDateLabel}{/if}
            </span>
          </div>
          {#if desktopUpdates.releaseUrl !== null}
            <a
              class="eliv-upd-pop-ext"
              href={desktopUpdates.releaseUrl}
              target="_blank"
              rel="noopener noreferrer"
            >
              <span>Release</span>
              <Icon name="external" />
            </a>
          {:else if desktopUpdates.status === 'ready'}
            <Status tone="ok">Ready</Status>
          {/if}
        </div>

        {#if desktopUpdates.status === 'downloading'}
          <div class="eliv-upd-pop-progress">
            <Progress value={desktopUpdates.progressRatio} label="Downloading update" />
            <div class="eliv-upd-pop-progress-meta">
              <span>Downloading update…</span>
              <span class="eliv-upd-pop-progress-bytes">{progressLabel}</span>
            </div>
          </div>
        {/if}

        <ReleaseNotesView notes={desktopUpdates.releaseNotes} compact />

        {#if desktopUpdates.error !== null}
          <Notice tone="fail" title="Update error">{desktopUpdates.error}</Notice>
        {/if}

        {#if desktopUpdates.status === 'ready'}
          <UpdateSessionNotice
            breakdown={liveBreakdown}
            onselect={(id) => {
              close();
              store.selectSession(id);
            }}
          />
        {/if}
      {/snippet}

      {#snippet foot(close)}
        <div class="eliv-upd-pop-foot">
          <Button
            variant="ghost"
            size="sm"
            onclick={() => {
              close();
              store.openSettings('general');
            }}
          >
            Settings
          </Button>
          <div class="eliv-upd-pop-acts">
            {#if desktopUpdates.status === 'available'}
              <Button variant="secondary" size="sm" onclick={close}>Later</Button>
              <Button variant="primary" size="sm" onclick={() => void desktopUpdates.download(false)}>Download</Button>
            {:else if desktopUpdates.status === 'downloading'}
              <Button variant="secondary" size="sm" onclick={close}>Hide</Button>
              <Button variant="primary" size="sm" busy>Downloading…</Button>
            {:else if desktopUpdates.status === 'ready'}
              {#if confirmingBusy}
                <Button variant="secondary" size="sm" onclick={() => (confirmingBusy = false)}>Cancel</Button>
                <Button variant="danger" size="sm" onclick={() => confirmStopAndRestart(close)}>Stop & restart</Button>
              {:else}
                <Button variant="secondary" size="sm" onclick={close}>Later</Button>
                <Button variant="primary" size="sm" onclick={() => requestRestart(close)}>Restart to update</Button>
              {/if}
            {:else if desktopUpdates.status === 'applying'}
              <Button variant="primary" size="sm" busy>Restarting…</Button>
            {/if}
          </div>
        </div>
      {/snippet}
    </Popover>
    {#if hasTools}
      <span class="eliv-tb-upd-sep" aria-hidden="true"></span>
    {/if}
  </div>
{/if}
