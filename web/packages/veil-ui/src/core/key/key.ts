/* A control's key, in a module of its own so that tools reading only TypeScript see its type too. */
/** A key that also reaches a control: a button's act, a search field's focus. The view binds it itself. A hint shown on
 * the control is always announced too; a control may announce a key it does not show, as an icon-only button does. */
export type ControlKey =
  | {
      /** The key as shown: "Ctrl K", "←", "/". */
      readonly shortcut: string;
      /** The same key in ARIA's syntax, for assistive technology: "Control+K", "ArrowLeft", "/". */
      readonly keys: string;
    }
  | { readonly shortcut?: undefined; readonly keys?: string };
