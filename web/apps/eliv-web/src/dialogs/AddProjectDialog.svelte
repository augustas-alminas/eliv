<script lang="ts">
  import { Button, Dialog, Icon, Input, Tag } from 'veil-ui';
  import { PathText, useWorkbench } from '$core';
  import { AddProjectForm } from './project-form.svelte';
  import './dialogs.css';

  const store = useWorkbench();
  const form = new AddProjectForm();

  $effect(() => {
    if (store.addProjectOpen) void form.load(store, store.folderRequest?.start);
    else store.folderRequest = null;
  });
</script>

<Dialog bind:open={store.addProjectOpen} title={store.folderRequest === null ? 'Add project' : 'Add folder'}>
  <div class="eliv-picker">
    <div class="eliv-picker-top">
      <div class="eliv-picker-roots">
        {#each form.roots as root (root.path)}
          <Button variant="ghost" size="sm" onclick={() => void form.load(store, root.path)}>{root.label}</Button>
        {/each}
      </div>
      <Button variant="secondary" size="sm" icon="folder" busy={form.picking} disabled={form.addingPath !== null} onclick={() => void form.pickNative(store)}
        >Browse…</Button
      >
    </div>

    <div class="eliv-picker-bar">
      <Button
        variant="ghost"
        size="sm"
        icon="arrow-left"
        label="Parent folder"
        disabled={form.parentPath === null}
        onclick={() => {
          if (form.parentPath !== null) void form.load(store, form.parentPath);
        }}
      />
      <PathText path={form.currentPath} class="eliv-picker-cwd" />
    </div>

    <Input bind:value={form.filter} label="Filter folders" placeholder="Filter folders…" />

    <div class="eliv-picker-list" role="list">
      {#if form.loading}
        <div class="eliv-picker-empty">Reading directory…</div>
      {:else if form.filteredEntries.length === 0}
        <div class="eliv-picker-empty">No matching folders</div>
      {:else}
        {#each form.filteredEntries as entry (entry.path)}
          <div class="eliv-picker-row" role="listitem">
            <button class="eliv-picker-dir" type="button" onclick={() => void form.load(store, entry.path)}>
              <Icon name={entry.is_git ? 'branch' : 'folder'} />
              <span class="eliv-picker-name">{entry.name}</span>
              {#if entry.is_git}
                <Tag face="mono">git</Tag>
              {/if}
            </button>
            {#if entry.already_added}
              <Tag face="ui">Added</Tag>
            {:else}
              <Button
                variant="secondary"
                size="sm"
                disabled={form.addingPath !== null || form.picking}
                busy={form.addingPath === entry.path}
                onclick={() => void form.registerPath(store, entry.path, entry.name)}>Add</Button
              >
            {/if}
          </div>
        {/each}
      {/if}
    </div>

    {#if form.error !== undefined}
      <div class="eliv-picker-error">{form.error}</div>
    {/if}
  </div>

  {#snippet foot()}
    <Button variant="secondary" onclick={() => (store.addProjectOpen = false)}>Cancel</Button>
    <Button
      variant="primary"
      disabled={form.loading || form.currentPath === '' || form.included(store.folderRequest, form.currentPath) || form.addingPath !== null}
      busy={form.addingPath === form.currentPath}
      onclick={() => void form.registerPath(store, form.currentPath)}>Add current folder</Button
    >
  {/snippet}
</Dialog>
