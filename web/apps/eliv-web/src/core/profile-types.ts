import type { HarnessKind, HookMode } from './types';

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
  readonly resolved_path?: string;
  readonly version?: string;
  readonly supports_update?: boolean;
  readonly is_batch_shim?: boolean;
  readonly hook_mode: HookMode;
  readonly supports_import: boolean;
  readonly supports_usage?: boolean;
  readonly supports_delegation: boolean;
  readonly allow_delegation: boolean;
  readonly model: string | null;
  readonly models?: readonly string[];
  readonly effort: string | null;
  readonly config_dir?: string;
  readonly cache_warning?: CacheWarningRule;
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
  readonly config_dir?: string;
  readonly available: boolean;
  readonly resolved_path?: string;
  readonly version?: string;
  readonly supports_update?: boolean;
  readonly is_batch_shim: boolean;
  readonly hook_mode: HookMode;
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
  readonly version?: string;
  readonly is_batch_shim: boolean;
}

export type ProfileUpdateState = 'running' | 'succeeded' | 'failed' | 'cancelled';

export interface ProfileUpdateView {
  readonly run_id: string;
  readonly pty_id: string;
  readonly profile_name: string;
  readonly profile_label: string;
  readonly harness: HarnessKind;
  readonly binary_path: string;
  readonly shared_profiles: readonly string[];
  readonly command_display: string;
  readonly state: ProfileUpdateState;
  readonly version_before?: string;
  readonly version_after?: string;
  readonly warning?: string;
  readonly exit_code?: number;
  readonly started_at: number;
  readonly finished_at?: number;
}

export interface ProfileVersionUpdate {
  readonly name: string;
  readonly resolved_path?: string;
  readonly version?: string;
}

export interface RefreshVersionsResponse {
  readonly versions: Readonly<Record<string, string | null>>;
  readonly probing: readonly string[];
}

export type ProfileUpdateServerEvent =
  | { readonly type: 'profile.versions_updated'; readonly updates: readonly ProfileVersionUpdate[] }
  | { readonly type: 'profile.update_changed'; readonly update: ProfileUpdateView };
