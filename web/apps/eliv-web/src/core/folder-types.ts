export interface FolderRequest {
  readonly paths: readonly string[];
  readonly start: string;
  readonly onselect: (path: string) => Promise<boolean>;
}

export interface ProjectFolder {
  readonly root: string;
  readonly access: 'inherit' | 'workspace';
  readonly instructions: string | null;
  readonly skills: string | null;
}

export interface FolderInfo {
  readonly root: string;
  readonly guides: readonly string[];
  readonly skills: readonly { readonly path: string; readonly count: number }[];
  readonly warnings: readonly string[];
}

export interface ContextReport {
  readonly root: string;
  readonly feature: 'access' | 'instructions' | 'skills' | 'launch';
  readonly readiness: 'ready' | 'needs_action' | 'unavailable' | 'conflict';
  readonly delivery: 'native' | 'provider_supplied' | 'index_only' | 'none';
  readonly detail: string;
}
