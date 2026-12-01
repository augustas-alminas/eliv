import {
  applyDesktopUpdate,
  checkDesktopUpdate,
  downloadDesktopUpdate,
  isDesktopHost,
  parseDesktopUpdateProgress,
  type DesktopUpdateCheck,
  type DesktopUpdateDownload,
} from './desktop';

const STARTUP_CHECK_DELAY_MS = 15_000;
const PERIODIC_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'up_to_date'
  | 'available'
  | 'downloading'
  | 'ready'
  | 'applying'
  | 'unconfigured'
  | 'error';

export interface DesktopUpdateTransport {
  readonly isDesktopHost: () => boolean;
  readonly check: () => Promise<DesktopUpdateCheck>;
  readonly download: () => Promise<DesktopUpdateDownload>;
  readonly apply: () => Promise<void>;
}

export interface UpdatePollingOptions {
  readonly getAutoDownload: () => boolean;
  readonly onOpenSettings: () => void;
}

const DEFAULT_TRANSPORT: DesktopUpdateTransport = {
  isDesktopHost,
  check: checkDesktopUpdate,
  download: downloadDesktopUpdate,
  apply: applyDesktopUpdate,
};

export class DesktopUpdateStore {
  status = $state<UpdateStatus>('idle');
  currentVersion = $state('');
  channel = $state('stable');
  availableVersion = $state<string | null>(null);
  releaseDate = $state<string | null>(null);
  releaseNotes = $state<string | null>(null);
  releaseUrl = $state<string | null>(null);
  downloadedBytes = $state(0);
  totalBytes = $state<number | null>(null);
  silentDownload = $state(false);
  error = $state<string | null>(null);
  lastCheckedAt = $state<number | null>(null);

  readonly #transport: DesktopUpdateTransport;
  #openPopover: (() => void) | null = null;

  constructor(transport: DesktopUpdateTransport = DEFAULT_TRANSPORT) {
    this.#transport = transport;
  }

  readonly hasUpdate = $derived(
    (this.status === 'available' ||
      this.status === 'downloading' ||
      this.status === 'ready' ||
      this.status === 'applying') &&
      this.availableVersion !== null,
  );
  readonly isReady = $derived(this.status === 'ready' && this.availableVersion !== null);
  readonly isBusy = $derived(this.status === 'checking' || this.status === 'downloading' || this.status === 'applying');
  readonly isApplying = $derived(this.status === 'applying');
  readonly showTitlebarPill = $derived(
    this.availableVersion !== null &&
      (this.status === 'ready' ||
        this.status === 'applying' ||
        this.status === 'available' ||
        (this.status === 'downloading' && !this.silentDownload)),
  );
  readonly progressRatio = $derived(
    this.totalBytes !== null && this.totalBytes > 0 ? Math.min(1, this.downloadedBytes / this.totalBytes) : undefined,
  );

  registerPopoverOpener(opener: () => void): () => void {
    this.#openPopover = opener;
    return () => {
      if (this.#openPopover === opener) this.#openPopover = null;
    };
  }

  openPopover(): boolean {
    if (!this.showTitlebarPill || this.#openPopover === null) return false;
    this.#openPopover();
    return true;
  }

  #applyMeta(meta: {
    readonly version: string;
    readonly channel?: string;
    readonly date?: string;
    readonly body?: string;
    readonly release_url?: string;
  }): void {
    this.availableVersion = meta.version;
    if (meta.channel !== undefined) this.channel = meta.channel;
    this.releaseDate = meta.date ?? null;
    this.releaseNotes = meta.body ?? null;
    this.releaseUrl = meta.release_url ?? null;
  }

  #clearMeta(): void {
    this.availableVersion = null;
    this.releaseDate = null;
    this.releaseNotes = null;
    this.releaseUrl = null;
    this.downloadedBytes = 0;
    this.totalBytes = null;
  }

  async check(silent = false, autoDownload = false): Promise<DesktopUpdateCheck | null> {
    if (!this.#transport.isDesktopHost() || this.isBusy) return null;
    const prevStatus = this.status;
    if (!silent) {
      this.status = 'checking';
      this.error = null;
    }
    try {
      const result = await this.#transport.check();
      this.currentVersion = result.current_version;
      if (result.channel !== undefined) this.channel = result.channel;
      this.lastCheckedAt = Date.now();
      this.error = null;
      if ((result.status === 'available' || result.status === 'ready') && result.version !== undefined) {
        this.#applyMeta({ ...result, version: result.version });
        this.status = result.status;
        if (result.status === 'available' && autoDownload) {
          void this.download(silent);
        }
      } else {
        this.status = result.status;
        this.#clearMeta();
      }
      return result;
    } catch (err) {
      if (!silent) {
        this.status = prevStatus === 'ready' || prevStatus === 'available' ? prevStatus : 'error';
        this.error = err instanceof Error ? err.message : 'Update check failed';
      }
      return null;
    }
  }

  async download(silent = false): Promise<boolean> {
    if (!this.#transport.isDesktopHost() || this.status === 'downloading' || this.status === 'applying') return false;
    this.status = 'downloading';
    this.silentDownload = silent;
    this.downloadedBytes = 0;
    this.totalBytes = null;
    if (!silent) this.error = null;
    try {
      const result = await this.#transport.download();
      this.#applyMeta(result);
      this.downloadedBytes = result.bytes_len;
      this.totalBytes = result.bytes_len;
      this.status = 'ready';
      this.silentDownload = false;
      this.error = null;
      return true;
    } catch (err) {
      this.silentDownload = false;
      this.status = this.availableVersion === null ? 'error' : 'available';
      if (!silent) {
        this.error = err instanceof Error ? err.message : 'Failed to download update';
      }
      return false;
    }
  }

  async apply(): Promise<void> {
    if (!this.#transport.isDesktopHost() || this.status !== 'ready') return;
    this.status = 'applying';
    this.error = null;
    try {
      await this.#transport.apply();
    } catch (err) {
      this.status = this.availableVersion === null ? 'error' : 'ready';
      this.error = err instanceof Error ? err.message : 'Failed to install update';
    }
  }

  handleProgress(detail: unknown): void {
    const progress = parseDesktopUpdateProgress(detail);
    if (progress === null) return;
    if (this.availableVersion !== null && progress.version !== this.availableVersion) return;
    this.downloadedBytes = progress.downloaded;
    this.totalBytes = progress.total;
  }

  handleApplyingSignal(): void {
    if (this.availableVersion !== null) {
      this.status = 'applying';
    }
  }

  startBackgroundPolling(opts: UpdatePollingOptions): () => void {
    if (!this.#transport.isDesktopHost()) return () => {};
    const startup = setTimeout(() => {
      void this.check(true, opts.getAutoDownload());
    }, STARTUP_CHECK_DELAY_MS);
    const interval = setInterval(() => {
      void this.check(true, opts.getAutoDownload());
    }, PERIODIC_CHECK_INTERVAL_MS);
    const onTrayCheck = (): void => {
      if (this.showTitlebarPill && this.openPopover()) return;
      opts.onOpenSettings();
      void this.check(false, opts.getAutoDownload());
    };
    /* oxlint-disable-next-line typescript/prefer-readonly-parameter-types -- DOM Event listener signature */
    const onProgress = (event: Event): void => {
      if (event instanceof CustomEvent) this.handleProgress(event.detail);
    };
    const onApplying = (): void => {
      this.handleApplyingSignal();
    };
    globalThis.addEventListener('eliv:check-updates', onTrayCheck);
    globalThis.addEventListener('eliv:update-progress', onProgress);
    globalThis.addEventListener('eliv:update-applying', onApplying);
    return () => {
      clearTimeout(startup);
      clearInterval(interval);
      globalThis.removeEventListener('eliv:check-updates', onTrayCheck);
      globalThis.removeEventListener('eliv:update-progress', onProgress);
      globalThis.removeEventListener('eliv:update-applying', onApplying);
    };
  }
}

export const desktopUpdates = new DesktopUpdateStore();
