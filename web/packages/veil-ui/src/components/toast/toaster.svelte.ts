/* oxlint-disable prefer-readonly-parameter-types -- the toaster is a live rune class its region provides */
import { getContext, setContext } from 'svelte';

const KEY = Symbol('vl-toaster');

/** How long a toast stays when nothing holds it: long enough to read two short lines. */
const STAY_MS = 6000;

export interface ToastAction {
  readonly label: string;
  readonly act: () => void;
}

export interface Toast {
  readonly id: number;
  readonly message: string;
  readonly action?: ToastAction;
}

/** The app's toasts: one short confirmation of something that already happened, at most one action (Undo). */
export class Toaster {
  toasts = $state<readonly Toast[]>([]);
  #next = 0;
  readonly #timers = new Map<number, ReturnType<typeof setTimeout>>();

  show(message: string, action?: ToastAction): number {
    const id = this.#next;
    this.#next += 1;
    this.toasts = [...this.toasts, action === undefined ? { id, message } : { id, message, action }];
    this.#arm(id);
    return id;
  }

  dismiss(id: number): void {
    clearTimeout(this.#timers.get(id));
    this.#timers.delete(id);
    this.toasts = this.toasts.filter((toast) => toast.id !== id);
  }

  /** A toast under the pointer or the focus stays until it is left. */
  hold(id: number): void {
    clearTimeout(this.#timers.get(id));
  }

  release(id: number): void {
    this.#arm(id);
  }

  #arm(id: number): void {
    this.#timers.set(
      id,
      setTimeout(() => {
        this.dismiss(id);
      }, STAY_MS),
    );
  }
}

export function provideToaster(toaster: Toaster): Toaster {
  return setContext(KEY, toaster);
}

export function useToaster(): Toaster {
  const toaster = getContext<Toaster | undefined>(KEY);
  if (toaster === undefined) throw new Error('useToaster needs a Toasts region above it');
  return toaster;
}
