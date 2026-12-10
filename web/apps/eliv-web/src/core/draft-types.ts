/** A file attached to a draft, kept by the daemon in the draft's own folder until its session is settled. */
export interface DraftAttachment {
  readonly id: string;
  /** The file's name in that folder: what the session sees. */
  readonly name: string;
  readonly size: number;
  readonly mime: string | null;
  readonly created_at: number;
}

/** What copying dropped desktop files did: the ones attached, and each path refused with why. */
export interface AttachPathsResult {
  readonly added: readonly DraftAttachment[];
  readonly refused: readonly { readonly path: string; readonly reason: string }[];
}

/** A new session being composed: the prompt so far and where it will start. It has no terminal until it is sent. */
export interface DraftRecord {
  readonly id: string;
  readonly project_id: string;
  readonly profile_name: string;
  readonly model: string | null;
  readonly effort: string | null;
  /** A subfolder or worktree to start in; `null` starts at the project root. */
  readonly cwd: string | null;
  /** The prompt as Markdown: what the harness receives. */
  readonly body: string;
  /** The composer's own document as JSON, so the editor reopens as it was left. */
  readonly editor_state: string | null;
  readonly created_at: number;
  readonly updated_at: number;
  /** Files attached so far, in the order they were added. */
  readonly attachments: readonly DraftAttachment[];
}

/** What a draft is created with, and what a change sends (every key, as the composer holds it). */
export interface DraftInput {
  readonly project_id: string;
  readonly profile: string;
  readonly model: string | null;
  readonly effort: string | null;
  readonly cwd: string | null;
  readonly body: string;
  readonly editor_state: string | null;
}

export type DraftServerEvent =
  | { readonly type: 'draft.upsert'; readonly draft: DraftRecord }
  /** Discarded, or sent: `session_id` then names the session that took its place. */
  | { readonly type: 'draft.removed'; readonly draft_id: string; readonly session_id?: string };
