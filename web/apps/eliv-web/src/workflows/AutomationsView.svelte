<script lang="ts">
  import { Button, Dialog, Empty, Input, Row, Rows, Select, Switch, Tag, useToaster } from 'veil-ui';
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
          <div class="eliv-wf-card-body">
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
        <section class="eliv-wf-card">
          <header class="eliv-wf-card-head">
            <strong>Trigger &amp; Policy — {editingBinding.name}</strong>
            <div class="eliv-wf-row">
              <Button variant="ghost" size="sm" icon="trash" onclick={() => void ctrl.remove(store, editingBinding.id, toaster)}>
                Delete
              </Button>
              <Button variant="ghost" size="sm" icon="x" label="Close policy editor" onclick={() => (ctrl.editingId = null)} />
            </div>
          </header>
          <div class="eliv-wf-card-body">
            <Input label="Binding name" bind:value={ctrl.editName} />
            <div class="eliv-wf-row">
              <Input label="Wake burst cap (0 = unlimited)" bind:value={ctrl.editWakeBurstCap} mono />
              <Input label="Max agent turns (0 = unlimited)" bind:value={ctrl.editMaxTurns} mono />
            </div>
            <Switch label="Catch up latest missed schedule on wake" bind:checked={ctrl.editCatchUp} />
            <Switch label="Pin in Project Actions & Command Palette" bind:checked={ctrl.editPinned} />
            <Switch label="Allow agents to invoke via eliv workflow run" bind:checked={ctrl.editAgentCallable} />

            {#if mutatingNodes.length > 0}
              <div>
                <strong>Per-step approval policy (safe by default)</strong>
                <Rows>
                  {#each mutatingNodes as mn (mn.id)}
                    {@const reqApproval = editingBinding.autonomy[mn.id] !== false}
                    <Row title={mn.label} desc={reqApproval ? 'Pauses in Waiting strip for 1-click approval' : 'Runs autonomously without approval'}>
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
            {/if}

            <div class="eliv-wf-row" style:justify-content="flex-end">
              <Button variant="secondary" onclick={() => (ctrl.editingId = null)}>Cancel</Button>
              <Button variant="primary" disabled={ctrl.saving} onclick={() => void ctrl.savePolicy(store, editingBinding, toaster)}>
                Save policy
              </Button>
            </div>
          </div>
        </section>
      {/if}
    </div>
  </div>
</div>

<Dialog bind:open={ctrl.createOpen} title="New workflow binding">
  <div style:display="flex" style:flex-direction="column" style:gap="12px">
    <Input label="Name" bind:value={ctrl.newName} placeholder="e.g. Watch eliv PRs" />
    <Select label="Template" value={ctrl.newTemplateId} options={templateOptions} onchange={(v) => (ctrl.newTemplateId = v)} />
    <Select label="Project" value={ctrl.newProjectId} options={projectOptions} onchange={(v) => (ctrl.newProjectId = v)} />
    <Switch label="Enable background trigger immediately" bind:checked={ctrl.newEnabled} />
    <Switch label="Pin as quick project action" bind:checked={ctrl.newPinned} />
    <Switch label="Agent callable (eliv workflow run)" bind:checked={ctrl.newAgentCallable} />
  </div>
  {#snippet foot()}
    <Button variant="secondary" onclick={() => (ctrl.createOpen = false)}>Cancel</Button>
    <Button variant="primary" disabled={ctrl.saving} onclick={() => void ctrl.create(store, toaster)}>Create</Button>
  {/snippet}
</Dialog>
