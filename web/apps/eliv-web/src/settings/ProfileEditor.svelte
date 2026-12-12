<script lang="ts">
  import {
    Button,
    Checkbox,
    Dialog,
    Empty,
    Icon,
    Input,
    Notice,
    Row,
    Rows,
    Select,
    Spinner,
    Status,
    Tag,
    useToaster,
  } from 'veil-ui';
  import { HarnessMark, profilesSharingBinary, useWorkbench, type HarnessKind } from '$core';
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

  const configDirKey = $derived(CONFIG_DIR_ENV_KEY[ctrl.harness]);
  const dirConflicts = $derived(findConfigDirConflicts(store.profiles, ctrl.editingName, ctrl.harness, ctrl.configDir));
  const previewBadge = $derived(ctrl.badge === '' ? null : ctrl.badge);
  const canSubmit = $derived(!ctrl.saving && ctrl.label.trim() !== '' && ctrl.binary.trim() !== '');
  const showBatchWarning = $derived(ctrl.isPromptArgHarness && ctrl.binaryCheck?.is_batch_shim === true);
  const liveProfile = $derived(
    ctrl.editingName === null ? undefined : store.profiles.find((p) => p.name === ctrl.editingName),
  );
  const binaryUnchanged = $derived(ctrl.mode === 'edit' && ctrl.binary.trim() === ctrl.savedBinary.trim());
  const detectedVersion = $derived(
    binaryUnchanged ? (liveProfile?.version ?? ctrl.binaryCheck?.version) : ctrl.binaryCheck?.version,
  );
  const sharedBinaryPeers = $derived(
    liveProfile === undefined
      ? []
      : profilesSharingBinary(store.profiles, liveProfile)
          .filter((p) => p.name !== liveProfile.name)
          .map((p) => p.name),
  );
  const activeUpdate = $derived(
    liveProfile === undefined ? undefined : store.profileUpdates.runningForProfile(liveProfile),
  );
  const canUpdateBinary = $derived(
    ctrl.mode === 'edit' &&
      ctrl.editingName !== null &&
      ctrl.harness !== 'shell' &&
      binaryUnchanged &&
      (ctrl.binaryCheck?.available ?? liveProfile?.available ?? false),
  );
  const startingBinary = $derived(
    activeUpdate === undefined &&
      ctrl.editingName !== null &&
      store.profileUpdates.startingProfile === ctrl.editingName,
  );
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
            {#if sharedBinaryPeers.length > 0}· shares binary with {sharedBinaryPeers.join(', ')}{/if}
          </p>
        </div>
      </div>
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
                placeholder="e.g. Claude API"
              />
            </div>
          {/snippet}
        </Row>

        <Row
          title="Profile ID"
          desc={ctrl.mode === 'create'
            ? 'Used by `eliv delegate --to <id>` and sessions. Fixed after creation.'
            : 'Used by CLI commands and sessions.'}
        >
          {#snippet control()}
            {#if ctrl.mode === 'create'}
              <div class="eliv-prof-field">
                <Input
                  bind:value={() => ctrl.name, (v) => ctrl.onIdInput(v)}
                  label="Profile ID"
                  placeholder="claude-api"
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
                />
              </div>
            </div>
          {/snippet}
        </Row>

        <Row
          title={detectedVersion === undefined ? 'Binary' : `Binary · v${detectedVersion}`}
          desc={ctrl.binaryCheck?.resolved_path ??
            liveProfile?.resolved_path ??
            'Command name on PATH or full path to the official CLI.'}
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
                />
              </div>
              {#if canUpdateBinary && ctrl.editingName !== null}
                {@const targetName = ctrl.editingName}
                <Button
                  variant="secondary"
                  size="sm"
                  busy={startingBinary}
                  onclick={() => void ctrl.runProfileUpdate(store, targetName, toaster)}
                >
                  {#if activeUpdate !== undefined}
                    <Spinner size="xs" tone="info" />View update…
                  {:else}
                    Check for updates
                  {/if}
                </Button>
              {/if}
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
            desc={`Optional ${configDirKey} path for a separate config, API-key setup, and transcript store.`}
          >
            {#snippet control()}
              <div class="eliv-prof-field">
                <Input
                  bind:value={ctrl.configDir}
                  label="Config directory"
                  placeholder={CONFIG_DIR_PLACEHOLDER[ctrl.harness] ?? 'Default'}
                  mono
                />
              </div>
            {/snippet}
            {#snippet body()}
              {#if ctrl.harness === 'claude' || ctrl.harness === 'codex' || ctrl.harness === 'agy'}
                <p class="eliv-prof-warn">
                  {ctrl.harness === 'claude'
                    ? 'Running multiple consumer Claude accounts on the same machine is not recommended. Use extra profiles for ANTHROPIC_API_KEY setups or model/flag presets.'
                    : ctrl.harness === 'codex'
                      ? 'Running multiple consumer ChatGPT accounts on the same machine is not recommended. Use extra profiles for OPENAI_API_KEY setups or model/flag presets.'
                      : 'Running multiple consumer Antigravity accounts on the same machine is not recommended. Use extra profiles for model/flag presets or alternate binaries.'}
                </p>
              {/if}
              {#if dirConflicts.length > 0}
                <p class="eliv-prof-warn">
                  Shares {ctrl.configDir.trim() === '' ? 'the default config directory' : ctrl.configDir.trim()} with
                  {dirConflicts.join(', ')} (fine for flag/model presets; set a distinct folder to keep config and
                  transcripts separate).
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
              : ctrl.harness === 'codex'
                ? 'Opt in for an API-key profile. Review the ELIV hooks in Codex to receive follow-ups and report replies.'
                : 'Let other sessions target this profile with `eliv delegate`.'}
          >
            {#snippet control()}
              <Checkbox
                checked={ctrl.allowDelegation}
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
      <ProfileAdvancedFields {ctrl} />
    {/if}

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
  </section>

  {#if ctrl.mode === 'edit'}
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
