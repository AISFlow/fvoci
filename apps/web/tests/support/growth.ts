/**
 * Whether a reading's time grows with its input or with the square of it, the same on a
 * slow machine as on a fast one. A bound in milliseconds depends on the machine. This
 * ratio does not: a text sixteen times as long as another, read once, against the shorter
 * one read sixteen times.
 * - A linear reading takes about as long for both, so about 1 (less, as each reading has a
 *   cost of its own).
 * - A quadratic reading takes sixteen times as long for the long text, so about 16.
 * Each side is the fastest of five runs, taken in turn, so that a pause of the machine
 * during one run does not count.
 */
export function growthOverLinear<T>(
  make: (count: number) => T,
  count: number,
  read: (input: T) => void,
): number {
  const long = make(count);
  const short = make(Math.round(count / 16));
  let longTime = Infinity;
  let shortTime = Infinity;
  for (let run = 0; run < 5; run += 1) {
    let started = performance.now();
    read(long);
    longTime = Math.min(longTime, performance.now() - started);
    started = performance.now();
    for (let time = 0; time < 16; time += 1) read(short);
    shortTime = Math.min(shortTime, performance.now() - started);
  }
  return longTime / shortTime;
}
