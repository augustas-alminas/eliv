import type { HarnessKind } from './types';

export type TranscriptRole = 'user' | 'assistant' | 'system';

export type TranscriptBlock =
  | { readonly kind: 'text'; readonly text: string }
  | { readonly kind: 'thinking'; readonly text: string }
  | {
      readonly kind: 'tool_call';
      readonly id: string | null;
      readonly name: string;
      readonly summary: string | null;
      readonly args: unknown;
    }
  | {
      readonly kind: 'tool_result';
      readonly call_id: string | null;
      readonly name: string | null;
      readonly output: string;
      readonly is_error: boolean;
      readonly truncated: boolean;
    }
  | { readonly kind: 'notice'; readonly text: string }
  | { readonly kind: 'command'; readonly name: string; readonly args?: string }
  | CompactionBlock;

/** Where the harness compacted the conversation; every provider maps its own marker onto this. */
export interface CompactionBlock {
  readonly kind: 'compaction';
  readonly summary?: string;
  readonly trigger?: string;
  readonly tokens_before?: number;
  readonly tokens_after?: number;
}

export interface TranscriptItem {
  readonly id: string;
  readonly role: TranscriptRole;
  readonly timestamp: string | null;
  readonly model: string | null;
  readonly blocks: readonly TranscriptBlock[];
}

export interface TranscriptDocument {
  readonly session_id: string;
  readonly harness: HarnessKind;
  readonly native_session_id: string | null;
  readonly source_path: string | null;
  readonly model: string | null;
  readonly suggested_title: string | null;
  readonly total_input_tokens: number;
  readonly total_output_tokens: number;
  readonly total_cache_read_tokens?: number;
  readonly total_cache_write_tokens?: number;
  readonly total_items: number;
  readonly start_index: number;
  readonly has_more: boolean;
  readonly items: readonly TranscriptItem[];
}
