/* oxlint-disable prefer-readonly-parameter-types -- the zone reads drag events and its live file input */
import { accepts, byName, refusal } from './file';
import { filesIn } from './folder';

export interface DropRules {
  readonly accept: string | undefined;
  /** What a file of another type is, said with its name: "Not a ZIP archive" becomes "Not a ZIP archive: notes.txt". */
  readonly wrongType: string;
  readonly disabled: boolean;
  /** Many files at once, and the files inside a dropped folder. */
  readonly multiple: boolean;
}

/** What a zone takes: one file, or none, and why not; or many, each drop's or choice's in name order. */
export type DropMode =
  | { readonly multiple?: false; readonly onfiles?: undefined }
  | {
      readonly multiple: true;
      /** Each drop's or choice's accepted files, in name order. */
      readonly onfiles: (files: readonly File[]) => void;
    };

/** A drop zone's behaviour: a drag over it is counted through its children's enters and leaves, so the zone never
 * flickers. Files come from a drop or the chooser and are checked against the accept list, which a drop bypasses. A
 * single zone takes one file; a multiple one takes every accepted file and names what it left out. */
export class DropControl {
  over = $state(false);
  input: HTMLInputElement | undefined;
  readonly #rules: () => DropRules;
  readonly #take: (files: readonly File[], error?: string) => void;
  #depth = 0;

  constructor(rules: () => DropRules, take: (files: readonly File[], error?: string) => void) {
    this.#rules = rules;
    this.#take = take;
  }

  ondragenter = (event: DragEvent): void => {
    if (!this.#welcomes(event)) return;
    event.preventDefault();
    this.#depth += 1;
    this.over = true;
  };

  ondragover = (event: DragEvent): void => {
    if (!this.#welcomes(event)) return;
    event.preventDefault();
    if (event.dataTransfer !== null) event.dataTransfer.dropEffect = 'copy';
  };

  ondragleave = (): void => {
    if (this.#depth === 0) return;
    this.#depth -= 1;
    if (this.#depth === 0) this.over = false;
  };

  ondrop = (event: DragEvent): void => {
    if (!this.#welcomes(event) || event.dataTransfer === null) return;
    event.preventDefault();
    this.#depth = 0;
    this.over = false;
    const loose = [...event.dataTransfer.files];
    if (!this.#rules().multiple) {
      this.#offer(loose);
      return;
    }
    // A drop's items can be read only while the event lasts, so their entries are taken now and walked after.
    const entries = [...event.dataTransfer.items].flatMap((item) => item.webkitGetAsEntry() ?? []);
    if (entries.length === 0) {
      this.#offer(loose);
      return;
    }
    void filesIn(entries).then(
      (files) => {
        if (files.length === 0)
          this.#take([], entries.length === 1 ? 'No files in the folder' : 'No files in the folders');
        else this.#offer(files);
      },
      () => {
        this.#take([], 'Cannot read the folder. Drop its files instead.');
      },
    );
  };

  onchange = (): void => {
    this.#offer([...(this.input?.files ?? [])]);
  };

  clear = (): void => {
    this.#take([]);
    this.#forget();
  };

  #offer(files: readonly File[]): void {
    const [file] = files;
    if (file === undefined) return;
    const { accept, wrongType, multiple } = this.#rules();
    if (multiple) {
      const [taken, left]: [File[], File[]] = [[], []];
      for (const one of files) (accepts(one, accept) ? taken : left).push(one);
      this.#take(byName(taken), refusal(left, wrongType));
      // A multiple zone keeps waiting, so the chooser forgets each choice: choosing the same files again is a change.
      this.#forget();
      return;
    }
    const problem =
      files.length > 1
        ? `Drop one file, not ${String(files.length)}`
        : refusal(accepts(file, accept) ? [] : [file], wrongType);
    this.#take(problem === undefined ? [file] : [], problem);
    if (problem !== undefined) this.#forget();
  }

  /** The chooser forgets a refused or removed file, so choosing the same one again is a change it reports. */
  #forget(): void {
    if (this.input !== undefined) this.input.value = '';
  }

  #welcomes(event: DragEvent): boolean {
    return !this.#rules().disabled && event.dataTransfer?.types.includes('Files') === true;
  }
}
