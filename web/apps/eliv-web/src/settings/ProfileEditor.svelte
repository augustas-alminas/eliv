<script lang="ts">
  import { Button, Checkbox, Dialog, Empty, Icon, Input, Notice, Row, Rows, Select, Status, Tag, useToaster } from 'veil-ui';
  import { HarnessMark, useWorkbench, type HarnessKind } from '$core';
  import ProfileAdvancedFields from './ProfileAdvancedFields.svelte';
  import {
    CONFIG_DIR_ENV_KEY,
    CONFIG_DIR_PLACEHOLDER,
    findConfigDirConflicts,
    HARNESS_LABEL,
    HARNESS_OPTIONS,
    type ProfilesControl,
  } from './profiles-control.svelte';

  let { ctrl }: { ctrl: ProfilesControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const locked = $derived(ctrl.isLocked);
  const configDirKey = $derived(CONFIG_DIR_ENV_KEY[ctrl.harness]);
  const dirConflicts = $derived(findConfigDirConflicts(store.profiles, ctrl.editingName, ctrl.harness, ctrl.configDir));
  const previewBadge = $derived(ctrl.badge === '' ? null : ctrl.badge);
  const canSubmit = $derived(!locked && !ctrl.saving && ctrl.label.trim() !== '' && ctrl.binary.trim() !== '');
  const showBatchWarning = $derived(ctrl.isPromptArgHarness && ctrl.binaryCheck?.is_batch_shim === true);
</script>

<button class="eliv-proj-back" type="button" onclick={() => ctrl.backToList(store)}>
  <Icon name="arrow-left" />Profiles
</button>

{#if ctrl.loadingProfile}
  <section class="eliv-set-card">
    <div class="eliv-set-card-pad">
      <Empty icon="sliders" title="Loading profile…" compact />
    </div>
  </section>
{:else}
  {#if ctrl.error !== null}
    <Notice tone="fail" title="Profile error">{ctrl.error}</Notice>
  {/if}

  {#if locked}
    <Notice tone="info" title="Set in config.toml">
      This profile is defined under <code>[profiles.{ctrl.name}]</code> in config.toml. Edit config.toml and restart
      ELIV to change or remove it.
    </Notice>
  {/if}

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-prof-head-lead">
        <span class="eliv-prof-preview-box" aria-hidden="true">
          <HarnessMark harness={ctrl.harness} size="lg" badge={previewBadge} />
        </span>
        <div class="eliv-set-card-copy">
          <h2 class="eliv-set-card-title">
            {ctrl.mode === 'create' ? 'New profile' : ctrl.label || ctrl.name}
          </h2>
          <p class="eliv-set-card-desc">
            {HARNESS_LABEL[ctrl.harness]}
            {#if ctrl.name.trim() !== ''}· <code>{ctrl.name.trim()}</code>{/if}
          </p>
        </div>
      </div>
      {#if locked}
        <span class="eliv-proj-locked"><Icon name="lock" />Set in config.toml</span>
      {/if}
    </header>

    <div class="eliv-set-card-body">
      <Rows>
        <Row title="Harness" desc="Built-in CLI integration ELIV drives.">
          {#snippet control()}
            {#if ctrl.mode === 'create'}
              <Select
                label="Harness"
                value={ctrl.harness}
                options={HARNESS_OPTIONS}
                fit
                onchange={(v) => ctrl.setHarness(store, v as HarnessKind)}
              />
            {:else}
              <span class="eliv-set-inline">
                <HarnessMark harness={ctrl.harness} size="sm" />
                <span class="eliv-prof-static">{HARNESS_LABEL[ctrl.harness]}</span>
              </span>
            {/if}
          {/snippet}
        </Row>

        <Row title="Label" desc="Friendly name shown in menus and settings.">
          {#snippet control()}
            <div class="eliv-prof-field">
              <Input
                bind:value={() => ctrl.label, (v) => ctrl.onLabelInput(v)}
                label="Profile label"
                placeholder="e.g. Claude Alt"
                disabled={locked}
              />
            </div>
          {/snippet}
        </Row>

        <Row
          title="Profile ID"
          desc={ctrl.mode === 'create'
            ? 'Used by `eliv delegate --to <id>` and config.toml. Fixed after creation.'
            : 'Used by CLI commands and sessions.'}
        >
          {#snippet control()}
            {#if ctrl.mode === 'create'}
              <div class="eliv-prof-field">
                <Input
                  bind:value={() => ctrl.name, (v) => ctrl.onIdInput(v)}
                  label="Profile ID"
                  placeholder="claude-alt"
                  mono
                />
              </div>
            {:else}
              <Tag face="mono">{ctrl.name}</Tag>
            {/if}
          {/snippet}
        </Row>

        <Row
          title="Icon badge"
          desc="Optional 1–2 letters or digits shown on the icon corner (blank auto-numbers duplicates)."
        >
          {#snippet control()}
            <div class="eliv-set-inline">
              <span class="eliv-prof-badge-preview" aria-hidden="true">
                <HarnessMark harness={ctrl.harness} size="md" badge={previewBadge} />
              </span>
              <div class="eliv-prof-badge-field">
                <Input
                  bind:value={() => ctrl.badge, (v) => ctrl.onBadgeInput(v)}
                  label="Icon badge"
                  placeholder="B"
                  mono
                  disabled={locked}
                />
              </div>
            </div>
          {/snippet}
        </Row>

        <Row
          title="Binary"
          desc={ctrl.binaryCheck?.resolved_path ?? 'Command name on PATH or full path to the official CLI.'}
        >
          {#snippet control()}
            <div class="eliv-set-inline">
              {#if ctrl.binaryCheck !== null}
                <Status tone={ctrl.binaryCheck.available ? 'ok' : 'neutral'}>
                  {ctrl.binaryCheck.available ? 'Ready' : 'Missing'}
                </Status>
              {/if}
              <div class="eliv-prof-field">
                <Input
                  bind:value={
                    () => ctrl.binary,
                    (v) => {
                      ctrl.binary = v;
                      ctrl.scheduleBinaryCheck(store);
                    }
                  }
                  label="CLI binary"
                  placeholder={ctrl.harness}
                  mono
                  disabled={locked}
                />
              </div>
            </div>
          {/snippet}
          {#snippet body()}
            {#if showBatchWarning}
              <p class="eliv-prof-warn">
                Resolves to a .cmd/.bat shim, which cannot receive prompts safely. Point Binary at the executable
                directly (e.g. claude.exe).
              </p>
            {/if}
          {/snippet}
        </Row>

        {#if configDirKey !== undefined}
          <Row
            title="Config directory"
            desc={`Optional ${configDirKey} path to isolate a second account's login and transcripts.`}
          >
            {#snippet control()}
              <div class="eliv-prof-field">
                <Input
                  bind:value={ctrl.configDir}
                  label="Config directory"
                  placeholder={CONFIG_DIR_PLACEHOLDER[ctrl.harness] ?? 'Default'}
                  mono
                  disabled={locked}
                />
              </div>
            {/snippet}
            {#snippet body()}
              {#if dirConflicts.length > 0}
                <p class="eliv-prof-warn">
                  Shares {ctrl.configDir.trim() === '' ? 'the default config directory' : ctrl.configDir.trim()} with
                  {dirConflicts.join(', ')}. Set a distinct folder to isolate accounts.
                </p>
              {/if}
            {/snippet}
          </Row>
        {/if}

        {#if ctrl.supportsDelegation}
          <Row
            title="Allow delegation"
            desc={ctrl.harness === 'claude'
              ? 'Opt in to let other sessions delegate tasks here (recommended with an ANTHROPIC_API_KEY profile).'
              : 'Let other sessions target this profile with `eliv delegate`.'}
          >
            {#snippet control()}
              <Checkbox
                checked={ctrl.allowDelegation}
                disabled={locked}
                onchange={(e) => (ctrl.allowDelegation = (e.currentTarget as HTMLInputElement).checked)}
              >
                Enabled
              </Checkbox>
            {/snippet}
          </Row>
        {/if}
      </Rows>
    </div>

    <div class="eliv-prof-adv-bar">
      <button
        type="button"
        class="eliv-prof-adv-toggle"
        aria-expanded={ctrl.advancedOpen}
        onclick={() => (ctrl.advancedOpen = !ctrl.advancedOpen)}
      >
        <Icon name={ctrl.advancedOpen ? 'chevron-down' : 'chevron-right'} />
        Advanced options
        <span class="eliv-prof-adv-hint">models, args, env, cache warning</span>
      </button>
    </div>

    {#if ctrl.advancedOpen}
      <ProfileAdvancedFields {ctrl} {locked} />
    {/if}

    {#if !locked}
      <footer class="eliv-prof-foot">
        <Button variant="ghost" size="sm" onclick={() => ctrl.backToList(store)}>Cancel</Button>
        <Button
          variant="primary"
          size="sm"
          disabled={!canSubmit}
          busy={ctrl.saving}
          onclick={() => void ctrl.save(store, toaster)}
        >
          {ctrl.mode === 'create' ? 'Create profile' : 'Save changes'}
        </Button>
      </footer>
    {/if}
  </section>

  {#if ctrl.mode === 'edit' && !locked}
    <section class="eliv-set-card">
      <header class="eliv-set-card-head">
        <div class="eliv-set-card-copy">
          <h2 class="eliv-set-card-title">Delete profile</h2>
          <p class="eliv-set-card-desc">
            Past sessions and transcripts stay readable. Stop any running sessions using this profile first.
          </p>
        </div>
        <Button variant="danger" size="sm" onclick={() => (ctrl.confirmDelete = true)}>Delete…</Button>
      </header>
    </section>

    <Dialog bind:open={ctrl.confirmDelete} title={`Delete ${ctrl.label || ctrl.name}?`}>
      Historical sessions and transcripts remain intact, and any project using this profile as its default will be
      cleared.
      {#snippet foot()}
        <Button variant="secondary" onclick={() => (ctrl.confirmDelete = false)}>Cancel</Button>
        <Button variant="danger" busy={ctrl.deleting} onclick={() => void ctrl.remove(store, toaster)}>Delete</Button>
      {/snippet}
    </Dialog>
  {/if}
{/if}
