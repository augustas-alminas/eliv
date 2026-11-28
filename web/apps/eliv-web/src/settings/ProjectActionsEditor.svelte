<script lang="ts">
  import { Button, Input, Select, useToaster } from 'veil-ui';
  import { moveItem, useWorkbench } from '$core';
  import {
    ACTION_MODE_OPTIONS,
    actionModeLabel,
    asActionMode,
    type ProjectSettingsControl,
  } from './projects-control.svelte';

  let { ctrl }: { ctrl: ProjectSettingsControl } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const actions = $derived(ctrl.settings?.project.actions ?? []);
  const busy = $derived(ctrl.saving === 'actions');
  const canAdd = $derived(ctrl.actionLabel.trim() !== '' && ctrl.actionCommand.trim() !== '');
</script>

<div class="eliv-proj-actions">
  {#if actions.length > 0}
    <ol class="eliv-proj-action-list">
      {#each actions as action, index (action.id)}
        <li class="eliv-proj-action">
          <div class="eliv-proj-action-info">
            <div class="eliv-proj-action-top">
              <span class="eliv-proj-action-label">{action.label}</span>
              <span class="eliv-proj-action-mode" data-mode={action.mode}>{actionModeLabel(action.mode)}</span>
            </div>
            <div class="eliv-proj-action-cmd" title={action.command}>{action.command}</div>
            {#if action.cwd !== null}
              <div class="eliv-proj-action-cwd">in {action.cwd}</div>
            {/if}
          </div>
          <span class="eliv-proj-base-acts">
            <Button
              variant="ghost"
              size="sm"
              icon="chevron-up"
              label={`Move ${action.label} up`}
              disabled={busy || index === 0}
              onclick={() => ctrl.setActions(store, moveItem(actions, index, -1), toaster)}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="chevron-down"
              label={`Move ${action.label} down`}
              disabled={busy || index === actions.length - 1}
              onclick={() => ctrl.setActions(store, moveItem(actions, index, 1), toaster)}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="x"
              label={`Remove ${action.label}`}
              disabled={busy}
              onclick={() =>
                ctrl.setActions(
                  store,
                  actions.filter((_, i) => i !== index),
                  toaster,
                )}
            />
          </span>
        </li>
      {/each}
    </ol>
  {/if}

  <div class="eliv-proj-action-form">
    <div class="eliv-proj-action-row">
      <div class="eliv-proj-action-grow">
        <Input bind:value={ctrl.actionLabel} label="Action label" placeholder="Run tests" />
      </div>
      <Select
        label="Execution mode"
        value={ctrl.actionMode}
        options={ACTION_MODE_OPTIONS}
        fit
        onchange={(val) => {
          ctrl.actionMode = asActionMode(val);
        }}
      />
    </div>
    <Input
      bind:value={ctrl.actionCommand}
      label="Command"
      placeholder="cargo test"
      mono
      onkeydown={(event) => {
        if (event.key === 'Enter' && canAdd) ctrl.addAction(store, toaster);
      }}
    />
    <div class="eliv-proj-action-row">
      <div class="eliv-proj-action-grow">
        <Input
          bind:value={ctrl.actionCwd}
          label="Working folder (optional)"
          placeholder="Folder relative to project root, or &#123;session_cwd&#125;"
          mono
          onkeydown={(event) => {
            if (event.key === 'Enter' && canAdd) ctrl.addAction(store, toaster);
          }}
        />
      </div>
      <Button variant="secondary" size="sm" {busy} disabled={!canAdd} onclick={() => ctrl.addAction(store, toaster)}>
        Add
      </Button>
    </div>
  </div>
</div>
