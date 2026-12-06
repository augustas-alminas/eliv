import { attachmentsLabel } from './draft-attachments';
import type { DraftAttachment, DraftInput, DraftRecord } from './draft-types';
import type { ProfilePublic, ProjectRecord, SessionView } from './types';

/** The longest prompt a session starts with, in UTF-16 units; the daemon enforces the same number. */
export const LAUNCH_PROMPT_MAX_CHARS = 24_000;

const TITLE_MAX = 60;

/** A draft's name in the rail: its first line that says something, without Markdown marks. */
export function draftTitle(body: string): string | null {
  const line = body
    .split('\n')
    .map((raw) => raw.trim())
    .find((raw) => /[\p{L}\p{N}]/u.test(raw) && !raw.startsWith('```'));
  if (line === undefined) return null;
  const unmarked = line
    .replace(/^[#>\-*+\s]+/u, '')
    .replace(/^\d+\.\s+/u, '')
    .replaceAll(/\*\*|__|`/gu, '');
  const collapsed = unmarked.split(/\s+/u).filter(Boolean).join(' ');
  if (collapsed === '') return null;
  const chars = Array.from(collapsed);
  return chars.length > TITLE_MAX ? `${chars.slice(0, TITLE_MAX).join('').trimEnd()}...` : collapsed;
}

const GENERAL_HEADINGS: readonly string[] = [
  'What are we building?',
  'Where should we start?',
  'What are you working on?',
  "What's next?",
  'What needs fixing?',
  'What are we tackling?',
  'Ready when you are.',
  'Start a new thread.',
];

function timeOfDayHeadings(hour: number): readonly string[] {
  if (hour >= 5 && hour < 12) return ["Good morning. What's first?", 'Morning. What are we building?'];
  if (hour >= 12 && hour < 18) return ['What are we working on?', "What's on the list?"];
  if (hour >= 18 && hour < 23) return ["Good evening. What's next?", 'One more task?'];
  return ["Late session. What's the plan?", "Quiet hours. What's next?"];
}

/** Picks a varied composer heading for the current time of day, avoiding repeating `previous`. */
export function pickDraftHeading(
  hour: number = new Date().getHours(),
  previous?: string,
  random: () => number = Math.random,
): string {
  const pool = [...GENERAL_HEADINGS, ...timeOfDayHeadings(hour)];
  const candidates = previous === undefined ? pool : pool.filter((line) => line !== previous);
  const choices = candidates.length > 0 ? candidates : pool;
  const index = Math.floor(Math.min(0.999_999, Math.max(0, random())) * choices.length);
  return choices[index] ?? GENERAL_HEADINGS[0] ?? 'What are we building?';
}

/** What the composer holds for the draft in it. Empty strings mean "the default" for model, effort and subfolder. */
export interface DraftWorking {
  readonly projectId: string | null;
  readonly profile: string | null;
  readonly model: string;
  readonly effort: string;
  readonly cwd: string;
  /** The prompt text, sent verbatim as Markdown / plain text. */
  readonly body: string;
}

export const EMPTY_WORKING: DraftWorking = {
  projectId: null,
  profile: null,
  model: '',
  effort: '',
  cwd: '',
  body: '',
};

/** What choosing a draft's defaults reads from the workbench. */
export interface DraftHostData {
  readonly projects: readonly ProjectRecord[];
  readonly profiles: readonly ProfilePublic[];
  readonly selectedSession: SessionView | undefined;
  readonly sessions?: readonly SessionView[] | undefined;
  /** The project most recently launched from the composer (stored in daemon preferences). */
  readonly lastProjectId?: string | null | undefined;
  readonly isProfileReadyForProject: (projectId: string, profile: ProfilePublic) => boolean;
}

function mostRecentSessionProject(sessions: readonly SessionView[] | undefined): string | null {
  let latest: SessionView | undefined;
  for (const session of sessions ?? []) {
    if (latest === undefined || session.last_activity_at > latest.last_activity_at) latest = session;
  }
  return latest?.project_id ?? null;
}

/** The profile a new draft in `project` starts with: the project's own default when it is ready, else the first ready. */
export function defaultProfileFor(host: DraftHostData, project: ProjectRecord | undefined): string | null {
  const first = host.profiles[0]?.name ?? null;
  if (project === undefined) return first;
  const ready = (profile: ProfilePublic): boolean => host.isProfileReadyForProject(project.id, profile);
  const preferred = host.profiles.find((p) => p.name === project.default_profile && ready(p));
  return (preferred ?? host.profiles.find((p) => ready(p)))?.name ?? first;
}

/** Profile to pick when switching a draft to `projectId`: its explicit ready default wins, else keep `currentProfile`. */
export function profileForProjectSwitch(
  host: DraftHostData,
  projectId: string,
  currentProfile: string | null,
): string | null {
  const project = host.projects.find((p) => p.id === projectId);
  const ready = (profile: ProfilePublic): boolean => host.isProfileReadyForProject(projectId, profile);
  if (project?.default_profile !== null && project?.default_profile !== undefined) {
    const explicit = host.profiles.find((p) => p.name === project.default_profile && ready(p));
    if (explicit !== undefined) return explicit.name;
  }
  const current = host.profiles.find((p) => p.name === currentProfile && ready(p));
  return current?.name ?? defaultProfileFor(host, project);
}

/**
 * A new draft's choices: explicit project, else the open session's project, else the last used project (persisted or
 * most recently active session), else the first project — paired with that project's default profile.
 */
export function initialWorking(host: DraftHostData, projectId: string | null): DraftWorking {
  const byId = (id: string | null | undefined): ProjectRecord | undefined => host.projects.find((p) => p.id === id);
  const project =
    byId(projectId) ??
    byId(host.selectedSession?.project_id) ??
    byId(host.lastProjectId) ??
    byId(mostRecentSessionProject(host.sessions)) ??
    host.projects[0];
  return { ...EMPTY_WORKING, projectId: project?.id ?? null, profile: defaultProfileFor(host, project) };
}

export function workingOfDraft(draft: DraftRecord): DraftWorking {
  return {
    projectId: draft.project_id,
    profile: draft.profile_name,
    model: draft.model ?? '',
    effort: draft.effort ?? '',
    cwd: draft.cwd ?? '',
    body: draft.body,
  };
}

function orNull(value: string): string | null {
  return value.trim() === '' ? null : value.trim();
}

/** The request that saves the composer's copy, or `null` while it has no project or profile to be saved under. */
export function draftInputOf(working: DraftWorking): DraftInput | null {
  if (working.projectId === null || working.profile === null) return null;
  return {
    project_id: working.projectId,
    profile: working.profile,
    model: orNull(working.model),
    effort: orNull(working.effort),
    cwd: orNull(working.cwd),
    body: working.body,
    editor_state: null,
  };
}

/**
 * The list with `draft` in it, the most recently edited first. A copy older than the one held is ignored: a save's
 * reply can arrive after the event of a file attached while it was on its way.
 */
export function upsertDraft(list: readonly DraftRecord[], draft: DraftRecord): readonly DraftRecord[] {
  const held = list.find((item) => item.id === draft.id);
  if (held !== undefined && held.updated_at > draft.updated_at) return list;
  return [draft, ...list.filter((item) => item.id !== draft.id)].toSorted((a, b) => b.updated_at - a.updated_at);
}

export function removeDraft(list: readonly DraftRecord[], id: string): readonly DraftRecord[] {
  return list.some((item) => item.id === id) ? list.filter((item) => item.id !== id) : list;
}

/** The list with `attachment` added to its draft, unless it is there already. */
export function withAttachment(
  list: readonly DraftRecord[],
  draftId: string,
  attachment: DraftAttachment,
): readonly DraftRecord[] {
  return list.map((draft) =>
    draft.id !== draftId || draft.attachments.some((a) => a.id === attachment.id)
      ? draft
      : {
          ...draft,
          updated_at: Math.max(draft.updated_at, attachment.created_at),
          attachments: [...draft.attachments, attachment],
        },
  );
}

/** The list without one of a draft's attachments. */
export function withoutAttachment(
  list: readonly DraftRecord[],
  draftId: string,
  attachmentId: string,
): readonly DraftRecord[] {
  return list.map((draft) =>
    draft.id === draftId ? { ...draft, attachments: draft.attachments.filter((a) => a.id !== attachmentId) } : draft,
  );
}

/** What a draft is called where it has no text to be named after. */
export const UNTITLED_DRAFT = 'Untitled draft';

/** A draft's name in the rail: its text's first line, else its files, else `Untitled draft`. */
export function draftLabel(draft: Pick<DraftRecord, 'body' | 'attachments'>): string {
  return draftTitle(draft.body) ?? attachmentsLabel(draft.attachments) ?? UNTITLED_DRAFT;
}

/** Whether Undo can restore a discarded draft (files are deleted with it, so attachment-only drafts cannot be undone). */
export function canRestoreDiscardedDraft(draft: Pick<DraftRecord, 'body'>): boolean {
  return draft.body.trim() !== '';
}

/** Toast copy after discarding a draft, noting when its attachments were removed and will not return on Undo. */
export function discardDraftMessage(draft: Pick<DraftRecord, 'body' | 'attachments'>): string {
  if (draft.attachments.length === 0 || !canRestoreDiscardedDraft(draft)) return 'Draft discarded';
  return 'Draft discarded (attachments were removed)';
}

/** The drafts the rail shows: of the filtered project, matching the search in their text or project name. */
export function filterDrafts(
  list: readonly DraftRecord[],
  projectFilter: string | null,
  query: string,
  projectNameFor: (projectId: string) => string | undefined,
): readonly DraftRecord[] {
  const needle = query.trim().toLowerCase();
  return list.filter((draft) => {
    if (projectFilter !== null && draft.project_id !== projectFilter) return false;
    if (needle === '') return true;
    const project = projectNameFor(draft.project_id)?.toLowerCase() ?? '';
    return draft.body.toLowerCase().includes(needle) || project.includes(needle);
  });
}
