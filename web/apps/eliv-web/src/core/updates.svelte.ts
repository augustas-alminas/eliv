import { checkDesktopUpdate, installDesktopUpdate, isDesktopHost, type DesktopUpdateCheck } from './desktop';

const STARTUP_CHECK_DELAY_MS = 15_000;
const PERIODIC_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

export class DesktopUpdateStore {
  status = $state<'idle' | 'checking' | 'up_to_date' | 'available' | 'unconfigured' | 'installing' | 'error'>('idle');
  currentVersion = $state('');
  availableVersion = $state<string | null>(null);
  releaseDate = $state<string | null>(null);
  releaseNotes = $state<string | null>(null);
  error = $state<string | null>(null);
  lastCheckedAt = $state<number | null>(null);

  readonly hasUpdate = $derived(this.status === 'available' && this.availableVersion !== null);

  async check(silent = false): Promise<DesktopUpdateCheck | null> {
    if (!isDesktopHost() || this.status === 'checking' || this.status === 'installing') return null;
    if (!silent) {
      this.status = 'checking';
      this.error = null;
    }
    try {
      const result = await checkDesktopUpdate();
      this.currentVersion = result.current_version;
      this.lastCheckedAt = Date.now();
      this.error = null;
      if (result.status === 'available' && result.version !== undefined) {
        this.status = 'available';
        this.availableVersion = result.version;
        this.releaseDate = result.date ?? null;
        this.releaseNotes = result.body ?? null;
      } else {
        this.status = result.status;
        this.availableVersion = null;
        this.releaseDate = null;
        this.releaseNotes = null;
      }
      return result;
    } catch (err) {
      if (!silent) {
        this.status = 'error';
        this.error = err instanceof Error ? err.message : 'Update check failed';
      }
      return null;
    }
  }

  async install(): Promise<void> {
    if (!isDesktopHost() || this.status === 'installing') return;
    this.status = 'installing';
    this.error = null;
    try {
      await installDesktopUpdate();
    } catch (err) {
      this.status = this.availableVersion === null ? 'error' : 'available';
      this.error = err instanceof Error ? err.message : 'Failed to install update';
    }
  }

  startBackgroundPolling(onTrayCheck: () => void): () => void {
    if (!isDesktopHost()) return () => {};
    const startup = setTimeout(() => {
      void this.check(true);
    }, STARTUP_CHECK_DELAY_MS);
    const interval = setInterval(() => {
      void this.check(true);
    }, PERIODIC_CHECK_INTERVAL_MS);
    const onEvent = (): void => {
      onTrayCheck();
      void this.check(false);
    };
    globalThis.addEventListener('eliv:check-updates', onEvent);
    return () => {
      clearTimeout(startup);
      clearInterval(interval);
      globalThis.removeEventListener('eliv:check-updates', onEvent);
    };
  }
}

export const desktopUpdates = new DesktopUpdateStore();
