/* oxlint-disable prefer-readonly-parameter-types -- the register writes to the root, the address and storage */

export const REGISTERS = [
  { value: 'current', label: 'Current (Plex)' },
  { value: 'grid', label: 'Grid' },
  { value: 'studio', label: 'Studio' },
  { value: 'terminal', label: 'Terminal' },
] as const;

export type RegisterChoice = (typeof REGISTERS)[number]['value'];

const STORE = 'vl-register';
const PARAM = 'register';

function known(value: string | null | undefined): value is RegisterChoice {
  return REGISTERS.some((register) => register.value === value);
}

/** The candidate register a window is shown in, while one is being picked (veil-tokens/registers.css): `?register=` in the
 * address first, so a link opens in one, then the remembered choice. Applied as `data-register` on the root; Current
 * is tokens.css as written. It leaves with the registers once one is picked. */
export class Register {
  choice = $state<RegisterChoice>('current');
  readonly #root: HTMLElement;
  readonly #storage: Storage | undefined;

  constructor(root: HTMLElement, storage: Storage | undefined) {
    this.#root = root;
    this.#storage = storage;
    this.choice = this.#read();
    this.#apply();
  }

  set(choice: string): void {
    if (!known(choice)) return;
    this.choice = choice;
    this.#apply();
    const address = new URL(window.location.href);
    if (choice === 'current') address.searchParams.delete(PARAM);
    else address.searchParams.set(PARAM, choice);
    window.history.replaceState(window.history.state, '', address);
    try {
      this.#storage?.setItem(STORE, choice);
    } catch {
      // A blocked store keeps the choice for this page and forgets it on reload.
    }
  }

  #read(): RegisterChoice {
    const asked = new URL(window.location.href).searchParams.get(PARAM);
    if (known(asked)) return asked;
    try {
      const stored = this.#storage?.getItem(STORE);
      return known(stored) ? stored : 'current';
    } catch {
      return 'current';
    }
  }

  #apply(): void {
    if (this.choice === 'current') delete this.#root.dataset['register'];
    else this.#root.dataset['register'] = this.choice;
  }
}
