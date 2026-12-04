<script lang="ts">
  import {
    Button,
    Dialog,
    Empty,
    Field,
    Icon,
    Input,
    Row,
    Rows,
    Status,
    Switch,
    Tabs,
    Tag,
    Time,
    useToaster,
    type TabItem,
  } from 'veil-ui';
  import { hasCachedUiToken, useWorkbench } from '$core';
  import WorkflowBackendEditor from './WorkflowBackendEditor.svelte';
  import { apiBackendKindLabel, WorkflowsSettingsControl } from './workflows-settings-control.svelte';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new WorkflowsSettingsControl();

  $effect(() => {
    void ctrl.load(store);
  });

  const enabledAutomations = $derived(store.workflows.bindings.filter((b) => b.enabled).length);
  const subtabs = $derived<readonly TabItem[]>([
    { value: 'general', label: 'General' },
    { value: 'backends', label: 'API Backends', count: store.workflows.backends.length },
    { value: 'secrets', label: 'Secrets', count: store.workflows.secrets.length },
  ]);
</script>

<Tabs bind:value={ctrl.subtab} label="Workflow settings" tabs={subtabs}>
  {#snippet children(tab)}
    <div class="eliv-set-wf-panel">
      {#if tab === 'general'}
        <section class="eliv-set-card">
          <header class="eliv-set-card-head">
            <div class="eliv-set-card-copy">
              <h2 class="eliv-set-card-title">Workflows</h2>
              <p class="eliv-set-card-desc">Control how Workflows appear in ELIV and jump into the workspace.</p>
            </div>
            <Button variant="primary" size="sm" icon="layers" onclick={() => store.openWorkflows('actions')}>
              Open Workflows
            </Button>
          </header>
          <div class="eliv-set-card-body">
            <Rows>
              <Row
                title="Show Workflows in sidebar"
                desc="Keep Workflows hidden until needed, or pin its entry in the session rail."
              >
                {#snippet control()}
                  <Switch
                    label="Show Workflows in sidebar"
                    checked={store.termPrefs.showWorkflowsInRail}
                    onchange={(checked) => store.termPrefs.setShowWorkflowsInRail(checked)}
                  />
                {/snippet}
              </Row>
              <Row
                title="Templates & automations"
                desc="Reusable DAG templates, on-demand actions, and background triggers."
              >
                {#snippet control()}
                  <div class="eliv-set-inline">
                    <Tag face="mono">{store.workflows.templates.length} templates</Tag>
                    <Tag face="mono">{enabledAutomations} active</Tag>
                    <Button variant="ghost" size="sm" onclick={() => store.openWorkflows('studio')}>Open Studio</Button>
                  </div>
                {/snippet}
              </Row>
            </Rows>
          </div>
        </section>

        <section class="eliv-set-card">
          <header class="eliv-set-card-head">
            <div class="eliv-set-card-copy">
              <h2 class="eliv-set-card-title">Security &amp; Integrations</h2>
              <p class="eliv-set-card-desc">Local CLI authentication and write protection for workflow mutations.</p>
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
              <Row
                title="UI capability token"
                desc="Protects secret, template, and approval mutations from local processes."
              >
                {#snippet control()}
                  <Status tone={hasCachedUiToken() ? 'ok' : 'warn'}>
                    {hasCachedUiToken() ? 'Authorized' : 'Open via desktop or #ui_token URL'}
                  </Status>
                {/snippet}
              </Row>
            </Rows>
          </div>
        </section>
      {:else if tab === 'backends'}
        {#if ctrl.creating || ctrl.editingId !== null}
          <WorkflowBackendEditor {ctrl} />
        {:else}
          <section class="eliv-set-card">
            <header class="eliv-set-card-head">
              <div class="eliv-set-card-copy">
                <h2 class="eliv-set-card-title">API Backends</h2>
                <p class="eliv-set-card-desc">
                  Official paid APIs and local OpenAI-compatible inference servers for workflow agents.
                </p>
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
                          <Tag face="mono">{apiBackendKindLabel(backend.kind)}</Tag>
                          {#if backend.default_model !== null}<Tag face="mono">{backend.default_model}</Tag>{/if}
                        </span>
                        <span class="eliv-set-row-sub">
                          {backend.base_url ?? 'Official endpoint'} · max {backend.max_concurrent === 0
                            ? 'unlimited'
                            : String(backend.max_concurrent)} concurrent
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
        {/if}
      {:else}
        <section class="eliv-set-card">
          <header class="eliv-set-card-head">
            <div class="eliv-set-card-copy">
              <h2 class="eliv-set-card-title">Named Secrets</h2>
              <p class="eliv-set-card-desc">
                Stored in your OS credential manager; write-only from UI, referenced via {'{{secret.NAME}}'}.
              </p>
            </div>
            <Button variant="primary" size="sm" icon="key" onclick={() => ctrl.openAddSecret()}>Add secret</Button>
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
                  <Row
                    title={`{{secret.${secret.name}}}`}
                    desc="Stored in OS keyring (value never readable by UI or agents)"
                  >
                    {#snippet control()}
                      <div class="eliv-set-inline">
                        <Time value={secret.updated_at} mode="relative" />
                        <Button variant="ghost" size="sm" onclick={() => ctrl.openAddSecret(secret.name)}>
                          Rotate
                        </Button>
                        <Button
                          variant="ghost"
                          size="sm"
                          icon="trash"
                          label={`Delete ${secret.name}`}
                          onclick={() => void ctrl.deleteSecret(store, secret.name, toaster)}
                        />
                      </div>
                    {/snippet}
                  </Row>
                {/each}
              </Rows>
            {/if}
          </div>
        </section>
      {/if}
    </div>
  {/snippet}
</Tabs>

<Dialog bind:open={ctrl.secretDialogOpen} title="Store secret in OS keyring">
  <div class="eliv-set-dialog-form">
    <Field label="Secret name" hint={'Letters, digits, and underscores. Referenced via {{secret.NAME}}.'}>
      {#snippet children(wiring)}
        <Input {wiring} bind:value={ctrl.secretName} mono placeholder="ANTHROPIC_API_KEY" />
      {/snippet}
    </Field>
    <Field label="Secret value" hint="Stored write-only in your OS credential manager.">
      {#snippet children(wiring)}
        <Input {wiring} bind:value={ctrl.secretValue} type="password" placeholder="Paste key…" />
      {/snippet}
    </Field>
  </div>
  {#snippet foot()}
    <Button variant="secondary" onclick={() => (ctrl.secretDialogOpen = false)}>Cancel</Button>
    <Button variant="primary" busy={ctrl.savingSecret} onclick={() => void ctrl.saveSecret(store, toaster)}>
      Save secret
    </Button>
  {/snippet}
</Dialog>
