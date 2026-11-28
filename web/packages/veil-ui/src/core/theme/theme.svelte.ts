/* oxlint-disable prefer-readonly-parameter-types -- the theme writes to the live root element and its storage */

export type ThemeChoice = 'light' | 'auto' | 'dark';

const STORE = 'vl-theme';

/** The reader's theme: light, dark, or the system's. Applied as `data-theme` on the root, remembered when the browser
 * allows it; a blocked store only loses the memory, never the choice in hand. */
export class Theme {
  choice = $state<ThemeChoice>('auto');
  readonly #root: HTMLElement;
  readonly #storage: Storage | undefined;

  constructor(root: HTMLElement, storage: Storage | undefined) {
    this.#root = root;
    this.#storage = storage;
    this.choice = this.#read();
    this.#apply();
  }

  set(choice: ThemeChoice): void {
    this.choice = choice;
    this.#apply();
    try {
      this.#storage?.setItem(STORE, choice);
    } catch {
      // A blocked store keeps the choice for this page and forgets it on reload.
    }
  }

  #read(): ThemeChoice {
    try {
      const stored = this.#storage?.getItem(STORE);
      return stored === 'light' || stored === 'dark' ? stored : 'auto';
    } catch {
      return 'auto';
    }
  }

  #apply(): void {
    if (this.choice === 'auto') delete this.#root.dataset['theme'];
    else this.#root.dataset['theme'] = this.choice;
  }
}
