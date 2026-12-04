<script lang="ts">
  import { Button, Dialog, Empty, Icon, Input, Row, Rows, Select, Status, Tag, Time, useToaster, type SelectOption } from 'veil-ui';
  import { hasCachedUiToken, useWorkbench, type ApiBackendKind } from '$core';
  import { ApiSecretsControl } from './api-secrets-control.svelte';

  const BACKEND_KINDS: readonly SelectOption[] = [
    { value: 'openai_compatible', label: 'OpenAI-compatible (Spark / vLLM / llama.cpp)' },
    { value: 'anthropic_messages', label: 'Anthropic Messages API' },
    { value: 'gemini_interactions', label: 'Gemini Interactions API' },
  ];

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new ApiSecretsControl();

  $effect(() => {
    void ctrl.load(store);
  });

  const secretRefOptions = $derived<readonly SelectOption[]>([
    { value: '', label: 'None (local / unauthenticated)' },
    ...store.workflows.secrets.map((s) => ({ value: `{{secret.${s.name}}}`, label: `{{secret.${s.name}}}` })),
  ]);

  function kindLabel(kind: ApiBackendKind): string {
    if (kind === 'anthropic_messages') return 'Anthropic API';
    if (kind === 'gemini_interactions') return 'Gemini API';
    return 'OpenAI-compatible';
  }
</script>

{#if ctrl.creating || ctrl.editingId !== null}
  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <Button variant="ghost" size="sm" icon="arrow-left" onclick={() => ctrl.cancelEdit()}>Back</Button>
        <h2 class="eliv-set-card-title">{ctrl.creating ? 'Add API backend' : `Edit ${ctrl.name}`}</h2>
      </div>
      {#if !ctrl.creating && ctrl.editingId !== null}
        <Button variant="ghost" size="sm" icon="trash" onclick={() => void ctrl.deleteBackend(store, ctrl.editingId ?? '', toaster)}>
          Delete
        </Button>
      {/if}
    </header>
    <div class="eliv-set-card-pad" style:display="flex" style:flex-direction="column" style:gap="12px">
      <Input label="Backend name" bind:value={ctrl.name} placeholder="e.g. spark-local, anthropic" />
      <Select
        label="Protocol"
        value={ctrl.kind}
        options={BACKEND_KINDS}
        onchange={(v) => {
          if (v === 'openai_compatible' || v === 'anthropic_messages' || v === 'gemini_interactions') ctrl.kind = v;
        }}
      />
      <Input label="Base URL (optional for cloud)" bind:value={ctrl.baseUrl} mono placeholder="http://spark.local:8000" />
      <Select
        label="Credential reference"
        value={ctrl.secretRef}
        options={secretRefOptions}
        onchange={(v) => (ctrl.secretRef = v)}
      />
      <Input label="Default model" bind:value={ctrl.defaultModel} mono placeholder="e.g. qwen3-coder-32b" />
      <Input label="Additional models (comma-separated)" bind:value={ctrl.modelsCsv} mono placeholder="model-a, model-b" />
      <div class="eliv-set-inline">
        <Input label="Max concurrent (0 = unlimited)" bind:value={ctrl.maxConcurrent} mono />
        <Input label="Daily spend cap cents (blank = none)" bind:value={ctrl.dailySpendCap} mono />
      </div>
      <div class="eliv-set-inline" style:justify-content="flex-end">
        <Button variant="secondary" onclick={() => ctrl.cancelEdit()}>Cancel</Button>
        <Button variant="primary" disabled={ctrl.saving} onclick={() => void ctrl.saveBackend(store, toaster)}>
          {ctrl.saving ? 'Saving…' : 'Save backend'}
        </Button>
      </div>
    </div>
  </section>
{:else}
  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">API Backends</h2>
        <p class="eliv-set-card-desc">Official paid APIs and local OpenAI-compatible inference servers for workflow agents.</p>
      </div>
      <Button variant="primary" size="sm" icon="plus" onclick={() => ctrl.startCreate()}>Add backend</Button>
    </header>
    {#if store.workflows.backends.length === 0}
      <div class="eliv-set-card-pad">
        <Empty icon="server" title="No API backends configured" compact>
          Add a local Spark/vLLM endpoint, Anthropic Messages, or Gemini Interactions backend.
        </Empty>
      </div>
    {:else}
      <ul class="eliv-proj-list">
        {#each store.workflows.backends as backend (backend.id)}
          <li class="eliv-proj-list-row">
            <button type="button" class="eliv-proj-item" onclick={() => ctrl.openEdit(backend)}>
              <span class="eliv-proj-item-main">
                <span class="eliv-proj-item-top">
                  <span class="eliv-proj-item-name">{backend.name}</span>
                  <Tag face="mono">{kindLabel(backend.kind)}</Tag>
                  {#if backend.default_model !== null}<Tag face="mono">{backend.default_model}</Tag>{/if}
                </span>
                <span class="eliv-prof-row-sub">
                  {backend.base_url ?? 'Official endpoint'} · max {backend.max_concurrent === 0 ? 'unlimited' : String(backend.max_concurrent)} concurrent
                  {backend.secret_ref === null ? '' : ` · ${backend.secret_ref}`}
                </span>
              </span>
              <span class="eliv-proj-item-end">
                <span class="eliv-proj-item-chev" aria-hidden="true"><Icon name="chevron-right" /></span>
              </span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Named Secrets</h2>
        <p class="eliv-set-card-desc">Stored in your OS credential manager; write-only from UI, referenced via {'{{secret.NAME}}'}.</p>
      </div>
      <Button variant="secondary" size="sm" icon="key" onclick={() => ctrl.openAddSecret()}>Add secret</Button>
    </header>
    <div class="eliv-set-card-body">
      {#if store.workflows.secrets.length === 0}
        <div class="eliv-set-card-pad">
          <Empty icon="lock" title="No secrets stored" compact>
            Add API keys here so workflow definitions never contain raw credentials.
          </Empty>
        </div>
      {:else}
        <Rows>
          {#each store.workflows.secrets as secret (secret.name)}
            <Row title={`{{secret.${secret.name}}}`} desc="Stored in OS keyring (value never readable by UI or agents)">
              {#snippet control()}
                <div class="eliv-set-inline">
                  <Time value={secret.updated_at} mode="relative" />
                  <Button variant="ghost" size="sm" onclick={() => ctrl.openAddSecret(secret.name)}>Rotate</Button>
                  <Button variant="ghost" size="sm" icon="trash" label={`Delete ${secret.name}`} onclick={() => void ctrl.deleteSecret(store, secret.name, toaster)} />
                </div>
              {/snippet}
            </Row>
          {/each}
        </Rows>
      {/if}
    </div>
  </section>

  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Security &amp; Integrations</h2>
      </div>
    </header>
    <div class="eliv-set-card-body">
      <Rows>
        <Row title="GitHub CLI (gh)" desc="Reuses local gh login for PR triggers and actions.">
          {#snippet control()}
            <Status tone={store.workflows.status.gh_status === 'ready' ? 'ok' : 'neutral'}>
              {store.workflows.status.gh_status}
            </Status>
          {/snippet}
        </Row>
        <Row title="UI capability token" desc="Protects secret, template, and approval mutations from local processes.">
          {#snippet control()}
            <Status tone={hasCachedUiToken() ? 'ok' : 'warn'}>
              {hasCachedUiToken() ? 'Authorized' : 'Open via desktop or #ui_token URL'}
            </Status>
          {/snippet}
        </Row>
      </Rows>
    </div>
  </section>
{/if}

<Dialog bind:open={ctrl.secretDialogOpen} title="Store secret in OS keyring">
  <div style:display="flex" style:flex-direction="column" style:gap="12px">
    <Input label="Secret name (letters, digits, _)" bind:value={ctrl.secretName} mono placeholder="ANTHROPIC_API_KEY" />
    <Input label="Secret value (write-only)" bind:value={ctrl.secretValue} type="password" placeholder="Paste key…" />
  </div>
  {#snippet foot()}
    <Button variant="secondary" onclick={() => (ctrl.secretDialogOpen = false)}>Cancel</Button>
    <Button variant="primary" disabled={ctrl.savingSecret} onclick={() => void ctrl.saveSecret(store, toaster)}>
      Save secret
    </Button>
  {/snippet}
</Dialog>
