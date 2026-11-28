import type { HarnessKind, HookMode } from './types';

export type ProfileSource = 'db' | 'config';

export interface CacheWarningRule {
  readonly warn_after_mins: number;
  readonly expire_after_mins: number;
  readonly notify: boolean;
}

export interface ProfilePublic {
  readonly name: string;
  readonly harness: HarnessKind;
  readonly label: string;
  readonly binary: string;
  readonly badge?: string;
  readonly available: boolean;
  readonly is_batch_shim?: boolean;
  readonly hook_mode: HookMode;
  readonly supports_import: boolean;
  readonly supports_delegation: boolean;
  readonly allow_delegation: boolean;
  readonly model: string | null;
  readonly models?: readonly string[];
  readonly effort: string | null;
  readonly config_dir?: string;
  readonly cache_warning?: CacheWarningRule;
  readonly source?: ProfileSource;
}

export interface ProfileDetails {
  readonly name: string;
  readonly harness: HarnessKind;
  readonly label: string;
  readonly binary: string;
  readonly badge?: string;
  readonly env: Readonly<Record<string, string>>;
  readonly interactive_args: readonly string[];
  readonly delegate_args: readonly string[];
  readonly allow_delegation: boolean | null;
  readonly supports_delegation: boolean;
  readonly effective_allow_delegation: boolean;
  readonly model: string | null;
  readonly models: readonly string[];
  readonly effort: string | null;
  readonly cache_warning?: CacheWarningRule;
  readonly effective_cache_warning?: CacheWarningRule;
  readonly config_dir?: string;
  readonly available: boolean;
  readonly is_batch_shim: boolean;
  readonly hook_mode: HookMode;
  readonly source: ProfileSource;
}

export interface ProfilePreset {
  readonly id: string;
  readonly harness: HarnessKind;
  readonly label: string;
  readonly binary: string;
  readonly detected: boolean;
  readonly resolved_path?: string;
  readonly already_configured: boolean;
  readonly supports_delegation: boolean;
  readonly default_allow_delegation: boolean;
  readonly delegate_args: readonly string[];
}

export interface CheckBinaryResponse {
  readonly available: boolean;
  readonly resolved_path?: string;
  readonly is_batch_shim: boolean;
}
