/** Longest a newly active terminal stays unpainted while it waits for its first fresh frame. */
export const SLOT_REVEAL_TIMEOUT_MS = 120;
/** How long a deactivated terminal stays painted underneath the terminal replacing it; outlasts the reveal timeout. */
export const SLOT_LINGER_MS = 200;

/**
 * Where a mounted terminal's slot sits and whether it is painted.
 *
 * A slot that is not placed sits outside its stage's clip at its own size, so xterm.js's IntersectionObserver pauses
 * its renderer while it keeps parsing output (`visibility: hidden` alone does not pause it). Back on the stage, the
 * paused terminal would show the frame it held when it left, so an active slot is painted only once xterm.js has
 * drawn it again; until then the slot it replaced lingers underneath, still painted, instead of a blank stage.
 */
export class SlotPresence {
  #active = $state(false);
  #drawn = $state(false);
  #lingering = $state(false);
  #revealTimer: ReturnType<typeof setTimeout> | null = null;
  #lingerTimer: ReturnType<typeof setTimeout> | null = null;

  /** On the stage, so xterm.js renders it. */
  get placed(): boolean {
    return this.#active || this.#lingering;
  }

  /** Painted: the active slot once it has drawn since it was placed, or the slot it replaced until then. */
  get shown(): boolean {
    return this.#lingering || (this.#active && this.#drawn);
  }

  setActive(active: boolean): void {
    if (active === this.#active) return;
    this.#active = active;
    if (active) {
      // A slot still lingering never left the stage, so its renderer kept drawing and what it shows is current.
      this.#drawn = this.#lingering;
      this.#stopLinger();
      if (!this.#drawn) {
        this.#revealTimer = setTimeout(() => {
          this.#revealTimer = null;
          this.markDrawn();
        }, SLOT_REVEAL_TIMEOUT_MS);
      }
      return;
    }
    this.#stopReveal();
    const wasShown = this.#drawn;
    this.#drawn = false;
    if (!wasShown) return;
    this.#lingering = true;
    this.#lingerTimer = setTimeout(() => {
      this.#lingerTimer = null;
      this.#lingering = false;
    }, SLOT_LINGER_MS);
  }

  /** Call for every frame xterm.js draws; it reveals an active slot that is waiting for a fresh frame. */
  markDrawn(): void {
    if (!this.#active || this.#drawn) return;
    this.#stopReveal();
    this.#drawn = true;
  }

  dispose(): void {
    this.#stopReveal();
    this.#stopLinger();
  }

  #stopReveal(): void {
    if (this.#revealTimer === null) return;
    clearTimeout(this.#revealTimer);
    this.#revealTimer = null;
  }

  #stopLinger(): void {
    this.#lingering = false;
    if (this.#lingerTimer === null) return;
    clearTimeout(this.#lingerTimer);
    this.#lingerTimer = null;
  }
}
