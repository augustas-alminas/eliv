/* oxlint-disable prefer-readonly-parameter-types -- a live rune store over the workbench, its API client and timers */
import type { ApiClient, CreateSessionInput } from './api';
import {
  type DraftHostData,
  type DraftWorking,
  EMPTY_WORKING,
  LAUNCH_PROMPT_MAX_CHARS,
  draftInputOf,
  initialWorking,
  profileForProjectSwitch,
  removeDraft,
  upsertDraft,
  withAttachment,
  withoutAttachment,
  workingOfDraft,
} from './draft-helpers';
import type { DraftAttachment, DraftRecord, DraftServerEvent } from './draft-types';
import type { MainView, ServerEvent, SessionView } from './types';

/** How long typing rests before a draft is saved. */
const SAVE_DELAY_MS = 500;

/** The workbench as the drafts store needs it. */
export interface DraftHost extends DraftHostData {
  view: MainView;
  activeSheet: string | null;
  createSession(input: CreateSessionInput): Promise<SessionView>;
}

/** A hold on the composer's draft while files are attached to it: kept even with no text until released. */
export interface AttachHold {
  readonly draftId: string;
  release(): void;
}

/** One draft while it is in the composer, or still being saved after it left: its ID once it has one. */
interface Slot {
  id: string | null;
  latest: DraftWorking;
  dirty: boolean;
  queued: boolean;
  /** Sent or discarded: nothing more is saved for it. */
  closed: boolean;
  /** Holds while files are on their way to it (`AttachHold`). */
  pins: number;
}

function slotFor(id: string | null, latest: DraftWorking): Slot {
  return { id, latest, dirty: false, queued: false, closed: false, pins: 0 };
}

/**
 * New sessions being composed. A draft exists on the daemon from its first words or file, and goes when it has
 * neither, when it is discarded and when it is sent; the composer's own copy (`working`) is what the person edits.
 */
export class DraftsStore {
  /** Saved drafts, the most recently edited first. */
  list = $state.raw<readonly DraftRecord[]>([]);
  working = $state.raw<DraftWorking>(EMPTY_WORKING);
  /** The saved draft in the composer; `null` while what is there has not been saved yet. */
  activeId = $state<string | null>(null);
  /** Rises when another draft is put in the composer: the editor loads `working` again. */
  openSeq = $state(0);
  /** Rises when the composer should take focus. */
  focusSeq = $state(0);
  sending = $state(false);
  error = $state<string | null>(null);
  saveFailed = $state(false);

  readonly #api: ApiClient;
  #slot = slotFor(null, EMPTY_WORKING);
  #sendingSlot: Slot | null = null;
  readonly #discardedIds = new Set<string>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #chain: Promise<void> = Promise.resolve();

  constructor(api: ApiClient) {
    this.#api = api;
  }

  readonly overLimit = $derived(Math.max(0, this.working.body.length - LAUNCH_PROMPT_MAX_CHARS));

  /** The files attached to the draft in the composer, as the daemon last reported them. */
  readonly activeAttachments = $derived.by((): readonly DraftAttachment[] => {
    const id = this.activeId;
    return id === null ? [] : (this.list.find((draft) => draft.id === id)?.attachments ?? []);
  });

  /** The daemon's list, at start and after a reconnect. A draft gone from it is kept in the composer as unsaved. */
  reset(list: readonly DraftRecord[]): void {
    this.list = list;
    if (this.#slot.id !== null && !list.some((draft) => draft.id === this.#slot.id)) this.#detach(this.#slot);
  }

  /** Applies a draft event from the daemon; `false` for any other event. */
  applyEvent(event: ServerEvent): event is DraftServerEvent {
    if (event.type === 'draft.upsert') {
      if (!this.#discardedIds.has(event.draft.id)) this.list = upsertDraft(this.list, event.draft);
      return true;
    }
    if (event.type !== 'draft.removed') return false;
    this.list = removeDraft(this.list, event.draft_id);
    if (this.#slot.id === event.draft_id && this.#sendingSlot !== this.#slot) {
      // Sent or discarded from another window: the composer starts over with the same choices (clearing subfolder).
      this.#slot.closed = true;
      this.#load(slotFor(null, { ...this.working, cwd: '', body: '' }));
    }
    return true;
  }

  /** Opens the composer on a new draft. Refreshes an untouched one when arriving from another view. */
  openFresh(host: DraftHost, projectId: string | null): void {
    const wasDraft = host.view === 'draft';
    this.#show(host);
    const untouched = this.#slot.id === null && this.#slot.pins === 0 && this.working.body === '';
    if (!untouched) {
      this.#load(slotFor(null, initialWorking(host, projectId)));
    } else if (!wasDraft || (projectId !== null && projectId !== this.working.projectId)) {
      this.#set(initialWorking(host, projectId));
    } else {
      this.ensureDefaults(host);
    }
    this.focusSeq += 1;
  }

  /** Opens a saved draft in the composer. */
  open(host: DraftHost, id: string): void {
    this.#show(host);
    const draft = this.list.find((item) => item.id === id);
    if (draft !== undefined && this.#slot.id !== id) this.#load(slotFor(id, workingOfDraft(draft)));
    this.focusSeq += 1;
  }

  /** Fills in a project and profile once the workbench has them, or when the chosen ones are gone. */
  ensureDefaults(host: DraftHostData): void {
    const { projectId, profile } = this.working;
    const projectGone = projectId === null || !host.projects.some((p) => p.id === projectId);
    const profileGone = profile === null || !host.profiles.some((p) => p.name === profile);
    if (!projectGone && !profileGone) return;
    const fresh = initialWorking(host, projectGone ? null : projectId);
    const nextProfile = profileGone ? fresh.profile : profile;
    // Nothing to choose from yet: writing the same values again would only wake whoever reads them.
    if (fresh.projectId === projectId && nextProfile === profile) return;
    this.#set({ ...this.working, projectId: fresh.projectId, profile: nextProfile });
  }

  edit(patch: Partial<DraftWorking>): void {
    if (this.sending) return;
    this.#set({ ...this.working, ...patch });
    this.#slot.dirty = true;
    this.error = null;
    clearTimeout(this.#timer);
    const slot = this.#slot;
    this.#timer = setTimeout(() => {
      this.#enqueue(slot);
    }, SAVE_DELAY_MS);
  }

  /** Another project: uses its explicit default profile when set, else keeps the current one if ready. */
  setProject(host: DraftHostData, projectId: string): void {
    if (projectId === this.working.projectId) return;
    const nextProfile = profileForProjectSwitch(host, projectId, this.working.profile);
    const changedProfile = nextProfile !== this.working.profile;
    const harness = host.profiles.find((p) => p.name === nextProfile)?.harness;
    const keepsEffort = harness === 'claude' || harness === 'codex' || harness === 'agy';
    this.edit({
      projectId,
      profile: nextProfile,
      cwd: '',
      ...(changedProfile ? { model: '', effort: keepsEffort ? this.working.effort : '' } : {}),
    });
  }

  /** Another profile: its models are its own, so the model returns to the default. */
  setProfile(host: DraftHostData, name: string): void {
    if (name === this.working.profile) return;
    const harness = host.profiles.find((p) => p.name === name)?.harness;
    const keepsEffort = harness === 'claude' || harness === 'codex' || harness === 'agy';
    this.edit({ profile: name, model: '', effort: keepsEffort ? this.working.effort : '' });
  }

  /** Removes a saved draft and returns it, so an Undo can put it back. Serialized onto the save chain. */
  async discard(id: string): Promise<DraftRecord | null> {
    const draft = this.list.find((item) => item.id === id) ?? null;
    this.#discardedIds.add(id);
    if (this.#slot.id === id) this.#startOver();
    this.list = removeDraft(this.list, id);
    const done = this.#chain.then(async () => {
      try {
        await this.#api.deleteDraft(id);
      } catch {
        // Already gone.
      } finally {
        this.#discardedIds.delete(id);
      }
    });
    this.#chain = done;
    await done;
    return draft;
  }

  /** Clears the composer; a draft saved for it is removed. */
  discardActive(): Promise<DraftRecord | null> {
    const id = this.#slot.id;
    if (id !== null) return this.discard(id);
    this.#startOver();
    return Promise.resolve(null);
  }

  /** Puts a discarded draft back, under a new ID. */
  async restore(draft: DraftRecord): Promise<DraftRecord> {
    const saved = await this.#api.saveDraft({
      project_id: draft.project_id,
      profile: draft.profile_name,
      model: draft.model,
      effort: draft.effort,
      cwd: draft.cwd,
      body: draft.body,
      editor_state: null,
    });
    this.list = upsertDraft(this.list, saved);
    return saved;
  }

  /** Starts the session: with the text as its first prompt, or bare when there is none. */
  async send(host: DraftHost): Promise<void> {
    const slot = this.#slot;
    const draft = slot.latest;
    if (this.sending || draft.projectId === null || draft.profile === null || this.overLimit > 0) return;
    this.sending = true;
    this.#sendingSlot = slot;
    this.error = null;
    clearTimeout(this.#timer);
    try {
      const prompt = draft.body.trim();
      const isPull = host.profiles.find((p) => p.name === draft.profile)?.harness === 'pi';
      // Pi collects its prompt after spawn: persist a brand-new draft first so an early exit never loses it.
      if (prompt !== '' && slot.id === null && isPull) this.#enqueue(slot);
      // A save in flight settles first, so a draft created a moment ago is known by its ID.
      await this.#chain;
      await host.createSession({
        project_id: draft.projectId,
        profile: draft.profile,
        ...(draft.model === '' ? {} : { model: draft.model }),
        ...(draft.effort === '' ? {} : { effort: draft.effort }),
        ...(draft.cwd.trim() === '' ? {} : { cwd: draft.cwd.trim() }),
        ...(prompt === '' ? {} : { prompt }),
        ...(slot.id === null ? {} : { draft_id: slot.id }),
      });
      slot.closed = true;
      if (slot.id !== null) this.list = removeDraft(this.list, slot.id);
      if (this.#slot === slot) this.#load(slotFor(null, { ...draft, cwd: '', body: '' }));
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'Failed to start session';
      if (slot.dirty) this.#enqueue(slot);
    } finally {
      if (this.#sendingSlot === slot) this.#sendingSlot = null;
      this.sending = false;
    }
  }

  /** Saves the draft even with no text so files can be attached, and keeps it until released; `null` if it can't. */
  async holdForAttachments(): Promise<AttachHold | null> {
    const slot = this.#slot;
    if (draftInputOf(slot.latest) === null) return null;
    slot.pins += 1;
    const release = (): void => {
      slot.pins -= 1;
      this.#recheck(slot);
    };
    if (slot.id === null) {
      clearTimeout(this.#timer);
      slot.dirty = true;
      this.#enqueue(slot);
    }
    await this.#chain;
    if (slot.closed || slot.id === null) {
      release();
      return null;
    }
    return { draftId: slot.id, release };
  }

  /** Records a file the daemon just attached, ahead of its own event. */
  noteAttachment(draftId: string, attachment: DraftAttachment): void {
    this.list = withAttachment(this.list, draftId, attachment);
  }

  /** Forgets a removed file; a draft left with neither text nor files then goes. */
  dropAttachment(draftId: string, attachmentId: string): void {
    this.list = withoutAttachment(this.list, draftId, attachmentId);
    if (this.#slot.id === draftId) this.#recheck(this.#slot);
  }

  /** Resolves once every save asked for so far has finished. */
  async settled(): Promise<void> {
    clearTimeout(this.#timer);
    this.#enqueue(this.#slot);
    await this.#chain;
  }

  #show(host: DraftHost): void {
    host.view = 'draft';
    if (host.activeSheet === 'rail') host.activeSheet = null;
  }

  #set(next: DraftWorking): void {
    this.#slot.latest = next;
    this.working = next;
  }

  /** Puts another draft in the composer; what was there is saved on its way out. */
  #load(slot: Slot): void {
    clearTimeout(this.#timer);
    this.#enqueue(this.#slot);
    this.#slot = slot;
    this.working = slot.latest;
    this.activeId = slot.id;
    this.error = null;
    this.saveFailed = false;
    this.openSeq += 1;
  }

  /** The composer empties and keeps its choices; nothing more is saved for what was in it. */
  #startOver(): void {
    this.#slot.closed = true;
    this.#load(slotFor(null, { ...this.working, cwd: '', body: '' }));
  }

  /** The draft is no longer on the daemon: the composer keeps the text as unsaved. */
  #detach(slot: Slot): void {
    slot.id = null;
    slot.dirty = slot.latest.body.trim() !== '';
    if (slot === this.#slot) this.activeId = null;
  }

  /** Whether a draft with no text stays: while files are on their way to it, or it has some. */
  #keeps(slot: Slot): boolean {
    if (slot.pins > 0) return true;
    return slot.id !== null && (this.list.find((draft) => draft.id === slot.id)?.attachments.length ?? 0) > 0;
  }

  /** Saves again, so a draft left with no text, no files and no hold is removed. */
  #recheck(slot: Slot): void {
    if (slot.closed || slot.latest.body.trim() !== '' || this.#keeps(slot)) return;
    slot.dirty = true;
    this.#enqueue(slot);
  }

  #enqueue(slot: Slot): void {
    if (slot.queued || slot.closed || !slot.dirty) return;
    slot.queued = true;
    this.#chain = this.#chain.then(() => this.#save(slot));
  }

  async #save(slot: Slot): Promise<void> {
    slot.queued = false;
    if (slot.closed || !slot.dirty || (slot.id !== null && this.#discardedIds.has(slot.id))) return;
    slot.dirty = false;
    const input = draftInputOf(slot.latest);
    try {
      if (input === null || (input.body.trim() === '' && !this.#keeps(slot))) {
        // A draft with no text and no files is not kept: it leaves the rail until something is added again.
        const id = slot.id;
        if (id === null) return;
        this.#detach(slot);
        slot.dirty = false;
        this.list = removeDraft(this.list, id);
        await this.#api.deleteDraft(id);
        return;
      }
      const created = slot.id === null;
      const saved = await this.#api.saveDraft(input, slot.id ?? undefined);
      if (slot.closed) {
        // Sent or discarded while this was on its way: a draft just created would be left behind.
        if (created) await this.#api.deleteDraft(saved.id);
        return;
      }
      if (this.#discardedIds.has(saved.id)) return;
      slot.id = saved.id;
      this.list = upsertDraft(this.list, saved);
      if (slot === this.#slot) {
        this.activeId = saved.id;
        this.saveFailed = false;
      }
    } catch (err) {
      if (slot.id !== null && this.#discardedIds.has(slot.id)) return;
      // Gone on the daemon (discarded elsewhere): the next save creates it again.
      if (err instanceof Error && /not found/iu.test(err.message)) slot.id = null;
      slot.dirty = true;
      if (slot === this.#slot) {
        this.activeId = slot.id;
        this.saveFailed = true;
      }
    }
  }
}
