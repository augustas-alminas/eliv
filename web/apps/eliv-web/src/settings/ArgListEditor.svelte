<script lang="ts">
  import { Button, Input, Notice } from 'veil-ui';
  import {
    appendArgsLine,
    appendFolderToken,
    formatArgsLine,
    groupArgTokens,
    MAX_LAUNCH_ARGS,
    moveArgGroup,
    parseArgsLine,
    removeArgGroup,
    replaceArgGroup,
    type ArgGroup,
  } from '$core';

  let {
    args,
    onchange,
    label = 'Arguments',
    placeholder = 'e.g. --add-dir D:/docs',
    hint,
    previewLabel,
    shimWarning = null,
    disabled = false,
    onPickFolder,
  }: {
    args: readonly string[];
    onchange: (next: readonly string[]) => void;
    label?: string;
    placeholder?: string;
    hint?: string | undefined;
    previewLabel?: string | undefined;
    shimWarning?: string | null;
    disabled?: boolean;
    onPickFolder?: (() => Promise<string | null>) | undefined;
  } = $props();

  let addDraft = $state('');
  let addError = $state<string | null>(null);
  let editingIndex = $state<number | null>(null);
  let editDraft = $state('');
  let editError = $state<string | null>(null);
  let picking = $state(false);

  const groups = $derived(groupArgTokens(args));
  const previewText = $derived(formatArgsLine(args));

  function validateCandidate(candidate: readonly string[]): string | null {
    if (candidate.length > MAX_LAUNCH_ARGS) return `At most ${String(MAX_LAUNCH_ARGS)} arguments.`;
    if (candidate.some((token) => /\p{Cc}/u.test(token))) {
      return 'Arguments cannot contain line breaks or control characters.';
    }
    return null;
  }

  function submitAdd(): void {
    const parsed = parseArgsLine(addDraft);
    if (parsed.length === 0) return;
    const next = appendArgsLine(args, addDraft);
    const err = validateCandidate(next);
    if (err !== null) {
      addError = err;
      return;
    }
    addDraft = '';
    addError = null;
    onchange(next);
  }

  function startEdit(group: ArgGroup): void {
    if (disabled) return;
    editingIndex = group.index;
    editDraft = formatArgsLine(group.tokens);
    editError = null;
  }

  function cancelEdit(): void {
    editingIndex = null;
    editDraft = '';
    editError = null;
  }

  function submitEdit(): void {
    if (editingIndex === null) return;
    const next = replaceArgGroup(groups, editingIndex, editDraft);
    const err = validateCandidate(next);
    if (err !== null) {
      editError = err;
      return;
    }
    editingIndex = null;
    editDraft = '';
    editError = null;
    onchange(next);
  }

  async function pickFolderInto(target: 'add' | 'edit'): Promise<void> {
    if (onPickFolder === undefined || picking || disabled) return;
    picking = true;
    try {
      const folder = await onPickFolder();
      if (folder === null || folder === '') return;
      if (target === 'add') {
        addDraft = appendFolderToken(addDraft, folder);
        addError = null;
      } else {
        editDraft = appendFolderToken(editDraft, folder);
        editError = null;
      }
    } finally {
      picking = false;
    }
  }

  function onAddKey(event: KeyboardEvent): void {
    if (event.key === 'Enter') {
      event.preventDefault();
      submitAdd();
    }
  }

  function onEditKey(event: KeyboardEvent): void {
    if (event.key === 'Enter') {
      event.preventDefault();
      submitEdit();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      cancelEdit();
    }
  }
</script>

<div class="eliv-arg-editor">
  {#if groups.length > 0}
    <ol class="eliv-arg-list" aria-label={label}>
      {#each groups as group (group.index)}
        <li class="eliv-arg-row">
          {#if editingIndex === group.index}
            <div class="eliv-arg-edit">
              <div class="eliv-arg-bar">
                <div class="eliv-arg-grow">
                  <Input
                    bind:value={editDraft}
                    label="Edit argument"
                    {placeholder}
                    mono
                    {disabled}
                    onkeydown={onEditKey}
                  />
                </div>
                {#if onPickFolder !== undefined}
                  <Button
                    variant="ghost"
                    icon="folder-open"
                    label="Insert folder path"
                    busy={picking}
                    {disabled}
                    onclick={() => void pickFolderInto('edit')}
                  />
                {/if}
                <Button variant="primary" {disabled} onclick={submitEdit}>Save</Button>
                <Button variant="ghost" onclick={cancelEdit}>Cancel</Button>
              </div>
              {#if editError !== null}
                <p class="eliv-env-err" role="alert">{editError}</p>
              {/if}
            </div>
          {:else}
            <button
              type="button"
              class="eliv-arg-body"
              title="Click to edit"
              {disabled}
              onclick={() => startEdit(group)}
            >
              {#if group.flag !== null && group.value !== null && group.joined}
                <span class="eliv-arg-joined">
                  <span class="eliv-arg-flag">{group.flag}</span><span class="eliv-arg-eq">=</span><span
                    class="eliv-arg-val">{group.value}</span
                  >
                </span>
              {:else}
                {#if group.flag !== null}
                  <span class="eliv-arg-flag">{group.flag}</span>
                {/if}
                {#if group.value !== null}
                  <span class="eliv-arg-val">{group.value}</span>
                {/if}
              {/if}
            </button>
            <span class="eliv-arg-acts">
              {#if groups.length > 1}
                <Button
                  variant="ghost"
                  size="sm"
                  icon="chevron-up"
                  label={`Move ${formatArgsLine(group.tokens)} up`}
                  disabled={disabled || group.index === 0}
                  onclick={() => {
                    cancelEdit();
                    onchange(moveArgGroup(groups, group.index, -1));
                  }}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  icon="chevron-down"
                  label={`Move ${formatArgsLine(group.tokens)} down`}
                  disabled={disabled || group.index === groups.length - 1}
                  onclick={() => {
                    cancelEdit();
                    onchange(moveArgGroup(groups, group.index, 1));
                  }}
                />
              {/if}
              <Button
                variant="ghost"
                size="sm"
                icon="x"
                label={`Remove ${formatArgsLine(group.tokens)}`}
                {disabled}
                onclick={() => {
                  cancelEdit();
                  onchange(removeArgGroup(groups, group.index));
                }}
              />
            </span>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}

  <div class="eliv-arg-bar">
    <div class="eliv-arg-grow">
      <Input
        bind:value={
          () => addDraft,
          (v) => {
            addDraft = v;
            addError = null;
          }
        }
        label={`Add ${label.toLowerCase()}`}
        {placeholder}
        mono
        {disabled}
        onkeydown={onAddKey}
      />
    </div>
    {#if onPickFolder !== undefined}
      <Button
        variant="ghost"
        icon="folder-open"
        label="Insert folder path"
        busy={picking}
        {disabled}
        onclick={() => void pickFolderInto('add')}
      />
    {/if}
    <Button variant="secondary" disabled={disabled || addDraft.trim() === ''} onclick={submitAdd}>Add</Button>
  </div>

  {#if addError !== null}
    <p class="eliv-env-err" role="alert">{addError}</p>
  {/if}

  {#if previewLabel !== undefined && args.length > 0}
    <div class="eliv-arg-preview">
      <span class="eliv-arg-preview-lbl">{previewLabel}</span>
      <code class="eliv-arg-preview-cmd">{previewText}</code>
    </div>
  {/if}

  {#if shimWarning !== null}
    <Notice tone="warn" title="Batch shim conflict" announce={false}>{shimWarning}</Notice>
  {/if}

  {#if hint !== undefined}
    <p class="eliv-arg-hint">{hint}</p>
  {/if}
</div>
