import { copyText } from '../../core/clipboard/copy';

/** How long "Copied" stays before the button reads as itself again. */
const SETTLE_MS = 1600;

/** One copy button's state: what it last did, held long enough to read, then cleared. */
export class CopyState {
  outcome = $state<'idle' | 'copied' | 'failed'>('idle');
  #timer: ReturnType<typeof setTimeout> | undefined;

  copy = async (text: string): Promise<void> => {
    clearTimeout(this.#timer);
    try {
      await copyText(text);
      this.outcome = 'copied';
    } catch {
      this.outcome = 'failed';
    }
    this.#timer = setTimeout(() => {
      this.outcome = 'idle';
    }, SETTLE_MS);
  };

  dispose(): void {
    clearTimeout(this.#timer);
  }
}
