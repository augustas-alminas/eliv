/* oxlint-disable prefer-readonly-parameter-types -- Map entries are mutable tuples; they are read here and never written */
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { contrast, MARKS, ratio, readingsIn } from './law';
import { readSheet } from './sheet';

/* The candidate registers (registers.css) re-skin the system, to pick one from. The file may hold only register
   blocks, at the top level or under the fine-pointer query. A register may set only tokens tokens.css defines, may
   point only at tokens that exist, may not touch a touch size outside that query, sets no text under 12px, and every
   colour it re-points must resolve to a colour the laws can read and keep every reading and mark, in both themes. */

const SOURCE = resolve(import.meta.dirname, '../registers.css');
const REGISTER = /^:root\[data-register='([a-z]+)'\]$/u;
const FINE = '@media not (pointer: coarse)';
const HEX = /^#[\da-f]{6}$/iu;

interface Rule {
  readonly within: readonly string[];
  readonly selector: string;
  readonly declarations: ReadonlyMap<string, string>;
}

function declarations(body: string): Map<string, string> {
  const found = new Map<string, string>();
  for (const piece of body.split(';')) {
    if (piece.trim() === '') continue;
    const colon = piece.indexOf(':');
    if (colon === -1) throw new Error(`registers.css holds a declaration without a value: ${piece.trim()}`);
    found.set(piece.slice(0, colon).trim(), piece.slice(colon + 1).trim());
  }
  return found;
}

/** Every innermost rule in the file, with the at-rules it sits in. */
function readRules(): Rule[] {
  const css = readFileSync(SOURCE, 'utf8').replaceAll(/\/\*[\s\S]*?\*\//gu, '');
  const rules: Rule[] = [];
  const open: { prelude: string; nested: boolean }[] = [];
  let buffer = '';
  for (const char of css) {
    if (char === '{') {
      const parent = open.at(-1);
      if (parent !== undefined) parent.nested = true;
      open.push({ prelude: buffer.trim(), nested: false });
      buffer = '';
    } else if (char === '}') {
      const block = open.pop();
      if (block === undefined) throw new Error('registers.css closes a block it never opened');
      if (!block.nested) {
        rules.push({
          within: open.map((outer) => outer.prelude),
          selector: block.prelude,
          declarations: declarations(buffer),
        });
      }
      buffer = '';
    } else buffer += char;
  }
  if (open.length > 0) throw new Error('registers.css leaves a block open');
  return rules;
}

interface Register {
  /** Everything the register sets, in source order. */
  readonly own: Map<string, string>;
  /** What it sets outside the fine-pointer query, where a coarse pointer would see it too. */
  readonly everywhere: Map<string, string>;
}

const rules = readRules();
const registers = new Map<string, Register>();
for (const rule of rules) {
  const name = REGISTER.exec(rule.selector)?.[1];
  if (name === undefined) continue;
  const register = registers.get(name) ?? { own: new Map<string, string>(), everywhere: new Map<string, string>() };
  for (const [property, value] of rule.declarations) {
    register.own.set(property, value);
    if (rule.within.length === 0) register.everywhere.set(property, value);
  }
  registers.set(name, register);
}

const sheet = readSheet();
const themes = {
  light: sheet.light,
  dark: new Map([...sheet.light, ...sheet.darkBySystem]),
} as const;

/** A register's value as a colour, its pointers followed through the register first, then the theme. */
function resolveIn(value: string, own: ReadonlyMap<string, string>, base: ReadonlyMap<string, string>): string {
  const pointer = /^var\((--vl-[\w-]+)\)$/u.exec(value)?.[1];
  if (pointer === undefined) return value;
  const next = own.get(pointer) ?? base.get(pointer);
  if (next === undefined) throw new Error(`${value} points at nothing`);
  return own.has(pointer) ? resolveIn(next, own, base) : next;
}

/** A theme's colour tokens with a register's re-pointed colours in place; a colour the laws cannot read fails. */
function withRegister(base: ReadonlyMap<string, string>, own: ReadonlyMap<string, string>): Map<string, string> {
  const tokens = new Map(base);
  for (const [property, value] of own) {
    if (!HEX.test(base.get(property) ?? '')) continue;
    const colour = resolveIn(value, own, base);
    if (!HEX.test(colour)) throw new Error(`${property} resolves to ${colour}, which the laws cannot read`);
    tokens.set(property, colour);
  }
  return tokens;
}

/** Each text size a value sets, in px. */
function sizes(property: string, value: string): number[] {
  if (property.startsWith('--vl-text-'))
    return [...value.matchAll(/^(\d+(?:\.\d+)?)px$/gu)].map((size) => Number(size[1]));
  if (property.startsWith('--vl-type-'))
    return [...value.matchAll(/(\d+(?:\.\d+)?)px\s*\//gu)].map((size) => Number(size[1]));
  return [];
}

describe('registers.css', () => {
  it('holds only register blocks, at the top level or under the fine-pointer query', () => {
    const strays = rules
      .filter((rule) => !REGISTER.test(rule.selector) || !rule.within.every((outer) => outer === FINE))
      .map((rule) => [...rule.within, rule.selector].join(' > '));
    expect(strays).toEqual([]);
  });

  it('offers the three candidate registers', () => {
    expect([...registers.keys()].toSorted()).toEqual(['grid', 'studio', 'terminal']);
  });
});

describe.each([...registers])('the %s register', (_, { own, everywhere }) => {
  it('sets only tokens tokens.css defines, and points only at tokens that exist', () => {
    const strays = [...own.keys()].filter((property) => !sheet.light.has(property));
    const dangling = [...own.values()]
      .flatMap((value) => [...value.matchAll(/var\((--vl-[\w-]+)\s*[,)]/gu)].map((pointer) => pointer[1] ?? ''))
      .filter((pointer) => !sheet.light.has(pointer));
    expect({ strays, dangling }).toEqual({ strays: [], dangling: [] });
  });

  it('leaves the touch sizes to a coarse pointer', () => {
    expect([...everywhere.keys()].filter((property) => sheet.coarse.has(property))).toEqual([]);
  });

  it('sets no text under 12px', () => {
    const small = [...own].filter(([property, value]) => sizes(property, value).some((size) => size < 12));
    expect(small).toEqual([]);
  });

  it.each(['light', 'dark'] as const)('resolves every colour it re-points in the %s theme', (theme) => {
    expect(() => withRegister(themes[theme], own)).not.toThrow();
  });

  describe.each(['light', 'dark'] as const)('in the %s theme', (theme) => {
    // A colour that cannot resolve fails the test above by name; the readings then judge the theme as it stands.
    const tokens = ((): Map<string, string> => {
      try {
        return withRegister(themes[theme], own);
      } catch {
        return new Map(themes[theme]);
      }
    })();
    const get = (name: string): string => {
      const value = tokens.get(`--vl-${name}`);
      if (value === undefined) throw new Error(`no --vl-${name}`);
      return value;
    };

    it.each(readingsIn(theme))('sets $ink on $on at Lc $floor or above', ({ ink, on, floor }) => {
      expect(Math.abs(contrast(get(ink), get(on)))).toBeGreaterThanOrEqual(floor);
    });

    it.each(MARKS)('sets %s against %s at 3:1 or more', (mark, on) => {
      expect(ratio(get(mark), get(on))).toBeGreaterThanOrEqual(3);
    });
  });
});
