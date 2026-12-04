/**
 * What a reader by a public link (`SharedBackend`) does not do and is not:
 * nobody, who changes nothing, has no lists of the shell and is told of no
 * change.
 */
import { BackendError, type User } from '../state/backend.ts';

/** The reader by the link: nobody. */
export const READER: User = {
  id: '',
  username: '',
  displayName: '',
  email: '',
  createdAt: 0,
  updatedAt: 0,
};

/** A change, which a reader by the link does not make. */
export function refused(): Promise<never> {
  return Promise.reject(
    new BackendError(403, { detail: 'a reader by the link reads only', reason: 'read_only' }),
  );
}

export const nothing = (): Promise<never[]> => Promise.resolve([]);
export const done = (): Promise<void> => Promise.resolve();
export const unwatched = (): (() => void) => () => undefined;
