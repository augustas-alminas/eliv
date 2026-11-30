<script lang="ts">
  import { Button, Input } from 'veil-ui';
  import {
    envEntriesOf,
    parseEnvPaste,
    removeEnvEntry,
    upsertEnvEntry,
    validateEnvEntry,
    type EnvEntry,
  } from '$core';

  let {
    env,
    onchange,
    disabled = false,
    forbidReserved = true,
    excludeKey,
    keyPlaceholder = 'VARIABLE_NAME',
    valuePlaceholder = 'value',
  }: {
    env: Readonly<Record<string, string>>;
    onchange: (next: Readonly<Record<string, string>>) => void;
    disabled?: boolean;
    forbidReserved?: boolean;
    excludeKey?: string | undefined;
    keyPlaceholder?: string;
    valuePlaceholder?: string;
  } = $props();

  let keyDraft = $state('');
  let valueDraft = $state('');
  let addError = $state<string | null>(null);
  let editingKey = $state<string | null>(null);
  let editKeyDraft = $state('');
  let editValueDraft = $state('');
  let editError = $state<string | null>(null);

  const entries = $derived(envEntriesOf(env, excludeKey));

  function handleKeyInput(raw: string): void {
    addError = null;
    if (valueDraft === '') {
      const parsed = parseEnvPaste(raw);
      if (parsed !== null) {
        keyDraft = parsed.key;
        valueDraft = parsed.value;
        return;
      }
    }
    keyDraft = raw;
  }

  function submitAdd(): void {
    const err = validateEnvEntry(entries, keyDraft, {
      forbidReserved,
      ...(excludeKey === undefined ? {} : { excludeKey }),
    });
    if (err !== null) {
      addError = err;
      return;
    }
    onchange(upsertEnvEntry(env, keyDraft, valueDraft));
    keyDraft = '';
    valueDraft = '';
    addError = null;
  }

  function startEdit(entry: EnvEntry): void {
    if (disabled) return;
    editingKey = entry.key;
    editKeyDraft = entry.key;
    editValueDraft = entry.value;
    editError = null;
  }

  function cancelEdit(): void {
    editingKey = null;
    editKeyDraft = '';
    editValueDraft = '';
    editError = null;
  }

  function submitEdit(): void {
    if (editingKey === null) return;
    const err = validateEnvEntry(entries, editKeyDraft, {
      editingKey,
      forbidReserved,
      ...(excludeKey === undefined ? {} : { excludeKey }),
    });
    if (err !== null) {
      editError = err;
      return;
    }
    onchange(upsertEnvEntry(env, editKeyDraft, editValueDraft, editingKey));
    cancelEdit();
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

<div class="eliv-env-editor">
  {#if entries.length > 0}
    <ul class="eliv-env-list" aria-label="Environment variables">
      {#each entries as entry (entry.key)}
        <li class="eliv-env-row">
          {#if editingKey === entry.key}
            <div class="eliv-env-edit">
              <div class="eliv-env-edit-row">
                <Input
                  bind:value={
                    () => editKeyDraft,
                    (v) => {
                      editKeyDraft = v;
                      editError = null;
                    }
                  }
                  label="Variable name"
                  placeholder={keyPlaceholder}
                  mono
                  {disabled}
                  onkeydown={onEditKey}
                />
                <Input
                  bind:value={editValueDraft}
                  label="Variable value"
                  placeholder={valuePlaceholder}
                  mono
                  {disabled}
                  onkeydown={onEditKey}
                />
                <span class="eliv-env-edit-acts">
                  <Button variant="primary" {disabled} onclick={submitEdit}>Save</Button>
                  <Button variant="ghost" onclick={cancelEdit}>Cancel</Button>
                </span>
              </div>
              {#if editError !== null}
                <p class="eliv-env-err" role="alert">{editError}</p>
              {/if}
            </div>
          {:else}
            <button
              type="button"
              class="eliv-env-expr"
              title="Click to edit"
              {disabled}
              onclick={() => startEdit(entry)}
            >
              <code class="eliv-env-key">{entry.key}</code>
              <span class="eliv-env-eq" aria-hidden="true">=</span>
              {#if entry.value === ''}
                <span class="eliv-env-empty">(empty)</span>
              {:else}
                <code class="eliv-env-val">{entry.value}</code>
              {/if}
            </button>
            <span class="eliv-env-acts">
              <Button
                variant="ghost"
                size="sm"
                icon="x"
                label={`Remove ${entry.key}`}
                {disabled}
                onclick={() => {
                  if (editingKey === entry.key) cancelEdit();
                  onchange(removeEnvEntry(env, entry.key));
                }}
              />
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  <div class="eliv-env-add">
    <Input
      bind:value={() => keyDraft, handleKeyInput}
      label="Environment variable name"
      placeholder={keyPlaceholder}
      mono
      {disabled}
      onkeydown={onAddKey}
    />
    <Input
      bind:value={valueDraft}
      label="Environment variable value"
      placeholder={valuePlaceholder}
      mono
      {disabled}
      onkeydown={onAddKey}
    />
    <Button variant="secondary" disabled={disabled || keyDraft.trim() === ''} onclick={submitAdd}>Add</Button>
  </div>

  {#if addError !== null}
    <p class="eliv-env-err" role="alert">{addError}</p>
  {/if}
</div>
