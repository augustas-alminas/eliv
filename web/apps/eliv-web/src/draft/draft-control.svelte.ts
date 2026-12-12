/* oxlint-disable prefer-readonly-parameter-types -- reads the live WorkbenchStore and drives its drafts */
import type { IconName, MenuEntry, Toaster } from 'veil-ui';
import {
  canRestoreDiscardedDraft,
  discardDraftMessage,
  effortChoicesFrom,
  modelChoicesForProfile,
  pickDraftHeading,
  type EffortChoice,
  type ModelChoice,
  type ProfilePublic,
  type ProjectRecord,
  type WorkbenchStore,
} from '$core';
import type { AttachmentsControl } from './attachments-control.svelte';

export interface DraftNotice {
  readonly tone: 'fail' | 'warn';
  readonly text: string;
  /** Where the fix is, when it is one click away. */
  readonly action?: { readonly label: string; readonly act: () => void };
}

/** The draft composer's view of the workbench: what is chosen, whether it can start, and what stands in the way. */
export class DraftControl {
  readonly #store: WorkbenchStore;
  readonly #files: AttachmentsControl;
  /** The subfolder field is open; resets whenever another draft is loaded. */
  cwdOpen = $state(false);
  /** Rotating heading above the composer; stays fixed while editing a draft. */
  heading = $state(pickDraftHeading());

  constructor(store: WorkbenchStore, files: AttachmentsControl) {
    this.#store = store;
    this.#files = files;
  }

  readonly working = $derived.by(() => this.#store.drafts.working);
  readonly project = $derived.by((): ProjectRecord | undefined =>
    this.working.projectId === null ? undefined : this.#store.projectById.get(this.working.projectId),
  );
  readonly profile = $derived.by((): ProfilePublic | undefined =>
    this.#store.profiles.find((p) => p.name === this.working.profile),
  );
  readonly ready = $derived.by(
    (): boolean =>
      this.project !== undefined &&
      this.profile !== undefined &&
      this.#store.isProfileReadyForProject(this.project.id, this.profile),
  );
  /** A plain shell takes no prompt, no model and no effort. */
  readonly takesPrompt = $derived(this.profile !== undefined && this.profile.harness !== 'shell');
  readonly canChooseEffort = $derived(
    this.ready &&
      (this.profile?.harness === 'claude' || this.profile?.harness === 'codex' || this.profile?.harness === 'agy'),
  );
  readonly hasText = $derived(this.working.body.trim() !== '');
  /** Text or files: what makes the session start with a first prompt rather than bare. */
  readonly hasContent = $derived.by((): boolean => this.hasText || this.#files.hasFiles);
  readonly showCwd = $derived(this.cwdOpen || this.working.cwd !== '');
  readonly efforts = $derived.by((): readonly EffortChoice[] => effortChoicesFrom(this.#store.termPrefs.modelCatalog));
  readonly models = $derived.by((): readonly ModelChoice[] =>
    modelChoicesForProfile(this.profile, this.#store.termPrefs.recentModels, this.#store.termPrefs.modelCatalog),
  );
  readonly canSend = $derived.by((): boolean => {
    const drafts = this.#store.drafts;
    const idle = !drafts.sending && !this.#files.busy && drafts.overLimit === 0;
    return this.ready && idle && (this.takesPrompt || !this.hasContent);
  });
  readonly showSendButton = $derived.by(
    (): boolean => !this.takesPrompt || this.hasContent || this.#store.drafts.sending,
  );
  readonly sendIcon = $derived<IconName>(this.hasContent && this.takesPrompt ? 'arrow-up' : 'terminal');
  readonly sendLabel = $derived(this.hasContent && this.takesPrompt ? 'Start session' : 'Open terminal');

  /**
   * `Claude Opus · High`, `Pi · sonnet`: the profile, the model when one was picked, the effort when one was picked.
   * A model whose name already says the profile's (`Claude Opus`) stands for both.
   */
  readonly profileLabel = $derived.by((): string => {
    const profile = this.profile;
    if (profile === undefined) return 'Choose profile';
    const picked = this.models.find((m) => m.value === this.working.model)?.label ?? this.working.model;
    const model = this.working.model === '' ? (profile.model ?? '') : picked;
    const effort = this.efforts.find((e) => e.value === this.working.effort);
    const namesProfile = model.toLowerCase().startsWith(profile.label.toLowerCase());
    const parts = namesProfile ? [model] : [profile.label, model];
    if (this.working.effort !== '' && effort !== undefined) parts.push(effort.label);
    return parts.filter((part) => part !== '').join(' · ');
  });

  /** What stops the session from starting, the most pressing first; `null` when nothing does. */
  readonly notice = $derived.by((): DraftNotice | null => {
    const drafts = this.#store.drafts;
    const { project, profile } = this;
    if (drafts.error !== null) return { tone: 'fail', text: drafts.error };
    if (drafts.overLimit > 0) {
      return {
        tone: 'fail',
        text: `${drafts.overLimit.toLocaleString()} characters over the limit a session starts with.`,
      };
    }
    if (project === undefined || profile === undefined) return null;
    if (!profile.available) return { tone: 'warn', text: `${profile.label} is not installed (${profile.binary}).` };
    if (!this.ready) {
      return {
        tone: 'warn',
        text: `${profile.label} hooks are not enabled for ${project.name}.`,
        action: {
          label: 'Project settings',
          act: () => {
            this.#store.openSettings('projects', project.id);
          },
        },
      };
    }
    if (!this.takesPrompt && this.#files.hasFiles) {
      return { tone: 'warn', text: `${profile.label} takes no attachments. Remove them, or pick another profile.` };
    }
    if (!this.takesPrompt && this.hasText) {
      return { tone: 'warn', text: `${profile.label} takes no prompt. Clear the text, or pick another profile.` };
    }
    if (drafts.saveFailed) return { tone: 'warn', text: 'This draft is not saved yet. It will be on the next change.' };
    return null;
  });

  send = (): void => {
    if (this.canSend) void this.#store.drafts.send(this.#store);
  };

  onInputKey = (event: KeyboardEvent): void => {
    if (event.key !== 'Enter' || event.isComposing) return;
    if (event.ctrlKey || event.metaKey || (!event.shiftKey && !event.altKey)) {
      event.preventDefault();
      this.send();
    }
  };

  /** Resets transient composer state when another draft or a fresh draft loads. */
  onDraftSwitched(): void {
    this.cwdOpen = false;
    this.heading = pickDraftHeading(undefined, this.heading);
  }

  resizeInput(el: HTMLTextAreaElement | undefined): void {
    if (el === undefined) return;
    el.style.height = 'auto';
    el.style.height = `${String(el.scrollHeight)}px`;
  }

  focusInput(el: HTMLTextAreaElement | undefined): void {
    if (el === undefined) return;
    el.focus();
    const len = el.value.length;
    el.setSelectionRange(len, len);
  }

  setCwd(value: string): void {
    this.#store.drafts.edit({ cwd: value });
  }

  /** Empties the composer; a saved draft goes with an Undo. */
  discard(toaster: Toaster): void {
    const drafts = this.#store.drafts;
    this.cwdOpen = false;
    void drafts.discardActive().then((removed) => {
      if (removed === null) return;
      const message = discardDraftMessage(removed);
      if (!canRestoreDiscardedDraft(removed)) {
        toaster.show(message);
        return;
      }
      toaster.show(message, {
        label: 'Undo',
        act: () => {
          void drafts.restore(removed).then((restored) => {
            drafts.open(this.#store, restored.id);
          });
        },
      });
    });
  }

  /** The `+` menu: attaching files, where the session starts, importing instead, and discarding. */
  menuEntries(toaster: Toaster): readonly MenuEntry[] {
    const store = this.#store;
    const project = this.project;
    const entries: MenuEntry[] = [];
    if (this.takesPrompt) entries.push({ label: 'Attach files…', icon: 'upload', act: this.#files.pick });
    if (this.takesPrompt && !this.hasContent) {
      entries.push({
        label: 'Open bare terminal',
        icon: 'terminal',
        ...(this.canSend ? {} : { disabled: true }),
        act: this.send,
      });
    }
    entries.push({
      label: this.showCwd ? 'Start at the project root' : 'Start in a subfolder…',
      icon: 'folder-open',
      act: () => {
        const shown = this.showCwd;
        if (shown) this.setCwd('');
        this.cwdOpen = !shown;
      },
    });
    if (project !== undefined && store.profiles.some((p) => p.supports_import)) {
      entries.push({
        label: 'Import existing sessions…',
        icon: 'download',
        act: () => {
          store.openImportSessions(project.id);
        },
      });
    }
    entries.push('separator', {
      label: 'Discard draft',
      icon: 'trash',
      danger: true,
      ...(this.hasContent ? {} : { disabled: true }),
      act: () => {
        this.discard(toaster);
      },
    });
    return entries;
  }
}
