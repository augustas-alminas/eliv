/* oxlint-disable prefer-readonly-parameter-types -- moves live DOM focus between rail cards */

const STEPS: Readonly<Record<string, number>> = { ArrowDown: 1, ArrowUp: -1 };

/** The card focus should move to for a key, or `undefined` when the key is not a card-navigation key. */
function targetCard(cards: readonly HTMLElement[], from: HTMLElement, key: string): HTMLElement | null | undefined {
  if (key === 'Home') return cards[0] ?? null;
  if (key === 'End') return cards.at(-1) ?? null;
  const step = STEPS[key];
  if (step === undefined) return undefined;
  return cards[cards.indexOf(from) + step] ?? null;
}

function moveCardFocus(event: KeyboardEvent): void {
  const from = event.target;
  const rail = event.currentTarget;
  if (!(from instanceof HTMLElement) || !(rail instanceof HTMLElement)) return;
  if (!from.classList.contains('eliv-card') || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
    return;
  }
  const cards = [...rail.querySelectorAll<HTMLElement>('.eliv-card')].filter((card) => card.offsetParent !== null);
  const next = targetCard(cards, from, event.key);
  if (next === undefined) return;
  event.preventDefault();
  next?.focus();
}

/** Attachment: ↑ / ↓ move between the rail's visible session cards, Home / End jump to the first / last. */
export function railCardKeys(node: HTMLElement): () => void {
  node.addEventListener('keydown', moveCardFocus);
  return () => {
    node.removeEventListener('keydown', moveCardFocus);
  };
}
