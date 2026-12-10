<script lang="ts">
  import { untrack } from 'svelte';
  import { Button, Dialog, Field, Notice, Select, Switch } from 'veil-ui';
  import {
    defaultConfigDirHint,
    HarnessMark,
    isShorteningRetention,
    parseRetentionPreset,
    retentionPresetValue,
    type ProfilePublic,
    type UsageConfig,
  } from '$core';
  import { RETENTION_OPTIONS } from './usage-control.svelte';

  let {
    open = $bindable(false),
    profiles,
    profileBadges,
    config,
    saving,
    onSave,
  }: {
    open: boolean;
    profiles: readonly ProfilePublic[];
    profileBadges: ReadonlyMap<string, string>;
    config: UsageConfig | null;
    saving: boolean;
    onSave: (access: Readonly<Record<string, boolean>>, retentionDays: number | null) => void;
  } = $props();

  const eligible = $derived(profiles.filter((p) => p.harness !== 'shell' && p.supports_usage !== false));
  let draftAccess = $state<Readonly<Record<string, boolean>>>({});
  let draftRetention = $state('unlimited');
  let confirmPrune = $state(false);
  let wasOpen = false;

  const shorteningRetention = $derived(
    isShorteningRetention(config?.retention_days, parseRetentionPreset(draftRetention)),
  );

  $effect(() => {
    const isOpen = open;
    if (isOpen && !wasOpen) {
      untrack(() => {
        const next: Record<string, boolean> = {};
        for (const p of eligible) {
          next[p.name] = config?.external_log_access[p.name] === true;
        }
        draftAccess = next;
        draftRetention = retentionPresetValue(config?.retention_days);
        confirmPrune = false;
      });
    }
    wasOpen = isOpen;
  });

  $effect(() => {
    void draftRetention;
    confirmPrune = false;
  });

  function setAccess(name: string, allowed: boolean): void {
    draftAccess = { ...draftAccess, [name]: allowed };
  }

  function submit(): void {
    if (shorteningRetention && !confirmPrune) {
      confirmPrune = true;
      return;
    }
    onSave(draftAccess, parseRetentionPreset(draftRetention));
  }
</script>

<Dialog bind:open title="Usage access & retention">
  <div class="eliv-usg-dialog-stack">
    <p class="eliv-usg-muted">
      Select which profiles may scan external local CLI history directories (read-only). ELIV-managed sessions are always
      counted.
    </p>

    <div class="eliv-usg-optin-list">
      {#each eligible as profile (profile.name)}
        <div class="eliv-usg-optin-row">
          <div class="eliv-usg-optin-id">
            <HarnessMark harness={profile.harness} size="sm" badge={profileBadges.get(profile.name)} />
            <span class="eliv-usg-profile-name">{profile.label}</span>
            <span class="eliv-usg-mono eliv-usg-muted">{defaultConfigDirHint(profile)}</span>
          </div>
          <Switch
            checked={draftAccess[profile.name] === true}
            label={`Scan external local logs for ${profile.label}`}
            onchange={(checked) => setAccess(profile.name, checked)}
          />
        </div>
      {/each}
    </div>

    <Field
      label="History retention"
      hint="Persisted locally in usage.db so history survives Claude Code's 30-day log cleanup."
    >
      {#snippet children(wiring)}
        <Select bind:value={draftRetention} options={RETENTION_OPTIONS} {wiring} />
      {/snippet}
    </Field>

    {#if confirmPrune && shorteningRetention}
      <Notice tone="warn" title="Shorten history?">Older turns will be pruned permanently.</Notice>
    {/if}
  </div>

  {#snippet foot()}
    <Button variant="secondary" onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" busy={saving} onclick={submit}>
      {confirmPrune && shorteningRetention ? 'Confirm & prune' : 'Save'}
    </Button>
  {/snippet}
</Dialog>
