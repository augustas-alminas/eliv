<script lang="ts">
  import { Checkbox, Input, Row, Rows, Select, useToaster } from 'veil-ui';
  import { firstShimUnsafeChar, useWorkbench } from '$core';
  import ArgListEditor from './ArgListEditor.svelte';
  import EnvVarsEditor from './EnvVarsEditor.svelte';
  import { CONFIG_DIR_ENV_KEY, EFFORT_SELECT_OPTIONS, type ProfilesControl } from './profiles-control.svelte';

  let { ctrl }: { ctrl: ProfilesControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const hasModelControls = $derived(ctrl.harness !== 'shell');
  const hasEffort = $derived(ctrl.harness === 'claude' || ctrl.harness === 'codex' || ctrl.harness === 'agy');
  const configDirKey = $derived(CONFIG_DIR_ENV_KEY[ctrl.harness]);
  const isBatchShim = $derived(ctrl.binaryCheck?.is_batch_shim === true);

  function clampMins(raw: string): number {
    const n = Math.trunc(Number(raw));
    return Number.isFinite(n) && n >= 0 ? Math.min(1440, n) : 0;
  }

  function shimWarningFor(args: readonly string[]): string | null {
    if (!isBatchShim) return null;
    const ch = firstShimUnsafeChar(args);
    if (ch === null) return null;
    return `This profile's binary resolves to a .cmd/.bat shim and will reject arguments containing "${ch}". Point Binary at the executable directly or remove the character.`;
  }

  async function pickFolder(): Promise<string | null> {
    try {
      const res = await store.api.pickFolder();
      return res.path;
    } catch {
      toaster.show('Folder picker unavailable');
      return null;
    }
  }
</script>

<div class="eliv-prof-adv-body">
  <Rows>
    {#if hasModelControls}
      <Row title="Default model" desc="Optional model ID passed when no model is picked in New session.">
        {#snippet control()}
          <div class="eliv-prof-field">
            <Input bind:value={ctrl.model} label="Default model" placeholder="Harness default" mono />
          </div>
        {/snippet}
      </Row>
      <Row title="Extra model presets" desc="Comma-separated model IDs added to the New session picker.">
        {#snippet control()}
          <div class="eliv-prof-field">
            <Input bind:value={ctrl.modelsText} label="Extra model presets" placeholder="opus, sonnet, haiku" mono />
          </div>
        {/snippet}
      </Row>
    {/if}

    {#if hasEffort}
      <Row title="Default reasoning effort">
        {#snippet control()}
          <Select
            label="Default reasoning effort"
            value={ctrl.effort}
            options={EFFORT_SELECT_OPTIONS}
            fit
            onchange={(v) => (ctrl.effort = v)}
          />
        {/snippet}
      </Row>
    {/if}

    <Row title="Interactive args" desc="Extra CLI flags passed on interactive launches.">
      {#snippet body()}
        <div class="eliv-prof-field-body">
          <ArgListEditor
            args={ctrl.interactiveArgs}
            onchange={(next) => (ctrl.interactiveArgs = next)}
            label="Interactive arguments"
            placeholder="e.g. --verbose"
            shimWarning={shimWarningFor(ctrl.interactiveArgs)}
            onPickFolder={pickFolder}
          />
        </div>
      {/snippet}
    </Row>

    {#if ctrl.supportsDelegation}
      <Row title="Delegation args" desc="Extra CLI flags passed when spawning a delegated child.">
        {#snippet body()}
          <div class="eliv-prof-field-body">
            <ArgListEditor
              args={ctrl.delegateArgs}
              onchange={(next) => (ctrl.delegateArgs = next)}
              label="Delegation arguments"
              placeholder="e.g. --permission-mode acceptEdits"
              shimWarning={shimWarningFor(ctrl.delegateArgs)}
              onPickFolder={pickFolder}
            />
          </div>
        {/snippet}
      </Row>
    {/if}

    <Row
      title="Extra environment"
      desc="Applied to sessions using this profile. Prefer OS environment variables for API keys and secrets."
    >
      {#snippet body()}
        <div class="eliv-prof-field-body">
          <EnvVarsEditor
            env={ctrl.env}
            onchange={(next) => (ctrl.env = next)}
            excludeKey={configDirKey}
            keyPlaceholder="KEY (or paste KEY=value)"
            valuePlaceholder="value"
          />
        </div>
      {/snippet}
    </Row>

    {#if hasModelControls}
      <Row
        title="Cache warning override"
        desc="Per-profile idle prompt-cache warning (0 inherits harness default)."
      >
        {#snippet control()}
          <div class="eliv-cw-controls">
            <label class="eliv-cw-field">
              <span class="eliv-cw-lbl">Warn</span>
              <input
                class="eliv-cw-num"
                type="number"
                min="0"
                max="1440"
                value={ctrl.cacheWarnMins}
                aria-label="Warn after minutes"
                onchange={(e) => {
                  const warn = clampMins(e.currentTarget.value);
                  ctrl.cacheWarnMins = warn;
                  if (warn > 0 && ctrl.cacheExpireMins <= warn) ctrl.cacheExpireMins = Math.min(1440, warn + 10);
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
                disabled={ctrl.cacheWarnMins <= 0}
                value={ctrl.cacheExpireMins}
                aria-label="Cache expires after minutes"
                onchange={(e) => (ctrl.cacheExpireMins = clampMins(e.currentTarget.value))}
              />
              <span class="eliv-cw-unit">m</span>
            </label>
            <Checkbox
              checked={ctrl.cacheNotify}
              disabled={ctrl.cacheWarnMins <= 0}
              onchange={(e) => (ctrl.cacheNotify = (e.currentTarget as HTMLInputElement).checked)}
            >
              Notify
            </Checkbox>
          </div>
        {/snippet}
      </Row>
    {/if}
  </Rows>
</div>
