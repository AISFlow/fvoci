/**
 * The in-memory suppression list of outgoing mail of the operator console
 * (`/api/v1/operator/mail-suppressions*`). Like the server, it keeps each address
 * only as its digest. The memory backend sends no mail and takes no provider's
 * events, so only the operator puts addresses on the list.
 */
import type {
  MailSuppression,
  MailSuppressionLookup,
  MailSuppressionPage,
  OperatorRegisterQuery,
} from '../backend.ts';

import { addressRefOf, pageByPlace } from './operator-shared.ts';
import { fail } from './refuse.ts';
import { copy } from './shapes.ts';
import type { World } from './world.ts';

/** The longest address a mailbox has (RFC 5321's path less its brackets). */
const ADDRESS_MAX_CHARS = 254;
const ADDRESS = /^[^\s@]+@[^\s@]+$/;

const lists = new WeakMap<World, MailSuppression[]>();

function listOf(world: World): MailSuppression[] {
  let list = lists.get(world);
  if (!list) {
    list = [];
    lists.set(world, list);
  }
  return list;
}

/** The reference of a request's address. Answers 400 when it is no mail address. */
async function checkedRef(raw: string): Promise<string> {
  const address = raw.trim();
  if (address.length > ADDRESS_MAX_CHARS || !ADDRESS.test(address)) {
    fail(400, 'address must be an email address', { field: 'address' });
  }
  return addressRefOf(address);
}

/**
 * One page of the list, the most recently suppressed first; its cursor names a place in
 * that order, which a lift of the page's last entry leaves where it was.
 */
export function suppressionPage(world: World, query: OperatorRegisterQuery): MailSuppressionPage {
  return pageByPlace(listOf(world), query, (entry) => entry.suppressedAt);
}

/** What the list holds of `address`. Memory counts no bounces. */
export async function lookUpSuppression(
  world: World,
  address: string,
): Promise<MailSuppressionLookup> {
  const addressRef = await checkedRef(address);
  const found = listOf(world).find((entry) => entry.addressRef === addressRef);
  return { addressRef, suppression: found ? copy(found) : null, softBounces: 0 };
}

/** Puts `address` on the list by hand, or answers the suppression it already has. */
export async function suppressByHand(
  world: World,
  address: string,
): Promise<{ suppression: MailSuppression; added: boolean }> {
  const addressRef = await checkedRef(address);
  const list = listOf(world);
  const found = list.find((entry) => entry.addressRef === addressRef);
  if (found) return { suppression: copy(found), added: false };
  const now = world.now();
  const suppression: MailSuppression = {
    id: world.newId(),
    addressRef,
    reason: 'manual',
    source: 'operator',
    firstSeenAt: now,
    lastSeenAt: now,
    suppressedAt: now,
    eventCount: 1,
  };
  list.push(suppression);
  return { suppression: copy(suppression), added: true };
}

/** Takes the suppression `suppressionId` off the list. Answers 404 when it is not on it. */
export function liftSuppression(world: World, suppressionId: string): MailSuppression {
  const list = listOf(world);
  const index = list.findIndex((entry) => entry.id === suppressionId);
  const lifted = index < 0 ? undefined : list.splice(index, 1)[0];
  if (!lifted) fail(404, 'mail suppression not found');
  return lifted;
}
