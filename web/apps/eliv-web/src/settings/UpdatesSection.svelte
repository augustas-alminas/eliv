<script lang="ts">
  import { Button, Dialog, Notice, Progress, Row, Rows, Status, Switch, Tag } from 'veil-ui';
  import {
    classifyLiveSessions,
    desktopUpdates,
    formatDownloadProgress,
    formatLastChecked,
    isDesktopHost,
    ReleaseNotesView,
    UpdateSessionNotice,
    useWorkbench,
  } from '$core';

  const store = useWorkbench();
  const inDesktop = isDesktopHost();
  let confirmBusy = $state(false);
  let nowMs = $state(Date.now());

  $effect(() => {
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 30_000);
    return () => {
      clearInterval(timer);
    };
  });

  const displayVersion = $derived(desktopUpdates.currentVersion || store.version || '0.1.0');
  const availableVersion = $derived(desktopUpdates.availableVersion);
  const liveBreakdown = $derived(classifyLiveSessions(store.liveSessions));
  const lastChecked = $derived(formatLastChecked(desktopUpdates.lastCheckedAt, nowMs));
  const progressLabel = $derived(formatDownloadProgress(desktopUpdates.downloadedBytes, desktopUpdates.totalBytes));
  const checking = $derived(desktopUpdates.status === 'checking');

  const statusDesc = $derived.by(() => {
    const suffix = lastChecked === null ? '' : ` Checked ${lastChecked}.`;
    if (desktopUpdates.status === 'ready' && availableVersion !== null) {
      return `ELIV v${availableVersion} is downloaded and ready to install.`;
    }
    if (desktopUpdates.status === 'downloading' && availableVersion !== null) {
      return `Downloading and verifying ELIV v${availableVersion}…`;
    }
    if (desktopUpdates.status === 'available' && availableVersion !== null) {
      return `ELIV v${availableVersion} is available to download.`;
    }
    if (desktopUpdates.status === 'applying') {
      return 'Stopping local daemon and launching installer…';
    }
    if (desktopUpdates.status === 'up_to_date') {
      return `You are running the latest release.${suffix}`;
    }
    if (desktopUpdates.status === 'unconfigured') {
      return 'This build has no updater signing key configured.';
    }
    return `Checks run on startup and every 6 hours.${suffix}`;
  });

  const showDetails = $derived(
    desktopUpdates.status === 'downloading' || desktopUpdates.error !== null || desktopUpdates.hasUpdate,
  );

  function checkNow(): void {
    void desktopUpdates.check(false, store.termPrefs.autoDownloadUpdates);
  }

  function onToggleAutoDownload(enabled: boolean): void {
    store.termPrefs.setAutoDownloadUpdates(enabled);
    if (enabled && desktopUpdates.status === 'available') {
      void desktopUpdates.download(false);
    }
  }

  function requestApply(): void {
    if (liveBreakdown.busy.length > 0) {
      confirmBusy = true;
    } else {
      void desktopUpdates.apply();
    }
  }

  function confirmAndApply(): void {
    confirmBusy = false;
    void desktopUpdates.apply();
  }
</script>

{#if inDesktop}
  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Updates</h2>
        <p class="eliv-set-card-desc">Signed releases from GitHub Releases. Active terminals are never stopped automatically.</p>
      </div>
      <Tag face="mono">v{displayVersion}</Tag>
    </header>

    <div class="eliv-set-card-body">
      <Rows>
        <Row title="Desktop application" desc={statusDesc}>
          {#snippet control()}
            <div class="eliv-set-inline">
              {#if desktopUpdates.status === 'ready' && availableVersion !== null}
                <Status tone="ok">Ready · v{availableVersion}</Status>
                <Button variant="primary" size="sm" onclick={requestApply}>Restart to update</Button>
              {:else if desktopUpdates.status === 'applying'}
                <Button variant="primary" size="sm" busy>Restarting…</Button>
              {:else if desktopUpdates.status === 'downloading'}
                <Button variant="secondary" size="sm" busy>Downloading…</Button>
              {:else if desktopUpdates.status === 'available' && availableVersion !== null}
                <Status tone="info">v{availableVersion}</Status>
                <Button variant="primary" size="sm" onclick={() => void desktopUpdates.download(false)}>
                  Download
                </Button>
              {:else if desktopUpdates.status === 'up_to_date'}
                <Status tone="ok">Up to date</Status>
                <Button variant="secondary" size="sm" busy={checking} onclick={checkNow}>Check again</Button>
              {:else}
                <Button variant="secondary" size="sm" busy={checking} onclick={checkNow}>
                  {checking ? 'Checking…' : 'Check for updates'}
                </Button>
              {/if}
            </div>
          {/snippet}
        </Row>

        <Row
          title="Download updates automatically"
          desc="Verify signed releases in the background so restarting is instant."
        >
          {#snippet control()}
            <Switch
              checked={store.termPrefs.autoDownloadUpdates}
              label="Download updates automatically"
              onchange={onToggleAutoDownload}
            />
          {/snippet}
        </Row>
      </Rows>
    </div>

    {#if showDetails}
      <div class="eliv-set-card-stack">
        {#if desktopUpdates.status === 'downloading'}
          <div class="eliv-set-upd-progress">
            <Progress value={desktopUpdates.progressRatio} label="Downloading update" />
            <div class="eliv-set-upd-progress-meta">
              <span>Downloading & verifying Ed25519 signature…</span>
              <span class="eliv-set-upd-progress-bytes">{progressLabel}</span>
            </div>
          </div>
        {/if}

        {#if desktopUpdates.error !== null}
          <Notice tone="fail" title="Update error">{desktopUpdates.error}</Notice>
        {/if}

        {#if desktopUpdates.isReady}
          <UpdateSessionNotice breakdown={liveBreakdown} onselect={(id) => store.selectSession(id)} />
        {/if}

        {#if desktopUpdates.hasUpdate}
          <ReleaseNotesView
            version={availableVersion}
            date={desktopUpdates.releaseDate}
            notes={desktopUpdates.releaseNotes}
            releaseUrl={desktopUpdates.releaseUrl}
          />
        {/if}
      </div>
    {/if}
  </section>

  <Dialog bind:open={confirmBusy} title={`Restart to install ELIV v${availableVersion ?? ''}?`}>
    <UpdateSessionNotice breakdown={liveBreakdown} />
    {#snippet foot()}
      <Button variant="secondary" onclick={() => (confirmBusy = false)}>Cancel</Button>
      <Button variant="danger" onclick={confirmAndApply}>Stop & restart</Button>
    {/snippet}
  </Dialog>
{/if}
