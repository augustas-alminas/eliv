<script lang="ts">
  import { untrack } from 'svelte';
  import { Button, Icon, Menu, useToaster } from 'veil-ui';
  import { useWorkbench } from '$core';
  import { DraftControl } from './draft-control.svelte';
  import ProfileChooser from './ProfileChooser.svelte';
  import ProjectChooser from './ProjectChooser.svelte';
  import './draft-pane.css';

  const store = useWorkbench();
  const toaster = useToaster();
  const drafts = store.drafts;
  const ctrl = new DraftControl(store);
  let inputEl = $state<HTMLTextAreaElement | undefined>();

  $effect(() => {
    drafts.ensureDefaults(store);
  });

  let shownSeq = drafts.openSeq;
  $effect(() => {
    const seq = drafts.openSeq;
    if (seq === shownSeq) return;
    shownSeq = seq;
    untrack(() => {
      ctrl.onDraftSwitched();
      ctrl.focusInput(inputEl);
    });
  });

  $effect(() => {
    void drafts.focusSeq;
    const el = inputEl;
    untrack(() => ctrl.focusInput(el));
  });

  $effect(() => {
    void drafts.working.body;
    ctrl.resizeInput(inputEl);
  });
</script>

<div class="eliv-dr">
  <div class="eliv-dr-wrap">
    <h1 class="eliv-dr-title">{ctrl.heading}</h1>

    {#if store.profiles.length === 0 && !store.loading}
      <div class="eliv-dr-empty">
        <p>Add a CLI profile (Claude, Antigravity, Pi, or Shell) before starting a session.</p>
        <Button variant="primary" size="sm" icon="sliders" onclick={() => store.openSettings('profiles')}>
          Add profile
        </Button>
      </div>
    {:else if store.projects.length === 0 && !store.loading}
      <div class="eliv-dr-empty">
        <p>Add a project folder to start a session in.</p>
        <Button variant="primary" size="sm" icon="folder" onclick={() => store.openAddProject()}>Add project</Button>
      </div>
    {:else}
      <div class="eliv-dr-box">
        <textarea
          class="eliv-dr-input"
          rows={2}
          readonly={drafts.sending}
          value={drafts.working.body}
          placeholder="Describe the task…"
          aria-label="Prompt"
          bind:this={inputEl}
          oninput={(event) => drafts.edit({ body: event.currentTarget.value })}
          onkeydown={ctrl.onInputKey}
        ></textarea>

        {#if ctrl.showCwd}
          <label class="eliv-dr-cwd">
            <Icon name="folder-open" />
            <input
              class="eliv-dr-cwd-input"
              type="text"
              spellcheck="false"
              readonly={drafts.sending}
              value={drafts.working.cwd}
              placeholder="Subfolder or worktree, from the project root"
              aria-label="Subfolder or worktree"
              oninput={(event) => ctrl.setCwd(event.currentTarget.value)}
              onkeydown={(event) => {
                if (event.key === 'Enter') ctrl.send();
              }}
            />
          </label>
        {/if}

        <div class="eliv-dr-bar">
          <div class="eliv-dr-bar-side">
            <Menu icon="plus" label="More options" entries={ctrl.menuEntries(toaster)} />
            <ProjectChooser {ctrl} />
          </div>
          <div class="eliv-dr-bar-side">
            <ProfileChooser {ctrl} />
            {#if ctrl.showSendButton}
              <Button
                variant="primary"
                size="sm"
                icon={drafts.sending ? undefined : ctrl.sendIcon}
                label={ctrl.sendLabel}
                disabled={!ctrl.canSend}
                busy={drafts.sending}
                onclick={ctrl.send}
              />
            {/if}
          </div>
        </div>
      </div>

      <div class="eliv-dr-foot">
        {#if ctrl.notice !== null}
          <span class="eliv-dr-notice" data-tone={ctrl.notice.tone} role="status">{ctrl.notice.text}</span>
          {#if ctrl.notice.action !== undefined}
            <Button variant="ghost" size="sm" onclick={ctrl.notice.action.act}>{ctrl.notice.action.label}</Button>
          {/if}
        {:else}
          <span class="eliv-dr-hint">
            <span class="eliv-dr-key">Enter</span> send
            <span class="eliv-dr-hint-sep" aria-hidden="true">·</span>
            <span class="eliv-dr-key">Shift+Enter</span> new line
          </span>
        {/if}
      </div>
    {/if}
  </div>
</div>
