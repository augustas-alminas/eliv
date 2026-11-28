import { describe, expect, it } from 'vitest';
import { stepped } from '../components/number-input/number-input';

describe('stepped', () => {
  it('rounds to the step, so decimal steps never drift', () => {
    expect(stepped(0.1, 0.2, 0, 1)).toBe(0.3);
    expect(stepped(0.7, -0.05, 0, 1)).toBe(0.65);
  });

  it('holds the value inside its bounds', () => {
    expect(stepped(9, 5, 0, 10)).toBe(10);
    expect(stepped(1, -5, 0, 10)).toBe(0);
  });
});
