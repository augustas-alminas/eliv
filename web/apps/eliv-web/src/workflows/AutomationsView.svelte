<script lang="ts">
  import { Button, CopyButton, Dialog, Empty, Field, Input, Row, Rows, Select, Switch, Tag, useToaster } from 'veil-ui';
  import { useWorkbench } from '$core';
  import { AutomationsControl } from './automations-control.svelte';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new AutomationsControl();

  const editingBinding = $derived(
    ctrl.editingId === null ? null : (store.workflows.bindings.find((b) => b.id === ctrl.editingId) ?? null),
  );
  const templateOptions = $derived(store.workflows.templates.map((t) => ({ value: t.id, label: t.name })));
  const projectOptions = $derived([
    { value: '', label: 'Global (all projects)' },
    ...store.projects.map((p) => ({ value: p.id, label: p.name })),
  ]);
</script>

<div class="eliv-wf-stage">
  <div class="eliv-wf-scroll">
    <div class="eliv-wf-wrap">
      <header class="eliv-wf-head">
        <div>
          <h1 class="eliv-wf-title">Automations</h1>
          <p class="eliv-wf-sub">Bind workflow templates to projects with wake-safe triggers, caps, and approval gates.</p>
        </div>
        <Button variant="primary" icon="plus" onclick={() => ctrl.startCreate(store)}>New binding</Button>
      </header>

      {#if store.workflows.bindings.length === 0}
        <Empty icon="clock" title="No workflow bindings yet">
          Bind a starter template (like PR Review Gate or Daily Agenda) to a project to enable scheduled or watched runs.
        </Empty>
      {:else}
        <section class="eliv-wf-card">
          <div class="eliv-wf-card-rows">
            <Rows>
              {#each store.workflows.bindings as binding (binding.id)}
                {@const project = binding.project_id === null ? null : store.projectById.get(binding.project_id)}
                {@const tpl = store.workflows.templates.find((t) => t.id === binding.template_id)}
                <Row
                  title={binding.name}
                  desc={`${tpl?.name ?? binding.template_id} · ${project?.name ?? 'Global'}`}
                >
                  {#snippet control()}
                    <div class="eliv-wf-row">
                      {#if binding.pinned_action}<Tag face="mono">pinned</Tag>{/if}
                      {#if binding.agent_callable}<Tag face="mono">agent-callable</Tag>{/if}
                      <Switch
                        label={`Enable ${binding.name}`}
                        checked={binding.enabled}
                        onchange={(checked) => void ctrl.toggleEnabled(store, binding, checked, toaster)}
                      />
                      <Button variant="ghost" size="sm" icon="play" onclick={() => void ctrl.triggerNow(store, binding, false, toaster)}>
                        Run
                      </Button>
                      <Button variant="ghost" size="sm" onclick={() => void ctrl.triggerNow(store, binding, true, toaster)}>
                        Dry run
                      </Button>
                      <Button variant="secondary" size="sm" icon="sliders" onclick={() => ctrl.openEditor(binding)}>
                        Policy
                      </Button>
                    </div>
                  {/snippet}
                </Row>
              {/each}
            </Rows>
          </div>
        </section>
      {/if}

      {#if editingBinding !== null}
        {@const mutatingNodes = ctrl.mutatingNodesFor(store, editingBinding)}
        {@const hasWebhook = ctrl.hasWebhookTrigger(store, editingBinding)}
        <section class="eliv-wf-card">
          <header class="eliv-wf-card-head">
            <h2 class="eliv-wf-card-title">Trigger &amp; Policy — {editingBinding.name}</h2>
            <div class="eliv-wf-row">
              <Button variant="danger" size="sm" onclick={() => void ctrl.remove(store, editingBinding.id, toaster)}>
                Delete
              </Button>
              <Button variant="ghost" size="sm" icon="x" label="Close policy editor" onclick={() => (ctrl.editingId = null)} />
            </div>
          </header>
          <div class="eliv-wf-card-rows">
            <Rows>
              <Row title="Binding name">
                {#snippet control()}
                  <Input label="Binding name" bind:value={ctrl.editName} />
                {/snippet}
              </Row>
              {#if hasWebhook}
                {@const webhookPath = `/api/webhooks/${editingBinding.id}`}
                <Row
                  title="Webhook endpoint"
                  desc="POST with HMAC-SHA256 signature (works locally via gh webhook forward or tunnel)."
                >
                  {#snippet control()}
                    <div class="eliv-wf-row">
                      <Tag face="mono">{webhookPath}</Tag>
                      <CopyButton text={webhookPath} label="Copy webhook endpoint path" />
                    </div>
                  {/snippet}
                </Row>
              {/if}
              <Row title="Wake burst cap" desc="Max trigger fires allowed after sleep/wake (0 = unlimited).">
                {#snippet control()}
                  <Input label="Wake burst cap" bind:value={ctrl.editWakeBurstCap} mono fit />
                {/snippet}
              </Row>
              <Row title="Max agent turns" desc="Per-run ceiling across agent steps (0 = unlimited).">
                {#snippet control()}
                  <Input label="Max agent turns" bind:value={ctrl.editMaxTurns} mono fit />
                {/snippet}
              </Row>
              <Row title="Catch up latest missed schedule" desc="Run once on wake if a scheduled tick was missed.">
                {#snippet control()}
                  <Switch label="Catch up latest missed schedule on wake" bind:checked={ctrl.editCatchUp} />
                {/snippet}
              </Row>
              <Row title="Pin in Project Actions & Palette" desc="Expose this workflow as a 1-click project action.">
                {#snippet control()}
                  <Switch label="Pin in Project Actions & Command Palette" bind:checked={ctrl.editPinned} />
                {/snippet}
              </Row>
              <Row title="Agent callable" desc="Allow interactive sessions to invoke via eliv workflow run.">
                {#snippet control()}
                  <Switch label="Allow agents to invoke via eliv workflow run" bind:checked={ctrl.editAgentCallable} />
                {/snippet}
              </Row>
              {#each mutatingNodes as mn (mn.id)}
                {@const reqApproval = editingBinding.autonomy[mn.id] !== false}
                <Row
                  title={`Approval: ${mn.label}`}
                  desc={reqApproval ? 'Pauses in Waiting strip for 1-click approval' : 'Runs autonomously without approval'}
                >
                  {#snippet control()}
                    <Switch
                      label={`Require approval for ${mn.label}`}
                      checked={reqApproval}
                      onchange={(checked) => void ctrl.setNodeAutonomy(store, editingBinding, mn.id, checked, toaster)}
                    />
                  {/snippet}
                </Row>
              {/each}
            </Rows>
          </div>
          <footer class="eliv-wf-card-foot">
            <span></span>
            <div class="eliv-wf-row">
              <Button variant="ghost" size="sm" onclick={() => (ctrl.editingId = null)}>Cancel</Button>
              <Button variant="primary" size="sm" busy={ctrl.saving} onclick={() => void ctrl.savePolicy(store, editingBinding, toaster)}>
                Save policy
              </Button>
            </div>
          </footer>
        </section>
      {/if}
    </div>
  </div>

  <Dialog bind:open={ctrl.createOpen} title="New workflow binding">
    <div class="eliv-wf-dialog-form">
      <Field label="Name">
        {#snippet children(wiring)}
          <Input {wiring} bind:value={ctrl.newName} placeholder="e.g. Watch eliv PRs" />
        {/snippet}
      </Field>
      <Field label="Template">
        {#snippet children(wiring)}
          <Select {wiring} value={ctrl.newTemplateId} options={templateOptions} onchange={(v) => (ctrl.newTemplateId = v)} />
        {/snippet}
      </Field>
      <Field label="Project">
        {#snippet children(wiring)}
          <Select {wiring} value={ctrl.newProjectId} options={projectOptions} onchange={(v) => (ctrl.newProjectId = v)} />
        {/snippet}
      </Field>
      <Switch label="Enable background trigger immediately" bind:checked={ctrl.newEnabled} />
      <Switch label="Pin as quick project action" bind:checked={ctrl.newPinned} />
      <Switch label="Agent callable (eliv workflow run)" bind:checked={ctrl.newAgentCallable} />
    </div>
    {#snippet foot()}
      <Button variant="secondary" onclick={() => (ctrl.createOpen = false)}>Cancel</Button>
      <Button variant="primary" busy={ctrl.saving} onclick={() => void ctrl.create(store, toaster)}>Create</Button>
    {/snippet}
  </Dialog>
</div>
