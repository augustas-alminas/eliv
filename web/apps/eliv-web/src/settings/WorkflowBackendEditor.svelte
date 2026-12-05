<script lang="ts">
  import {
    Button,
    Icon,
    Input,
    Notice,
    NumberInput,
    Row,
    Rows,
    Select,
    Switch,
    Tag,
    useToaster,
    type SelectOption,
  } from 'veil-ui';
  import { useWorkbench, type ProviderFieldSpec } from '$core';
  import type { WorkflowsSettingsControl } from './workflows-settings-control.svelte';

  let { ctrl }: { ctrl: WorkflowsSettingsControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const provider = $derived(ctrl.activeProvider(store));
  const protocolOptions = $derived(ctrl.editorProviderOptions(store));
  const extraFields = $derived(provider?.extra_fields ?? []);
  const secretRefOptions = $derived<readonly SelectOption[]>([
    {
      value: '',
      label: provider?.requires_api_key ? 'Select a stored secret…' : 'None (local / unauthenticated)',
    },
    ...store.workflows.secrets.map((s) => ({ value: `{{secret.${s.name}}}`, label: `{{secret.${s.name}}}` })),
  ]);
  const canSave = $derived(!ctrl.saving && ctrl.name.trim() !== '');

  const baseUrlDesc = $derived.by(() => {
    if (provider === null) return 'Endpoint URL for this API provider.';
    if (provider.requires_base_url) return 'Required endpoint URL for this provider.';
    return provider.default_base_url !== undefined && provider.default_base_url !== null
      ? `Optional override — leave blank for ${provider.default_base_url}.`
      : 'Optional endpoint override.';
  });

  function fieldBool(field: ProviderFieldSpec): boolean {
    const val = ctrl.providerConfig[field.id];
    if (typeof val === 'boolean') return val;
    return typeof field.default === 'boolean' ? field.default : false;
  }

  function fieldNumber(field: ProviderFieldSpec): number {
    const val = ctrl.providerConfig[field.id];
    if (typeof val === 'number' && Number.isFinite(val)) return val;
    return typeof field.default === 'number' ? field.default : 0;
  }

  function fieldString(field: ProviderFieldSpec): string {
    const val = ctrl.providerConfig[field.id];
    if (typeof val === 'string') return val;
    return typeof field.default === 'string' ? field.default : '';
  }

  function fieldOptions(field: ProviderFieldSpec): readonly SelectOption[] {
    return (field.options ?? []).map((o) => ({ value: o.value, label: o.label }));
  }
</script>

<button class="eliv-proj-back" type="button" onclick={() => ctrl.cancelEdit()}>
  <Icon name="arrow-left" />API Backends
</button>

<section class="eliv-set-card">
  <header class="eliv-set-card-head">
    <div class="eliv-set-card-copy">
      <h2 class="eliv-set-card-title">{ctrl.creating ? 'Add API backend' : ctrl.name || 'Edit API backend'}</h2>
      <p class="eliv-set-card-desc">
        {provider?.description ?? 'Connect an official paid API or local OpenAI-compatible inference server.'}
      </p>
    </div>
    {#if provider !== null}
      <div class="eliv-set-inline">
        {#if provider.capabilities.managed_async}<Tag face="ui">Managed async</Tag>{/if}
        {#if provider.capabilities.vision}<Tag face="ui">Vision</Tag>{/if}
        {#if provider.capabilities.tool_calling}<Tag face="ui">Tools</Tag>{/if}
        {#if provider.capabilities.prompt_caching}<Tag face="ui">Prompt caching</Tag>{/if}
      </div>
    {/if}
  </header>

  <div class="eliv-set-card-body">
    {#if provider?.cost_notice !== undefined && provider.cost_notice !== null}
      <Notice
        tone={provider.cost_notice.active_session_hour_usd > 0 ? 'warn' : 'info'}
        title="Managed session billing"
      >
        {provider.cost_notice.summary}
      </Notice>
    {/if}
    <Rows>
      <Row title="Name" desc="Referenced by API agent nodes in workflow definitions.">
        {#snippet control()}
          <div class="eliv-set-field">
            <Input label="Backend name" bind:value={ctrl.name} mono placeholder="local-llm" />
          </div>
        {/snippet}
      </Row>

      <Row title="Provider" desc="Protocol provider defining wire format, auth headers, and capabilities.">
        {#snippet control()}
          <Select
            label="Provider"
            value={ctrl.kind}
            options={protocolOptions}
            fit
            onchange={(v) => ctrl.setKind(v, store)}
          />
        {/snippet}
      </Row>

      <Row title="Base URL" desc={baseUrlDesc}>
        {#snippet control()}
          <div class="eliv-set-field">
            <Input
              label="Base URL"
              bind:value={ctrl.baseUrl}
              mono
              placeholder={provider?.base_url_placeholder ?? 'http://localhost:8000/v1'}
            />
          </div>
        {/snippet}
      </Row>

      <Row
        title="Credential"
        desc={provider?.requires_api_key
          ? 'Required OS keyring reference injected into API auth headers.'
          : 'Optional OS keyring reference injected into Authorization header.'}
      >
        {#snippet control()}
          <div class="eliv-set-inline">
            <Select
              label="Credential reference"
              value={ctrl.secretRef}
              options={secretRefOptions}
              fit
              onchange={(v) => (ctrl.secretRef = v)}
            />
            <Button variant="ghost" size="sm" icon="plus" onclick={() => ctrl.openAddSecret()}>New secret</Button>
          </div>
        {/snippet}
      </Row>

      <Row title="Default model" desc="Model ID used when a workflow node does not specify one.">
        {#snippet control()}
          <div class="eliv-set-field">
            <Input
              label="Default model"
              bind:value={ctrl.defaultModel}
              mono
              placeholder={provider?.model_placeholder ?? 'model-id'}
            />
          </div>
        {/snippet}
      </Row>

      <Row title="Additional models" desc="Optional comma-separated model IDs shown in Studio dropdowns.">
        {#snippet control()}
          <div class="eliv-set-field">
            <Input label="Additional models" bind:value={ctrl.modelsCsv} mono placeholder="model-a, model-b" />
          </div>
        {/snippet}
      </Row>

      <Row title="Max concurrent calls" desc="Parallel API requests allowed against this backend (0 = unlimited).">
        {#snippet control()}
          <div class="eliv-set-field-sm">
            <Input label="Max concurrent calls" bind:value={ctrl.maxConcurrent} mono />
          </div>
        {/snippet}
      </Row>

      <Row title="Daily spend cap (cents)" desc="Optional hard budget limit per day in USD cents (blank = none).">
        {#snippet control()}
          <div class="eliv-set-field-sm">
            <Input label="Daily spend cap cents" bind:value={ctrl.dailySpendCap} mono placeholder="500" />
          </div>
        {/snippet}
      </Row>

      {#each extraFields as field (field.id)}
        <Row title={field.label} desc={field.doc}>
          {#snippet control()}
            {#if field.widget === 'bool_toggle'}
              <Switch
                size="sm"
                label={field.label}
                checked={fieldBool(field)}
                onchange={(checked) => ctrl.setProviderField(field.id, checked)}
              />
            {:else if field.widget === 'number_stepper'}
              <div class="eliv-set-field-sm">
                <NumberInput
                  size="sm"
                  label={field.label}
                  value={fieldNumber(field)}
                  onchange={(val) => ctrl.setProviderField(field.id, val)}
                />
              </div>
            {:else if field.widget === 'enum_select'}
              <Select
                size="sm"
                label={field.label}
                value={fieldString(field)}
                options={fieldOptions(field)}
                fit
                onchange={(val) => ctrl.setProviderField(field.id, val)}
              />
            {:else}
              <div class="eliv-set-field">
                <Input
                  size="sm"
                  label={field.label}
                  value={fieldString(field)}
                  mono
                  placeholder={field.placeholder ?? ''}
                  onchange={(val) => ctrl.setProviderField(field.id, val)}
                />
              </div>
            {/if}
          {/snippet}
        </Row>
      {/each}
    </Rows>
  </div>

  <footer class="eliv-set-card-foot">
    <Button variant="ghost" size="sm" onclick={() => ctrl.cancelEdit()}>Cancel</Button>
    <Button
      variant="primary"
      size="sm"
      disabled={!canSave}
      busy={ctrl.saving}
      onclick={() => void ctrl.saveBackend(store, toaster)}
    >
      {ctrl.creating ? 'Add backend' : 'Save changes'}
    </Button>
  </footer>
</section>

{#if !ctrl.creating && ctrl.editingId !== null}
  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Delete backend</h2>
        <p class="eliv-set-card-desc">Remove this API backend configuration. Stored secrets remain in your keyring.</p>
      </div>
      <Button
        variant="danger"
        size="sm"
        onclick={() => void ctrl.deleteBackend(store, ctrl.editingId ?? '', toaster)}
      >
        Delete backend
      </Button>
    </header>
  </section>
{/if}
