<script lang="ts">
  import { Button, Empty, Field, Icon, Search, Select, Switch, Tag, Textarea, useToaster } from 'veil-ui';
  import { useWorkbench } from '$core';
  import { ActionLauncherControl, listLaunchableActions } from './action-launcher-control.svelte';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new ActionLauncherControl();

  const allActions = $derived(listLaunchableActions(store.workflows.templates, store.workflows.bindings));
  const filteredActions = $derived.by(() => {
    const q = ctrl.search.trim().toLowerCase();
    if (q === '') return allActions;
    return allActions.filter(
      (a) => a.name.toLowerCase().includes(q) || a.description.toLowerCase().includes(q),
    );
  });

  $effect(() => {
    const preselect = store.workflows.selectedActionId;
    if (preselect !== null) {
      const found = allActions.find((a) => a.id === preselect || a.bindingId === preselect || a.templateId === preselect);
      if (found !== undefined) {
        ctrl.select(found, store.projects[0]?.id ?? '');
        store.workflows.selectedActionId = null;
      }
    }
  });

  const activeAction = $derived(
    ctrl.selectedId === null ? null : (allActions.find((a) => a.id === ctrl.selectedId) ?? null),
  );
  const projectOptions = $derived([
    { value: '', label: 'Global (no project)' },
    ...store.projects.map((p) => ({ value: p.id, label: p.name })),
  ]);

  function onPaste(event: ClipboardEvent): void {
    const items = event.clipboardData?.files;
    if (items !== undefined && items.length > 0) {
      event.preventDefault();
      void ctrl.uploadFiles(store, [...items], toaster);
    }
  }

  function onDrop(event: DragEvent): void {
    event.preventDefault();
    const files = event.dataTransfer?.files;
    if (files !== undefined && files.length > 0) {
      void ctrl.uploadFiles(store, [...files], toaster);
    }
  }
</script>

<div class="eliv-wf-stage" onpaste={onPaste}>
  <div class="eliv-wf-scroll">
    <div class="eliv-wf-wrap">
      {#if activeAction === null}
        <header class="eliv-wf-head">
          <div>
            <h1 class="eliv-wf-title">Run Action</h1>
            <p class="eliv-wf-sub">Launch an on-demand workflow with notes, screenshots, or local files.</p>
          </div>
          <Button variant="secondary" icon="layers" onclick={() => store.openWorkflows('studio')}>
            Open Studio
          </Button>
        </header>

        <Search bind:value={ctrl.search} label="Search actions" placeholder="Filter actions and starter templates…" />

        {#if filteredActions.length === 0}
          <Empty icon="play" title="No on-demand actions found">
            Create a template with an Action Input trigger in Studio.
          </Empty>
        {:else}
          <div class="eliv-wf-grid">
            {#each filteredActions as action (action.id)}
              <button
                type="button"
                class="eliv-wf-action-tile"
                onclick={() => ctrl.select(action, store.projects[0]?.id ?? '')}
              >
                <div class="eliv-wf-row-between">
                  <span class="eliv-wf-action-tile-title">{action.name}</span>
                  <Tag face="mono">{action.kind === 'binding' ? 'pinned' : 'template'}</Tag>
                </div>
                <span class="eliv-wf-action-tile-desc">{action.description || 'On-demand workflow action'}</span>
              </button>
            {/each}
          </div>
        {/if}
      {:else}
        <header class="eliv-wf-head">
          <div>
            <Button variant="ghost" size="sm" icon="arrow-left" onclick={() => (ctrl.selectedId = null)}>
              All actions
            </Button>
            <h1 class="eliv-wf-title" style:margin-top="6px">{activeAction.name}</h1>
            <p class="eliv-wf-sub">{activeAction.description}</p>
          </div>
          <Button
            variant="secondary"
            size="sm"
            icon="layers"
            onclick={() => store.openWorkflows('studio', activeAction.templateId)}
          >
            Edit in Studio
          </Button>
        </header>

        <section class="eliv-wf-card">
          <div class="eliv-wf-card-body">
            <Field label="Target project" hint="Workspace root passed to read-only tools and handoff sessions.">
              {#snippet children(wiring)}
                <Select
                  {wiring}
                  value={ctrl.projectId}
                  options={projectOptions}
                  onchange={(val) => (ctrl.projectId = val)}
                />
              {/snippet}
            </Field>

            <Field label="Notes or prompt" hint="Paste screenshots anywhere on this view with Ctrl+V.">
              {#snippet children(wiring)}
                <Textarea
                  {wiring}
                  bind:value={ctrl.notes}
                  rows={5}
                  placeholder="Describe the task or paste screenshots directly (Ctrl+V)…"
                />
              {/snippet}
            </Field>

            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="eliv-wf-dropzone"
              ondragover={(e) => e.preventDefault()}
              ondrop={onDrop}
            >
              <span>Drop screenshots or files here, paste with Ctrl+V, or pick files.</span>
              <label>
                <input
                  type="file"
                  multiple
                  style:display="none"
                  onchange={(e) => {
                    const list = (e.currentTarget as HTMLInputElement).files;
                    if (list !== null && list.length > 0) void ctrl.uploadFiles(store, [...list], toaster);
                  }}
                />
                <span class="eliv-wf-upload-trigger">
                  <Icon name="upload" />
                  {ctrl.uploading ? 'Uploading…' : 'Attach files'}
                </span>
              </label>
            </div>

            {#if ctrl.attachments.length > 0}
              <div class="eliv-wf-attach-list">
                {#each ctrl.attachments as att (att.path)}
                  <span class="eliv-wf-attach-chip">
                    <Icon name="file" />
                    <span>{att.filename}</span>
                    <Button
                      variant="ghost"
                      size="sm"
                      icon="x"
                      label={`Remove ${att.filename}`}
                      onclick={() => ctrl.removeAttachment(att.path)}
                    />
                  </span>
                {/each}
              </div>
            {/if}
          </div>

          <footer class="eliv-wf-card-foot">
            <Switch label="Dry run (simulate mutating steps)" bind:checked={ctrl.dryRun} />
            <Button
              variant="primary"
              icon="play"
              disabled={ctrl.launching || ctrl.uploading}
              onclick={() => void ctrl.launch(store, activeAction, toaster)}
            >
              {ctrl.launching ? 'Starting…' : ctrl.dryRun ? 'Run dry simulation' : 'Run action'}
            </Button>
          </footer>
        </section>
      {/if}
    </div>
  </div>
</div>
