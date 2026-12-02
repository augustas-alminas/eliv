import { requestJson, requestVoid } from './api-transport';
import type { ProfileUpdateView, RefreshVersionsResponse } from './profile-types';

/** Daemon endpoints for non-blocking profile CLI version checks and ephemeral update PTYs. */
export class ProfileUpdatesApi {
  readonly #baseUrl: string;

  constructor(baseUrl: string) {
    this.#baseUrl = baseUrl;
  }

  refreshVersions(force = false): Promise<RefreshVersionsResponse> {
    return requestJson<RefreshVersionsResponse>(
      this.#baseUrl,
      `/api/profiles/versions/refresh?force=${String(force)}`,
      { method: 'POST', body: '{}' },
    );
  }

  list(): Promise<readonly ProfileUpdateView[]> {
    return requestJson<readonly ProfileUpdateView[]>(this.#baseUrl, '/api/profile-updates');
  }

  start(name: string, size?: { readonly cols: number; readonly rows: number }): Promise<ProfileUpdateView> {
    return requestJson<ProfileUpdateView>(this.#baseUrl, `/api/profiles/${encodeURIComponent(name)}/update`, {
      method: 'POST',
      body: JSON.stringify(size ?? {}),
    });
  }

  cancel(runId: string): Promise<ProfileUpdateView> {
    return requestJson<ProfileUpdateView>(this.#baseUrl, `/api/profile-updates/${encodeURIComponent(runId)}/cancel`, {
      method: 'POST',
      body: '{}',
    });
  }

  dismiss(runId: string): Promise<void> {
    return requestVoid(this.#baseUrl, `/api/profile-updates/${encodeURIComponent(runId)}`, {
      method: 'DELETE',
    });
  }
}
