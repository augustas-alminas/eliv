<script lang="ts">
  import { Button, Checkbox, Input } from 'veil-ui';
  import { contextError, contextSuggestions, type CodexContextSource } from '$core';

  let {
    sources, args, disabled, onPickFolder, onsave,
  }: {
    sources: readonly CodexContextSource[];
    args: readonly string[];
    disabled: boolean;
    onPickFolder: () => Promise<string | null>;
    onsave: (next: readonly CodexContextSource[]) => Promise<boolean>;
  } = $props();

  let editing = $state<number | null>(null);
  let root = $state('');
  let guide = $state('');
  let skills = $state('');
  let useGuide = $state(false);
  let useSkills = $state(false);
  let picking = $state(false);
  const suggestions = $derived(contextSuggestions(args, sources));
  const draft = $derived({
    root: root.trim(),
    guide: useGuide ? guide.trim() : null,
    skills: useSkills ? skills.trim() : null,
  });
  const error = $derived(contextError(draft, sources.filter((_, i) => i !== editing)));

  function edit(index: number): void {
    const row = sources[index];
    root = row?.root ?? '';
    guide = row?.guide ?? 'AGENTS.md';
    skills = row?.skills ?? '.agents/skills';
    useGuide = row === undefined || row.guide !== null;
    useSkills = row !== undefined && row.skills !== null;
    editing = index;
  }

  async function pick(): Promise<void> {
    picking = true;
    try {
      const folder = await onPickFolder();
      if (folder) root = folder;
    } finally {
      picking = false;
    }
  }

  async function save(): Promise<void> {
    if (editing === null || disabled || error !== null) return;
    const next = [...sources];
    next[editing] = draft;
    if (await onsave(next)) editing = null;
  }
</script>

<div class="eliv-launch-section">
  <div class="eliv-launch-subhead">
    <h3 class="eliv-launch-subtitle">Codex-only context</h3>
    {#if editing === null}
      <Button variant="secondary" size="sm" icon="plus" disabled={disabled || sources.length >= 8} onclick={() => edit(sources.length)}>Add folder</Button>
    {/if}
  </div>
  <p class="eliv-launch-note">Load trusted guides and list skills when Codex starts or resumes. Folder access stays unchanged.</p>

  {#if sources.length > 0}
    <ol class="eliv-arg-list" aria-label="Codex context folders">
      {#each sources as source, index (source.root)}
        <li class="eliv-arg-row">
          <button type="button" class="eliv-arg-body" disabled={disabled || editing !== null} onclick={() => edit(index)} title="Edit context folder">
            <span class="eliv-arg-flag">{source.root}</span>
            {#if source.guide}<span class="eliv-arg-val">{source.guide}</span>{/if}
            {#if source.skills}<span class="eliv-arg-val">{source.skills}</span>{/if}
          </button>
          <Button variant="ghost" size="sm" disabled={disabled || editing !== null} onclick={() => edit(index)}>Edit</Button>
          <Button variant="ghost" size="sm" icon="x" label={`Remove context from ${source.root}`}
            disabled={disabled || editing !== null} onclick={() => void onsave(sources.filter((_, i) => i !== index))} />
        </li>
      {/each}
    </ol>
  {/if}

  {#if editing !== null}
    <div class="context-form">
      <div class="eliv-arg-bar">
        <div class="eliv-arg-grow">
          <Input bind:value={root} label="Context folder" placeholder="Absolute folder path" mono disabled={disabled || picking} />
        </div>
        <Button variant="ghost" icon="folder-open" label="Choose context folder" busy={picking} {disabled} onclick={() => void pick()} />
      </div>
      {#if root === '' && suggestions.length > 0}
        <div class="context-choices">
          <span class="eliv-launch-note">From launch arguments</span>
          {#each suggestions as folder (folder)}
            <button type="button" class="context-path" disabled={disabled || picking} onclick={() => (root = folder)}>{folder}</button>
          {/each}
        </div>
      {/if}
      <div class="context-fields">
        <Checkbox bind:checked={useGuide} {disabled}>Instructions</Checkbox>
        <Input bind:value={guide} label="Relative Markdown file" placeholder="AGENTS.md" mono disabled={disabled || !useGuide} />
        <Checkbox bind:checked={useSkills} {disabled}>Skills</Checkbox>
        <Input bind:value={skills} label="Relative skills directory" placeholder=".agents/skills" mono disabled={disabled || !useSkills} />
      </div>
      <p class="eliv-launch-note">
        Use paths relative to this folder. Codex treats the guide as developer instructions.
        It reads skills on demand from a list of names, descriptions and paths. They won’t appear in <code>/skills</code>.
      </p>
      {#if error !== null && root !== ''}
        <p class="eliv-env-err" role="alert">{error}</p>
      {/if}
      <div class="eliv-arg-bar">
        <Button variant="primary" disabled={disabled || picking || error !== null} onclick={() => void save()}>Save folder</Button>
        <Button variant="ghost" disabled={disabled || picking} onclick={() => (editing = null)}>Cancel</Button>
      </div>
    </div>
  {/if}
  {#if editing !== null || sources.length > 0}
    <p class="eliv-launch-note">Review SessionStart in Codex with <code>/hooks</code>, then start a fresh session. Interactive sessions only. Up to 8 folders.</p>
  {/if}
</div>

<style>
  .context-form {
    display: grid;
    gap: var(--vl-space-3);
    padding: var(--vl-space-3);
    border: var(--vl-line-width) solid var(--vl-line);
    border-radius: var(--vl-radius);
    background: var(--vl-sunken);
  }
  .context-fields {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: var(--vl-space-3);
  }
  .context-choices {
    display: flex;
    align-items: center;
    gap: var(--vl-space-2);
    flex-wrap: wrap;
  }
  .context-path {
    cursor: pointer;
    font: var(--vl-type-mono-sm);
    color: var(--vl-accent-ink);
    background: var(--vl-surface);
    border: var(--vl-line-width) solid var(--vl-line);
    border-radius: var(--vl-radius-sm);
    padding: var(--vl-space-1) var(--vl-space-2);
    overflow-wrap: anywhere;
  }
  .context-path:hover {
    background: var(--vl-hover);
  }
</style>
