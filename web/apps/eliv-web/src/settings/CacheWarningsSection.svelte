<script lang="ts">
  import { Button, Checkbox, Row, Rows, useToaster } from 'veil-ui';
  import {
    HarnessMark,
    requestNotificationPermission,
    sendDesktopNotification,
    useWorkbench,
    type HarnessKind,
  } from '$core';
  import './cache-warnings.css';

  const store = useWorkbench();
  const toaster = useToaster();

  const HARNESS_META: readonly { readonly harness: HarnessKind; readonly label: string }[] = [
    { harness: 'claude', label: 'Claude' },
    { harness: 'codex', label: 'Codex' },
    { harness: 'agy', label: 'Antigravity' },
    { harness: 'pi', label: 'Pi' },
  ];

  const rows = $derived(
    HARNESS_META.map((meta) => {
      const profiles = store.profiles.filter((p) => p.harness === meta.harness);
      const hasProfileOverrides = profiles.some((p) => p.cache_warning !== undefined);
      const uiRule = store.cacheWarnings.uiRules[meta.harness];
      return {
        harness: meta.harness,
        label: meta.label,
        present: profiles.length > 0,
        hasProfileOverrides,
        warnMins: uiRule?.warn_after_mins ?? 0,
        expireMins: uiRule?.expire_after_mins ?? 60,
        notify: uiRule?.notify ?? true,
      };
    }).filter((row) => row.present),
  );

  function rowDesc(warnMins: number, expireMins: number, hasOverrides: boolean): string {
    const base =
      warnMins > 0
        ? `Warns at ${String(warnMins)}m idle, clears at ${String(expireMins)}m.`
        : 'Off for idle sessions.';
    return hasOverrides ? `${base} Some profiles override this.` : base;
  }

  function clampMinutes(raw: string): number {
    const parsed = Math.trunc(Number(raw));
    if (!Number.isFinite(parsed) || parsed < 0) return 0;
    return Math.min(1440, parsed);
  }

  function updateRule(harness: HarnessKind, warnMins: number, expireMins: number, notify: boolean): void {
    if (warnMins <= 0) {
      store.cacheWarnings.setHarnessRule(harness, null);
      return;
    }
    const nextExpire = Math.max(warnMins + 1, expireMins);
    store.cacheWarnings.setHarnessRule(harness, {
      warn_after_mins: warnMins,
      expire_after_mins: nextExpire,
      notify,
    });
    if (notify) void requestNotificationPermission();
  }

  async function testNotification(): Promise<void> {
    const ok = await sendDesktopNotification(
      'ELIV cache warning',
      'Desktop notifications are ready for expiring session caches.',
      undefined,
      true,
    );
    toaster.show(ok ? 'Sent test notification' : 'Notifications are blocked by the OS or browser');
  }
</script>

<section class="eliv-set-card">
  <header class="eliv-set-card-head">
    <div class="eliv-set-card-copy">
      <h2 class="eliv-set-card-title">Cache expiry warnings</h2>
      <p class="eliv-set-card-desc">
        Promote unsettled idle sessions to the top of the rail before their prompt cache expires (0 disables). Sessions
        left at a compaction are skipped.
      </p>
    </div>
    <Button variant="secondary" size="sm" onclick={() => void testNotification()}>Test notification</Button>
  </header>
  <div class="eliv-set-card-body">
    <Rows>
      {#each rows as row (row.harness)}
        <Row title={row.label} desc={rowDesc(row.warnMins, row.expireMins, row.hasProfileOverrides)}>
          {#snippet aside()}
            <HarnessMark harness={row.harness} size="md" />
          {/snippet}
          {#snippet control()}
            <div class="eliv-cw-controls">
              <label class="eliv-cw-field">
                <span class="eliv-cw-lbl">Warn</span>
                <input
                  class="eliv-cw-num"
                  type="number"
                  min="0"
                  max="1440"
                  value={row.warnMins}
                  aria-label={`${row.label} warn after minutes`}
                  onchange={(e) => {
                    const warn = clampMinutes(e.currentTarget.value);
                    const expire = warn > 0 && row.expireMins <= warn ? warn + 10 : row.expireMins;
                    updateRule(row.harness, warn, expire, row.notify);
                  }}
                />
                <span class="eliv-cw-unit">m</span>
              </label>
              <label class="eliv-cw-field">
                <span class="eliv-cw-lbl">Expires</span>
                <input
                  class="eliv-cw-num"
                  type="number"
                  min="1"
                  max="1440"
                  disabled={row.warnMins <= 0}
                  value={row.expireMins}
                  aria-label={`${row.label} cache expires after minutes`}
                  onchange={(e) => {
                    const expire = clampMinutes(e.currentTarget.value);
                    updateRule(row.harness, row.warnMins, expire, row.notify);
                  }}
                />
                <span class="eliv-cw-unit">m</span>
              </label>
              <Checkbox
                checked={row.notify}
                disabled={row.warnMins <= 0}
                onchange={(e) => {
                  const target = e.currentTarget as HTMLInputElement;
                  updateRule(row.harness, row.warnMins, row.expireMins, target.checked);
                }}
              >
                Notify
              </Checkbox>
            </div>
          {/snippet}
        </Row>
      {/each}
    </Rows>
  </div>
</section>
