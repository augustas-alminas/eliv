/* A menu's entries, in a module of their own so that tools reading only TypeScript see their type too. */
import type { IconName } from '../icon';

export type MenuEntry =
  | {
      readonly label: string;
      readonly act: () => void;
      readonly icon?: IconName;
      /** The shortcut as shown: "⌘C". */
      readonly shortcut?: string;
      /** The same shortcut in ARIA's syntax, "Meta+C", for assistive technology. */
      readonly keys?: string;
      /** A destructive verb, in the fail ink. */
      readonly danger?: true;
      /** A setting the menu turns on and off: a menuitemcheckbox, its state a tick. */
      readonly checked?: boolean;
      readonly disabled?: true;
    }
  | 'separator';
