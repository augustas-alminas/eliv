<script lang="ts">
  import { Button, Input, Popover, Select, type SelectOption } from 'veil-ui';
  import { folderKey, pathBaseName, useWorkbench, type FolderInfo, type ProjectFolder, type ProjectSettingsView } from '$core';

  let {view, folder, info, busy, onchange}: {
    view: ProjectSettingsView;
    folder: ProjectFolder;
    info: FolderInfo | undefined;
    busy: boolean;
    onchange: (patch: Partial<ProjectFolder>) => Promise<boolean>;
  } = $props();
  const store = useWorkbench();
  const name = $derived(pathBaseName(folder.root));
  const custom = ':custom';
  const instructions = $derived(info?.guides.map((path) => ({value:path,label:path})) ?? []);
  const skills = $derived(info?.skills.map((s) => ({value:s.path,label:s.path+' ('+s.count+')'})) ?? []);
  const legacy = $derived(view.codex_context.find((s) => folderKey(s.root) === folderKey(folder.root)));
  const reports = $derived(Object.entries(view.context_reports).map(([profile, rows]) => ({
    profile,
    label: store.profiles.find((p) => p.name === profile)?.label ?? profile,
    rows: rows.filter((r) => r.root === folder.root || r.root === '')
  })).filter((item) => item.rows.length > 0));
  const conflict = $derived(reports.some((item) => item.rows.some((row) => row.readiness === 'conflict')));
  let editing = $state<'instructions' | 'skills' | null>(null);
  let draft = $state('');

  function options(items: readonly SelectOption[], selected: string | null): readonly SelectOption[] {
    const missing = selected !== null && !items.some((i) => i.value === selected);
    return [
      {value:'',label:'Off'},
      ...items,
      ...(missing ? [{value:selected,label:selected+' (missing)',disabled:true}] : []),
      {value:custom,label:'Custom path…'}
    ];
  }

  async function choose(key: 'instructions' | 'skills', value: string): Promise<void> {
    if (value === custom) {
      editing = key;
      draft = folder[key] ?? '';
    } else if (await onchange({[key]:value || null})) editing = null;
  }
</script>

<Popover label={'Details for '+name} words={false} icon={conflict ? 'alert' : 'info'} variant="ghost" size="sm" title={name} align="end" onopen={() => {editing=null;}}>
  <div class="details">
    <p>{folder.root}</p>
    <p>{folder.access === 'workspace' ? 'Requests workspace access, which can allow edits.' : 'Keeps existing CLI permissions.'}</p>
    {#each ['instructions','skills'] as feature (feature)}
      {@const key = feature === 'instructions' ? 'instructions' : 'skills'}
      {@const label = key === 'instructions' ? 'Instructions' : 'Skills'}
      <span>{label}</span>
      {#key busy}
        <Select {label} disabled={busy} value={editing === key ? custom : folder[key] ?? ''}
          options={options(key === 'instructions' ? instructions : skills,folder[key])} onchange={(value) => void choose(key,value)}/>
      {/key}
      {#if editing === key}
        <div class="eliv-set-inline">
          <Input bind:value={draft} mono label={label+' path'} placeholder={key === 'instructions' ? 'docs/guide.md' : 'tools/skills'}/>
          <Button variant="secondary" size="sm" disabled={busy || !draft.trim()} onclick={() => void choose(key,draft.trim())}>Use</Button>
        </div>
        <p>Enter a path relative to this folder.</p>
      {/if}
    {/each}
    {#if legacy !== undefined}
      <p>Codex also has its own launch settings for this folder. Those stay active separately.</p>
    {/if}
    {#if reports.length}
      <span>Interactive sessions</span>
      {#each reports as report (report.profile)}
        <p class:warning={report.rows.some((r) => r.readiness !== 'ready')}>
          <strong>{report.label}</strong><br />
          {[...new Set(report.rows.map((r) => r.detail))].join(' ')}
          {report.rows.some((r) => r.delivery === 'index_only') ? 'Skills are listed for on-demand use.' : ''}
        </p>
      {/each}
    {/if}
  </div>
</Popover>

<style>
  .details{display:grid;grid-template-columns:minmax(0,1fr);min-width:0;gap:var(--vl-space-2);font:var(--vl-type-label-sm)}
  .details p{margin:0;overflow-wrap:anywhere;font:var(--vl-type-body-sm);color:var(--vl-ink-2)}
  .details .warning{color:var(--vl-warn-ink)}
</style>
