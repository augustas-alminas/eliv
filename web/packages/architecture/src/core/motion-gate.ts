import { relative } from 'node:path';
import { sheetsIn } from './sheets';

/**
 * Reads which motions in the stylesheets play for a reader who asked their system for reduced motion. A transition or
 * an animation is gated when it is declared inside `@media (prefers-reduced-motion: no-preference)`, or when the same
 * sheet turns that property off for the same selector inside `@media (prefers-reduced-motion: reduce)`. Any other
 * motion plays for everyone.
 */

export interface UngatedMotion {
  /** The sheet, relative to the scanned root. */
  readonly sheet: string;
  readonly selector: string;
  readonly property: string;
}

export interface MotionScan {
  /** How many motion declarations were read, so a pass can never mean an empty scan. */
  readonly examined: number;
  readonly ungated: readonly UngatedMotion[];
}

interface Declaration {
  /** Its place in the sheet: a later rule wins, so a stilling rule counts only after the motion it stills. */
  readonly order: number;
  readonly selector: string;
  readonly property: string;
  readonly value: string;
  /** The preludes of the at-rules around it, outermost first. */
  readonly within: readonly string[];
}

/** `transition-duration` alone animates, since a transition's property defaults to `all`. */
const MOTION = new Set(['transition', 'transition-property', 'transition-duration', 'animation', 'animation-name']);
const PLAYS = /prefers-reduced-motion:\s*no-preference/u;
const STILLED = /prefers-reduced-motion:\s*reduce/u;

/** A declaration closing in `text`, under the rules in `stack`: its selector is the innermost rule's, so an at-rule
 * nested inside a rule still counts. Keyframe steps are what an animation plays, never a motion of their own, so
 * nothing inside `@keyframes` counts. */
function declaration(text: string, stack: readonly string[], order: number): Declaration | null {
  const selector = stack.findLast((prelude) => !prelude.startsWith('@'));
  const colon = text.indexOf(':');
  if (selector === undefined || colon < 0) return null;
  if (stack.some((prelude) => prelude.startsWith('@keyframes'))) return null;
  return {
    order,
    selector,
    property: text.slice(0, colon).trim(),
    value: text.slice(colon + 1).trim(),
    within: stack.filter((prelude) => prelude.startsWith('@')),
  };
}

/** Every declaration in a sheet, with its selector and the at-rules around it. */
function declarations(css: string): Declaration[] {
  const found: Declaration[] = [];
  const stack: string[] = [];
  let text = '';
  for (const char of css.replaceAll(/\/\*[\s\S]*?\*\//gu, '')) {
    if (char === '{') {
      stack.push(text.trim());
      text = '';
    } else if (char === ';' || char === '}') {
      const read = declaration(text, stack, found.length);
      if (read !== null) found.push(read);
      text = '';
      if (char === '}') stack.pop();
    } else text += char;
  }
  return found;
}

/** A value that stills a motion: `none`, or a duration of nothing (the common `0.01ms` idiom included). */
function stills(value: string): boolean {
  const bare = value.replace(/\s*!important$/u, '').trim();
  if (bare === 'none') return true;
  const duration = /^(\d*\.?\d+)(ms|s)$/u.exec(bare);
  if (duration === null) return false;
  const ms = Number(duration[1]) * (duration[2] === 's' ? 1000 : 1);
  return ms <= 0.01;
}

/** `transition-property` belongs with `transition`, and `animation-name` with `animation`. */
function family(property: string): string {
  return property.split('-')[0] ?? property;
}

export function readUngatedMotion(root: string, dirs: readonly string[]): MotionScan {
  let examined = 0;
  const ungated: UngatedMotion[] = [];
  for (const sheet of dirs.flatMap((dir) => sheetsIn(dir))) {
    const all = declarations(sheet.css);
    const stilled = new Map<string, number>();
    for (const read of all) {
      if (stills(read.value) && read.within.some((prelude) => STILLED.test(prelude))) {
        stilled.set(`${read.selector}|${family(read.property)}`, read.order);
      }
    }
    for (const read of all) {
      if (!MOTION.has(read.property) || stills(read.value)) continue;
      examined += 1;
      if (read.within.some((prelude) => PLAYS.test(prelude))) continue;
      if ((stilled.get(`${read.selector}|${family(read.property)}`) ?? -1) > read.order) continue;
      ungated.push({
        sheet: relative(root, sheet.path).replaceAll('\\', '/'),
        selector: read.selector,
        property: read.property,
      });
    }
  }
  return {
    examined,
    ungated: ungated.toSorted((a, b) => `${a.sheet}${a.selector}`.localeCompare(`${b.sheet}${b.selector}`)),
  };
}
