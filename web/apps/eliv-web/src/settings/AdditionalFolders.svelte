<script lang="ts">
  import { Button, Checkbox, Icon, Popover, Row, useToaster } from 'veil-ui';
  import { folderParent, folderSuggestions, PathText, pathBaseName, useWorkbench, type ProjectFolder } from '$core';
  import type { ProjectSettingsControl } from './projects-control.svelte';
  import FolderDetails from './FolderDetails.svelte';

  let { ctrl }: { ctrl: ProjectSettingsControl } = $props();
  const store = useWorkbench();
  const toaster = useToaster();
  const view = $derived(ctrl.settings);
  const folders = $derived(view?.project_context.folders ?? []);
  const suggestions = $derived(folderSuggestions(view));
  const blocked = $derived(Object.values(view?.context_reports ?? {}).flat().find((r) => r.readiness === 'conflict'));
  const busy = $derived(ctrl.saving !== null);
  const full = $derived(folders.length >= 8);
  let revision = $state(0);

  async function save(next: readonly ProjectFolder[]): Promise<boolean> {
    if (busy) return false;
    const saved = await ctrl.save(store, 'project_context', { project_context: { folders: next } }, toaster);
    revision += 1;
    return saved;
  }

  function add(root: string): Promise<boolean> {
    return save([...folders, {root, access:'inherit', instructions:null, skills:null}]);
  }

  function pick(): void {
    if (view === null) return;
    const project = view.project;
    store.openAddProject({
      paths: [project.root_path, ...folders.map((f) => f.root)],
      start: folderParent(project.root_path),
      onselect: async (root) => project.id === view?.project.id && await add(root)
    });
  }

  function update(folder: ProjectFolder, patch: Partial<ProjectFolder>): Promise<boolean> {
    const updated = { ...folder, ...patch };
    return save(folders.map((f) => f.root === folder.root ? updated : f));
  }
</script>

<Row title="Additional folders" desc={full ? '8 folders added. Remove one to add another.' : 'Access can allow edits. Share instructions and skills separately.'}>
  {#snippet control()}
    <div class="eliv-set-inline">
      {#if suggestions.length > 0 && !full}
        <Popover label="From launch" size="sm" title="Folders in launch settings" align="end">
          {#snippet children(close)}
            <p class="folder-note">Add a path with all choices off. Existing launch settings stay in effect.</p>
            {#each suggestions as root (root)}
              <div class="eliv-set-inline">
                <PathText class="eliv-proj-base-ref" path={root} />
                <Button size="sm" variant="secondary" disabled={busy} onclick={async () => {if(await add(root)) close();}}>Add</Button>
              </div>
            {/each}
          {/snippet}
        </Popover>
      {/if}
      <Button variant="secondary" size="sm" icon="plus" disabled={busy || full} onclick={pick}>Add folder</Button>
    </div>
  {/snippet}
  {#snippet body()}
    {#if folders.length > 0 && view !== null}
      <ul class="eliv-proj-base-list project-folders">
        {#each folders as f (f.root)}
          {@const info = view.folder_info.find((item) => item.root === f.root)}
          {@const name = pathBaseName(f.root)}
          {@const guides = info?.guides ?? []}
          {@const skills = info?.skills ?? []}
          <li class="eliv-proj-base">
            <div class="folder-path">
              <Icon name="folder" />
              <PathText class="eliv-proj-base-ref" path={f.root} />
            </div>
            <div class="folder-options">
              {#key revision}
                <Checkbox checked={f.access === 'workspace'} disabled={busy} label={'Access for '+name}
                  onchange={() => void update(f,{access: f.access === 'workspace' ? 'inherit' : 'workspace'})}>Access</Checkbox>
                <Checkbox checked={f.instructions !== null} disabled={busy || (f.instructions === null && guides.length !== 1)} label={'Instructions for '+name}
                  onchange={() => void update(f,{instructions:f.instructions === null ? guides[0] ?? null : null})}>Instructions</Checkbox>
                <Checkbox checked={f.skills !== null} disabled={busy || (f.skills === null && skills.length !== 1)} label={'Skills for '+name}
                  onchange={() => void update(f,{skills:f.skills === null ? skills[0]?.path ?? null : null})}>Skills</Checkbox>
              {/key}
            </div>
            <div class="eliv-proj-base-acts">
              <FolderDetails {view} {busy} folder={f} {info} onchange={(patch) => update(f,patch)} />
              <Button variant="ghost" size="sm" icon="x" label={'Remove '+name} disabled={busy}
                onclick={() => void save(folders.filter((item) => item.root !== f.root))}/>
            </div>
            {#if info?.warnings.length}
              <p class="folder-note warning">{info.warnings.join(' ')}</p>
            {:else if (guides.length > 1 && !f.instructions) || (skills.length > 1 && !f.skills)}
              <p class="folder-note">Multiple sources found. Choose one in folder details.</p>
            {/if}
          </li>
        {/each}
      </ul>
      {#if blocked}
        <p class="folder-note warning">{blocked.detail}</p>
      {/if}
    {/if}
  {/snippet}
</Row>

<style>
  .project-folders{container-type:inline-size;grid-template-columns:minmax(0,1fr)}
  .project-folders li{min-width:0;min-height:var(--vl-space-10);flex-wrap:wrap;padding-block:var(--vl-space-1)}
  .folder-path,.folder-options{display:flex;align-items:center}
  .folder-path{flex:1;min-width:0;gap:var(--vl-space-2);color:var(--vl-ink-3)}
  .folder-options{gap:var(--vl-space-4);flex-wrap:wrap;margin-right:var(--vl-space-1)}
  .folder-options :global(.vl-choice){font:var(--vl-type-body-sm)}
  .folder-note{margin:0;overflow-wrap:anywhere;flex-basis:100%;font:var(--vl-type-body-sm);color:var(--vl-ink-2)}
  .warning{color:var(--vl-warn-ink)}
  @container (max-width:550px){
    .folder-options{order:3;flex-basis:100%;gap:var(--vl-space-3)}
    .project-folders li{row-gap:0}
  }
</style>
