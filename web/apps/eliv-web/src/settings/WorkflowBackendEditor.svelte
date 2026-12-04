<script lang="ts">
  import { Button, Icon, Input, Row, Rows, Select, useToaster, type SelectOption } from 'veil-ui';
  import { useWorkbench } from '$core';
  import { BACKEND_KIND_OPTIONS, type WorkflowsSettingsControl } from './workflows-settings-control.svelte';

  let { ctrl }: { ctrl: WorkflowsSettingsControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const secretRefOptions = $derived<readonly SelectOption[]>([
    { value: '', label: 'None (local / unauthenticated)' },
    ...store.workflows.secrets.map((s) => ({ value: `{{secret.${s.name}}}`, label: `{{secret.${s.name}}}` })),
  ]);
  const canSave = $derived(!ctrl.saving && ctrl.name.trim() !== '');
</script>

<button class="eliv-proj-back" type="button" onclick={() => ctrl.cancelEdit()}>
  <Icon name="arrow-left" />API Backends
</button>

<section class="eliv-set-card">
  <header class="eliv-set-card-head">
    <div class="eliv-set-card-copy">
      <h2 class="eliv-set-card-title">{ctrl.creating ? 'Add API backend' : ctrl.name || 'Edit API backend'}</h2>
      <p class="eliv-set-card-desc">Connect an official paid API or local OpenAI-compatible inference server.</p>
    </div>
  </header>

  <div class="eliv-set-card-body">
    <Rows>
      <Row title="Name" desc="Referenced by API agent nodes in workflow definitions.">
        {#snippet control()}
          <div class="eliv-set-field">
            <Input label="Backend name" bind:value={ctrl.name} mono placeholder="local-llm" />
          </div>
        {/snippet}
      </Row>

      <Row title="Protocol" desc="Wire format used when invoking this backend.">
        {#snippet control()}
          <Select
            label="Protocol"
            value={ctrl.kind}
            options={BACKEND_KIND_OPTIONS}
            fit
            onchange={(v) => ctrl.setKind(v)}
          />
        {/snippet}
      </Row>

      <Row title="Base URL" desc="Required for local endpoints; leave blank for official cloud APIs.">
        {#snippet control()}
          <div class="eliv-set-field">
            <Input label="Base URL" bind:value={ctrl.baseUrl} mono placeholder="http://localhost:8000/v1" />
          </div>
        {/snippet}
      </Row>

      <Row title="Credential" desc="OS keyring reference injected into Authorization or API key headers.">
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
              placeholder={ctrl.kind === 'anthropic_messages'
                ? 'claude-sonnet-4-6'
                : ctrl.kind === 'gemini_interactions'
                  ? 'gemini-2.5-pro'
                  : 'model-id'}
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
