<script lang="ts">
  import { untrack } from 'svelte';
  import { Button, Icon, Menu, useToaster } from 'veil-ui';
  import { attachDesktopFileDrop, attachDropLabel, useWorkbench } from '$core';
  import { AttachmentsControl } from './attachments-control.svelte';
  import { DraftControl } from './draft-control.svelte';
  import DraftAttachments from './DraftAttachments.svelte';
  import ProfileChooser from './ProfileChooser.svelte';
  import ProjectChooser from './ProjectChooser.svelte';
  import './draft-pane.css';

  const store = useWorkbench();
  const toaster = useToaster();
  const drafts = store.drafts;
  const files = new AttachmentsControl(store);
  const ctrl = new DraftControl(store, files);
  let inputEl = $state<HTMLTextAreaElement | undefined>();
  let boxEl = $state<HTMLDivElement | undefined>();

  // Files dropped from the desktop app arrive as paths, with the cursor's position to tell where they landed.
  $effect(() => {
    const box = boxEl;
    if (box === undefined) return;
    return attachDesktopFileDrop(globalThis, box, files.onDesktopDrop, files.onDesktopHover);
  });

  $effect(() => {
    const list = drafts.list;
    untrack(() => {
      files.pruneGoneDrafts(list);
    });
  });

  $effect(() => () => {
    files.dispose();
  });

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
      files.reset();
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
      <div
        class="eliv-dr-box"
        role="group"
        aria-label="New session"
        bind:this={boxEl}
        ondragover={files.onDragOver}
        ondragleave={files.onDragLeave}
        ondrop={files.onDrop}
      >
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
          onpaste={files.onPaste}
        ></textarea>

        <DraftAttachments {files} />
        <input
          class="eliv-dr-picker"
          type="file"
          multiple
          tabindex="-1"
          aria-hidden="true"
          bind:this={files.fileInput}
          onchange={files.onPicked}
        />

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

        {#if files.dragCount > 0 && files.takesFiles}
          <div class="eliv-dr-drop" aria-hidden="true">
            <span class="eliv-dr-drop-label"><Icon name="upload" />{attachDropLabel(files.dragCount)}</span>
          </div>
        {/if}
      </div>

      <div class="eliv-dr-foot">
        {#if ctrl.notice !== null}
          <span class="eliv-dr-notice" data-tone={ctrl.notice.tone} role="status">{ctrl.notice.text}</span>
          {#if ctrl.notice.action !== undefined}
            <Button variant="ghost" size="sm" onclick={ctrl.notice.action.act}>{ctrl.notice.action.label}</Button>
          {/if}
        {:else if files.notices.length > 0}
          <div class="eliv-dr-notices" role="status">
            {#each files.notices as notice, index (index)}
              <span class="eliv-dr-notice" data-tone={notice.tone}>{notice.text}</span>
            {/each}
          </div>
        {:else}
          <span class="eliv-dr-hint">
            <span class="eliv-dr-key">Enter</span> send
            <span class="eliv-dr-hint-sep" aria-hidden="true">·</span>
            <span class="eliv-dr-key">Shift+Enter</span> new line
            {#if files.takesFiles}
              <span class="eliv-dr-hint-sep" aria-hidden="true">·</span>
              {files.usage ?? 'Paste or drop files to attach'}
            {/if}
          </span>
        {/if}
      </div>
    {/if}
  </div>
</div>
