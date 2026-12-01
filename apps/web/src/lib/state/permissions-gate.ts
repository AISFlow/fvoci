/**
 * Monotonic ordering and in-flight settlement for `myPermissions` reads on
 * `TreeContainer` (`load()`, `refresh()`, and live `refreshPermissions()`).
 *
 * Every `myPermissions` call allocates a sequence number via `nextSeq()` before
 * starting. `take(permissions, seq)` applies a response only when
 * `seq > appliedSeq`, preventing stale `load()` or out-of-order
 * `refreshPermissions()` responses from overwriting newer permissions while
 * still allowing `load()` to apply its fresh permissions when a concurrent
 * `refreshPermissions()` is still in flight. `pendingAfter(seq)` lets `load()`
 * and `refresh()` await any newer in-flight `refreshPermissions()` before
 * exposing `'ready'` state.
 */
import { READ_ONLY_PERMISSIONS, type ContainerPermissions } from './authority-types.ts';

export type PermissionSettleOutcome = 'applied' | 'failed';

export interface PermissionsGateHost {
  read(): Promise<ContainerPermissions>;
  isClosed(): boolean;
  currentReading(): number;
  apply(permissions: ContainerPermissions): void;
}

export class PermissionsGate {
  readonly #host: PermissionsGateHost;
  #requestSeq = 0;
  #appliedSeq = 0;
  #failedSeq = 0;
  readonly #inFlight = new Map<number, Promise<void>>();
  readonly #waiters = new Set<() => void>();

  constructor(host: PermissionsGateHost) {
    this.#host = host;
  }

  nextSeq(): number {
    this.#requestSeq += 1;
    return this.#requestSeq;
  }

  take(permissions: ContainerPermissions, seq: number): void {
    if (seq <= this.#appliedSeq || seq <= this.#failedSeq) return;
    this.#appliedSeq = seq;
    this.#host.apply(permissions);
    this.#notify();
  }

  pendingAfter(seq: number): Promise<PermissionSettleOutcome> | undefined {
    const settledFloor = Math.max(seq, this.#appliedSeq, this.#failedSeq);
    if (this.#hasPendingAfter(settledFloor) || this.#failedSeq > Math.max(seq, this.#appliedSeq)) {
      return this.#settleAfter(seq);
    }
    return undefined;
  }

  #hasPendingAfter(floor: number): boolean {
    for (const pendingSeq of this.#inFlight.keys()) {
      if (pendingSeq > floor) return true;
    }
    return false;
  }

  #notify(): void {
    for (const wake of [...this.#waiters]) wake();
  }

  #waitChange(): Promise<void> {
    return new Promise((resolve) => {
      const wake = (): void => {
        this.#waiters.delete(wake);
        resolve();
      };
      this.#waiters.add(wake);
    });
  }

  async #settleAfter(seq: number): Promise<PermissionSettleOutcome> {
    while (this.#hasPendingAfter(Math.max(seq, this.#appliedSeq, this.#failedSeq))) {
      await this.#waitChange();
    }
    if (this.#failedSeq > Math.max(seq, this.#appliedSeq)) {
      if (!this.#host.isClosed()) this.#host.apply({ ...READ_ONLY_PERMISSIONS });
      return 'failed';
    }
    return 'applied';
  }

  refresh(): Promise<PermissionSettleOutcome> {
    const seq = this.nextSeq();
    const reading = this.#host.currentReading();
    let outcome: PermissionSettleOutcome = 'failed';
    const run = (async () => {
      try {
        const permissions = await this.#host.read();
        if (!this.#host.isClosed() && reading === this.#host.currentReading()) {
          this.take(permissions, seq);
          if (this.#appliedSeq >= seq) outcome = 'applied';
        }
      } catch {
        if (!this.#host.isClosed() && reading === this.#host.currentReading()) {
          if (seq > this.#failedSeq) this.#failedSeq = seq;
          if (this.#failedSeq > this.#appliedSeq) {
            this.#host.apply({ ...READ_ONLY_PERMISSIONS });
          }
        }
      } finally {
        this.#inFlight.delete(seq);
        this.#notify();
      }
    })();
    this.#inFlight.set(seq, run);
    return run.then(() => outcome);
  }
}
