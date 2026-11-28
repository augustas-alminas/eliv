import { describe, expect, it } from 'vitest';
import { readNode } from '../components/json-tree/json-node';

describe('readNode', () => {
  it('keeps a string quoted, so it never reads as a number', () => {
    expect(readNode('1')).toEqual({ kind: 'leaf', type: 'string', text: '"1"' });
    expect(readNode(1)).toEqual({ kind: 'leaf', type: 'number', text: '1' });
  });

  it('says what a branch holds, in words that count', () => {
    expect(readNode({ a: 1 })).toMatchObject({ kind: 'branch', type: 'object', summary: '1 key' });
    expect(readNode([1, 2])).toMatchObject({ kind: 'branch', type: 'array', summary: '2 items' });
  });

  it('shows null and booleans as written', () => {
    expect(readNode(null)).toEqual({ kind: 'leaf', type: 'null', text: 'null' });
    expect(readNode(false)).toEqual({ kind: 'leaf', type: 'boolean', text: 'false' });
  });
});
