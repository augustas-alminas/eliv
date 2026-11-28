<script lang="ts">
  import { Button, Dialog, Notice, Row, Rows, Status, Tag } from 'veil-ui';
  import { desktopUpdates, isDesktopHost, useWorkbench } from '$core';

  const store = useWorkbench();
  const inDesktop = isDesktopHost();
  let confirmInstall = $state(false);

  const liveCount = $derived(store.liveSessions.length);
  const busy = $derived(desktopUpdates.status === 'checking' || desktopUpdates.status === 'installing');
  const displayVersion = $derived(desktopUpdates.currentVersion || store.version || '0.1.0');

  function requestInstall(): void {
    if (liveCount > 0) {
      confirmInstall = true;
    } else {
      void desktopUpdates.install();
    }
  }

  function confirmAndInstall(): void {
    confirmInstall = false;
    void desktopUpdates.install();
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
        <Row
          title="Desktop application"
          desc={desktopUpdates.status === 'available' && desktopUpdates.availableVersion !== null
            ? `ELIV v${desktopUpdates.availableVersion} is ready to install.`
            : desktopUpdates.status === 'up_to_date'
              ? 'You are running the latest release.'
              : desktopUpdates.status === 'unconfigured'
                ? 'This build has no updater signing key configured.'
                : desktopUpdates.status === 'installing'
                  ? 'Downloading update and stopping local daemon…'
                  : 'Checks run in the background on startup and every 6 hours.'}
        >
          {#snippet control()}
            <div class="eliv-set-inline">
              {#if desktopUpdates.status === 'available' && desktopUpdates.availableVersion !== null}
                <Status tone="info">v{desktopUpdates.availableVersion}</Status>
                <Button variant="primary" size="sm" {busy} onclick={requestInstall}>Install & restart</Button>
              {:else if desktopUpdates.status === 'up_to_date'}
                <Status tone="ok">Up to date</Status>
                <Button variant="secondary" size="sm" {busy} onclick={() => void desktopUpdates.check(false)}>
                  Check again
                </Button>
              {:else}
                <Button variant="secondary" size="sm" {busy} onclick={() => void desktopUpdates.check(false)}>
                  {desktopUpdates.status === 'checking' ? 'Checking…' : 'Check for updates'}
                </Button>
              {/if}
            </div>
          {/snippet}
        </Row>
      </Rows>
    </div>

    {#if desktopUpdates.error !== null}
      <div class="eliv-set-card-pad">
        <Notice tone="fail" title="Update error">{desktopUpdates.error}</Notice>
      </div>
    {:else if desktopUpdates.hasUpdate && desktopUpdates.releaseNotes !== null && desktopUpdates.releaseNotes.trim() !== ''}
      <div class="eliv-set-card-pad">
        <pre class="eliv-set-preview">{desktopUpdates.releaseNotes.trim()}</pre>
      </div>
    {/if}
  </section>

  <Dialog bind:open={confirmInstall} title={`Install ELIV v${desktopUpdates.availableVersion ?? ''}?`}>
    {liveCount} live {liveCount === 1 ? 'session' : 'sessions'} will stop while ELIV restarts to apply the update.
    Transcripts stay saved and can be resumed afterward.
    {#snippet foot()}
      <Button variant="secondary" onclick={() => (confirmInstall = false)}>Cancel</Button>
      <Button variant="primary" onclick={confirmAndInstall}>Install & restart</Button>
    {/snippet}
  </Dialog>
{/if}
