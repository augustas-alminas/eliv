/** Where the pen is, and where the current subpath began, so a close returns to it. */
interface Pen {
  readonly x: number;
  readonly y: number;
  readonly startX: number;
  readonly startY: number;
}

interface Step {
  readonly pen: Pen;
  readonly points: readonly (readonly [number, number])[];
}

type Read = () => number;

/** Points along an elliptical arc, by the SVG spec's conversion from end points to a centre (appendix B.2.4), for
 * arcs without rotation, which is all the icon set draws. */
export function arcPoints(
  from: readonly [number, number],
  to: readonly [number, number],
  radii: readonly [number, number],
  flags: readonly [large: boolean, sweep: boolean],
): (readonly [number, number])[] {
  const [halfX, halfY] = [(from[0] - to[0]) / 2, (from[1] - to[1]) / 2];
  const scale = Math.max(1, Math.sqrt(halfX ** 2 / radii[0] ** 2 + halfY ** 2 / radii[1] ** 2));
  const [rx, ry] = [radii[0] * scale, radii[1] * scale];
  const numerator = rx ** 2 * ry ** 2 - rx ** 2 * halfY ** 2 - ry ** 2 * halfX ** 2;
  const sign = flags[0] === flags[1] ? -1 : 1;
  const coefficient = sign * Math.sqrt(Math.max(0, numerator / (rx ** 2 * halfY ** 2 + ry ** 2 * halfX ** 2)));
  const centreX = (coefficient * rx * halfY) / ry + (from[0] + to[0]) / 2;
  const centreY = (-coefficient * ry * halfX) / rx + (from[1] + to[1]) / 2;
  const start = Math.atan2((from[1] - centreY) / ry, (from[0] - centreX) / rx);
  let span = Math.atan2((to[1] - centreY) / ry, (to[0] - centreX) / rx) - start;
  if (flags[1] && span < 0) span += 2 * Math.PI;
  if (!flags[1] && span > 0) span -= 2 * Math.PI;
  return Array.from({ length: 65 }, (_, step) => {
    const angle = start + (span * step) / 64;
    return [centreX + rx * Math.cos(angle), centreY + ry * Math.sin(angle)] as const;
  });
}

const moveTo = (pen: Pen, x: number, y: number): Pen => ({ ...pen, x, y });

/** One handler per command letter: it reads its numbers and returns the pen's new place and the points visited. */
const COMMANDS: Readonly<Record<string, (pen: Pen, read: Read, relative: boolean) => Step>> = {
  m: (pen, read, relative) => {
    const [x, y] = [read() + (relative ? pen.x : 0), read() + (relative ? pen.y : 0)];
    return { pen: { x, y, startX: x, startY: y }, points: [[x, y]] };
  },
  l: (pen, read, relative) => {
    const next = moveTo(pen, read() + (relative ? pen.x : 0), read() + (relative ? pen.y : 0));
    return { pen: next, points: [[next.x, next.y]] };
  },
  h: (pen, read, relative) => {
    const next = moveTo(pen, read() + (relative ? pen.x : 0), pen.y);
    return { pen: next, points: [[next.x, next.y]] };
  },
  v: (pen, read, relative) => {
    const next = moveTo(pen, pen.x, read() + (relative ? pen.y : 0));
    return { pen: next, points: [[next.x, next.y]] };
  },
  c: (pen, read, relative) => {
    const [dx, dy] = relative ? [pen.x, pen.y] : [0, 0];
    const points = [0, 1, 2].map(() => [read() + dx, read() + dy] as const);
    const [x, y] = points[2] ?? [pen.x, pen.y];
    return { pen: moveTo(pen, x, y), points };
  },
  q: (pen, read, relative) => {
    const [dx, dy] = relative ? [pen.x, pen.y] : [0, 0];
    const points = [0, 1].map(() => [read() + dx, read() + dy] as const);
    const [x, y] = points[1] ?? [pen.x, pen.y];
    return { pen: moveTo(pen, x, y), points };
  },
  a: (pen, read, relative) => {
    const radii = [read(), read()] as const;
    read();
    const flags = [read() === 1, read() === 1] as const;
    const to = [read() + (relative ? pen.x : 0), read() + (relative ? pen.y : 0)] as const;
    return { pen: moveTo(pen, to[0], to[1]), points: arcPoints([pen.x, pen.y], to, radii, flags) };
  },
  z: (pen) => ({ pen: moveTo(pen, pen.startX, pen.startY), points: [] }),
};

// A smooth cubic reads a control point and an end, as a quadratic does; a smooth quadratic reads only its end.
const SMOOTH = { s: COMMANDS['q'], t: COMMANDS['l'] };

/** The x and y of every point a path visits, absolute after walking: end points, control points, and arcs sampled
 * along their sweep. A move's further pairs are lines, as the SVG grammar says. */
export function pathPoints(path: string): (readonly [number, number])[] {
  const tokens = path.match(/[a-z]|-?(?:\d+\.?\d*|\.\d+)/giu) ?? [];
  let at = 0;
  const read: Read = () => Number(tokens[at++]);
  let pen: Pen = { x: 0, y: 0, startX: 0, startY: 0 };
  let command = '';
  const points: (readonly [number, number])[] = [];
  while (at < tokens.length) {
    if (/[a-z]/iu.test(tokens[at] ?? '')) command = tokens[at++] ?? '';
    const letter = command.toLowerCase();
    const handler = letter === 's' || letter === 't' ? SMOOTH[letter] : COMMANDS[letter];
    if (handler === undefined) throw new Error(`unknown path command ${command} in ${path}`);
    const step = handler(pen, read, command === command.toLowerCase());
    pen = step.pen;
    points.push(...step.points);
    if (command.toLowerCase() === 'm') command = command === 'm' ? 'l' : 'L';
  }
  return points;
}
