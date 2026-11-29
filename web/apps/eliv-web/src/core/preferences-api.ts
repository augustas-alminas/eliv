import { requestJson } from './api-transport';
import type {
  PreferencesPatch,
  PreferencesView,
  SessionUiServerPatch,
  SessionUiServerState,
  WorkbenchState,
  WorkbenchStatePatch,
} from './preferences-types';
import type { SessionView } from './types';

/** Daemon endpoints for Rust-owned user preferences, workbench UI state, and session attention. */
export class PreferencesApi {
  readonly #baseUrl: string;

  constructor(baseUrl: string) {
    this.#baseUrl = baseUrl;
  }

  getPreferences(): Promise<PreferencesView> {
    return requestJson<PreferencesView>(this.#baseUrl, '/api/preferences');
  }

  patchPreferences(patch: PreferencesPatch): Promise<PreferencesView> {
    return requestJson<PreferencesView>(this.#baseUrl, '/api/preferences', {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  getUiState(): Promise<WorkbenchState> {
    return requestJson<WorkbenchState>(this.#baseUrl, '/api/ui-state');
  }

  patchUiState(patch: WorkbenchStatePatch): Promise<WorkbenchState> {
    return requestJson<WorkbenchState>(this.#baseUrl, '/api/ui-state', {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  patchSessionUiState(sessionId: string, patch: SessionUiServerPatch): Promise<SessionUiServerState> {
    return requestJson<SessionUiServerState>(this.#baseUrl, `/api/sessions/${encodeURIComponent(sessionId)}/ui-state`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  ackSessionDone(sessionId: string): Promise<SessionView> {
    return requestJson<SessionView>(this.#baseUrl, `/api/sessions/${encodeURIComponent(sessionId)}/ack-done`, {
      method: 'POST',
      body: '{}',
    });
  }

  dismissCacheWarning(sessionId: string): Promise<SessionView> {
    return requestJson<SessionView>(
      this.#baseUrl,
      `/api/sessions/${encodeURIComponent(sessionId)}/dismiss-cache-warning`,
      {
        method: 'POST',
        body: '{}',
      },
    );
  }
}
