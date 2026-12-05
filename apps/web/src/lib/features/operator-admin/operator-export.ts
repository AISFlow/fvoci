/**
 * Pure formatting, CSV/JSON export, and error mapping helpers for `/admin`.
 * CSV export delegates to `csvText` (`$lib/logic/csv.ts`) so formula-injection
 * payloads (`=`, `+`, `-`, `@`, tabs, CRs, NFKD compatibility forms) are always
 * neutralized before spreadsheet import.
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import { csvText } from '$lib/logic/csv.ts';
import { dateOfInstant } from '$lib/logic/dates.ts';
import type { ExportCell } from '$lib/logic/properties.ts';
import { fileName, saveBlob } from '$lib/save.ts';
import type {
  AdminPrivilegeEntry,
  OperatorAuditEntry,
  PrivacyDestructionEntry,
} from '$lib/state/compliance-types.ts';
import { isBackendError } from '$lib/state/problems.ts';

/** Formats a UTC millisecond timestamp in the reader's locale and time zone. */
export function formatOperatorTimestamp(
  ms: number | null | undefined,
  locale: string,
  timeZone: string,
  emptyLabel: string,
): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms)) return emptyLabel;
  return new Intl.DateTimeFormat(locale, {
    dateStyle: 'medium',
    timeStyle: 'short',
    timeZone,
  }).format(ms);
}

/** ISO-8601 UTC string for machine-readable CSV columns (time-zone independent). */
export function formatIsoUtc(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms)) return '';
  return new Date(ms).toISOString();
}

function scalarText(value: unknown): string {
  if (typeof value === 'string' || typeof value === 'number' || typeof value === 'boolean') {
    return String(value);
  }
  return JSON.stringify(value);
}

/** Summarizes the de-identified destroyed item counts JSON object for table and CSV display. */
export function destroyedItemsSummary(items: unknown): string {
  if (items === null || items === undefined) return '0';
  if (typeof items === 'number') return String(items);
  if (typeof items === 'string') return items;
  if (typeof items !== 'object' || Array.isArray(items)) return JSON.stringify(items);
  const pairs = Object.entries(items as Record<string, unknown>)
    .filter(([, value]) => value !== undefined && value !== null)
    .map(([key, value]) => `${key}: ${scalarText(value)}`);
  return pairs.length > 0 ? pairs.join(', ') : '0';
}

/** Builds a formula-safe UTF-8 BOM CSV for operator access logs (`operator_audit_log`). */
export function auditCsvText(entries: readonly OperatorAuditEntry[]): string {
  const rows: ExportCell[][] = [
    [
      'id',
      'created_at_utc',
      'action',
      'actor_channel',
      'actor_user_id',
      'outcome',
      'subject_user_id',
      'target_org_id',
      'reason',
      'client_ip',
      'user_agent',
      'inspected_at_utc',
      'inspected_by',
      'detail',
    ],
  ];
  for (const entry of entries) {
    rows.push([
      entry.id,
      formatIsoUtc(entry.createdAt),
      entry.action,
      entry.actorChannel,
      entry.actorUserId ?? '',
      entry.outcome,
      entry.subjectUserId ?? '',
      entry.targetOrgId ?? '',
      entry.reason,
      entry.clientIp,
      entry.userAgent,
      formatIsoUtc(entry.inspectedAt),
      entry.inspectedBy ?? '',
      entry.detail === undefined || entry.detail === null ? '' : JSON.stringify(entry.detail),
    ]);
  }
  return csvText(rows);
}

/** Builds a formula-safe UTF-8 BOM CSV for admin privilege grant/revocation history. */
export function privilegeCsvText(entries: readonly AdminPrivilegeEntry[]): string {
  const rows: ExportCell[][] = [
    [
      'id',
      'created_at_utc',
      'granted',
      'target_user_id',
      'actor_channel',
      'actor_user_id',
      'reason',
      'client_ip',
    ],
  ];
  for (const entry of entries) {
    rows.push([
      entry.id,
      formatIsoUtc(entry.createdAt),
      entry.granted ? 'granted' : 'revoked',
      entry.targetUserId,
      entry.actorChannel,
      entry.actorUserId ?? '',
      entry.reason,
      entry.clientIp,
    ]);
  }
  return csvText(rows);
}

/** Builds a formula-safe UTF-8 BOM CSV for the de-identified privacy destruction register. */
export function destructionCsvText(entries: readonly PrivacyDestructionEntry[]): string {
  const rows: ExportCell[][] = [
    [
      'id',
      'created_at_utc',
      'kind',
      'actor_channel',
      'actor_user_id',
      'subject_ref',
      'destroyed_items',
      'reason',
    ],
  ];
  for (const entry of entries) {
    rows.push([
      entry.id,
      formatIsoUtc(entry.createdAt),
      entry.kind,
      entry.actorChannel,
      entry.actorUserId ?? '',
      entry.subjectRef,
      destroyedItemsSummary(entry.destroyedItems),
      entry.reason,
    ]);
  }
  return csvText(rows);
}

/** Saves structured JSON as a UTF-8 `.json` file dated in the reader's time zone. */
export function downloadOperatorJson(
  data: unknown,
  prefix: string,
  timeZone: string,
  instantMs = Date.now(),
): void {
  const day = dateOfInstant(instantMs, timeZone);
  const name = fileName(`${prefix}-${day}`, '.json', prefix);
  const blob = new Blob([JSON.stringify(data, null, 2)], {
    type: 'application/json;charset=utf-8',
  });
  saveBlob(blob, name);
}

/** Saves CSV text as a UTF-8 `.csv` file dated in the reader's time zone. */
export function downloadOperatorCsv(
  csv: string,
  prefix: string,
  timeZone: string,
  instantMs = Date.now(),
): void {
  const day = dateOfInstant(instantMs, timeZone);
  const name = fileName(`${prefix}-${day}`, '.csv', prefix);
  const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' });
  saveBlob(blob, name);
}

export interface OperatorErrorOptions {
  readonly confirmingPassword?: boolean;
  readonly hasPassword?: boolean | undefined;
}

/** Maps operator API failures into localized operator-facing explanations. */
export function operatorErrorMessage(error: unknown, options: OperatorErrorOptions = {}): string {
  if (!isBackendError(error)) return m.operator_err_generic();
  switch (error.reason) {
    case 'invalid_credentials':
      return m.operator_err_wrong_password();
    case 'password_not_set':
      return m.operator_err_password_not_set();
    case 'last_admin':
      return m.operator_err_last_admin();
    case 'last_org_admin':
      return m.operator_err_last_org_admin();
    case 'not_found':
      return m.operator_err_not_found();
    case 'too_many_requests':
      return m.operator_err_too_many();
    case 'secret_key_required':
      return m.operator_mail_err_no_key();
    default:
      break;
  }
  if (
    error.status === 409 &&
    error.reason === undefined &&
    (options.hasPassword === false || (options.confirmingPassword && options.hasPassword !== true))
  ) {
    return m.operator_err_password_not_set();
  }
  if (error.status === 429) return m.operator_err_too_many();
  if (error.status === 404) return m.operator_err_not_found();
  if (error.status === 400) return m.operator_err_validation();
  return m.operator_err_generic();
}
