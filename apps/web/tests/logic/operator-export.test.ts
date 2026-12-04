/**
 * CSV formula-injection neutralization and formatting tests for `/admin`
 * register exports (`operator-export.ts`).
 */
import { afterEach, describe, expect, it } from 'vitest';

import {
  auditCsvText,
  destroyedItemsSummary,
  destructionCsvText,
  operatorErrorMessage,
  privilegeCsvText,
} from '$lib/features/operator-admin/operator-export.ts';
import { setLocale } from '$lib/i18n/paraglide/runtime.js';
import { CSV_BOM } from '$lib/logic/csv.ts';
import { BackendError } from '$lib/state/problems.ts';

afterEach(() => {
  void setLocale('en', { reload: false });
});

describe('operator register CSV exports', () => {
  it('escapes spreadsheet formula injection characters (=, +, -, @, tab, CR, NFKD) in audit CSV', () => {
    const csv = auditCsvText([
      {
        id: 'audit-1',
        actorUserId: 'admin-1',
        actorChannel: 'web_admin',
        clientIp: '127.0.0.1',
        userAgent: '+cmd|"/C calc"!A0',
        action: 'user_search',
        subjectUserId: 'user-1',
        targetOrgId: null,
        reason: '=HYPERLINK("https://evil.test","click")',
        outcome: 'succeeded',
        detail: { query: '@SUM(A1:A10)' },
        createdAt: Date.UTC(2026, 3, 1, 12, 0, 0),
        inspectedAt: null,
        inspectedBy: null,
      },
      {
        id: 'audit-2',
        actorUserId: 'admin-1',
        actorChannel: 'web_admin',
        clientIp: '127.0.0.1',
        userAgent: '\t=2+2',
        action: 'policies_update',
        subjectUserId: null,
        targetOrgId: null,
        reason: '-2+3+cmd',
        outcome: 'succeeded',
        detail: null,
        createdAt: Date.UTC(2026, 3, 2, 12, 0, 0),
        inspectedAt: Date.UTC(2026, 3, 3, 9, 0, 0),
        inspectedBy: 'admin-1',
      },
      {
        id: 'audit-3',
        actorUserId: 'admin-1',
        actorChannel: 'web_admin',
        clientIp: '127.0.0.1',
        userAgent: 'Mozilla/5.0',
        action: 'user_search',
        subjectUserId: null,
        targetOrgId: null,
        reason: '＝IMPORTXML("https://evil.test","/")',
        outcome: 'succeeded',
        detail: null,
        createdAt: Date.UTC(2026, 3, 4, 12, 0, 0),
        inspectedAt: null,
        inspectedBy: null,
      },
    ]);

    expect(csv.startsWith(CSV_BOM)).toBe(true);
    expect(csv).toContain(`"'=HYPERLINK(""https://evil.test"",""click"")"`);
    expect(csv).toContain(`"'+cmd|""/C calc""!A0"`);
    expect(csv).toContain(`"'-2+3+cmd"`);
    expect(csv).toContain(`"'\t=2+2"`);
    expect(csv).toContain(`"'＝IMPORTXML(""https://evil.test"",""/"")"`);
  });

  it('escapes formula payloads in privilege and destruction register CSVs', () => {
    const privCsv = privilegeCsvText([
      {
        id: 'priv-1',
        actorUserId: 'admin-1',
        actorChannel: 'web_admin',
        targetUserId: 'user-2',
        granted: true,
        reason: '@admin_grant',
        clientIp: '10.0.0.1',
        createdAt: Date.UTC(2026, 3, 1, 0, 0, 0),
      },
    ]);
    expect(privCsv.startsWith(CSV_BOM)).toBe(true);
    expect(privCsv).toContain('"\'@admin_grant"');
    expect(privCsv).toContain('"granted"');

    const destCsv = destructionCsvText([
      {
        id: 'dest-1',
        subjectRef: 'sha256:0123456789abcdef',
        kind: 'account_erased_operator',
        actorChannel: 'web_admin',
        actorUserId: 'admin-1',
        reason: '\r=1+1',
        destroyedItems: { sessions: 2, apiTokens: 1 },
        createdAt: Date.UTC(2026, 3, 1, 0, 0, 0),
      },
    ]);
    expect(destCsv.startsWith(CSV_BOM)).toBe(true);
    expect(destCsv).toContain('"\'\r=1+1"');
    expect(destCsv).toContain('"sessions: 2, apiTokens: 1"');
  });

  it('formats destroyed item summaries consistently', () => {
    expect(destroyedItemsSummary({ sessions: 3, consents: 1 })).toBe('sessions: 3, consents: 1');
    expect(destroyedItemsSummary({})).toBe('0');
    expect(destroyedItemsSummary(null)).toBe('0');
    expect(destroyedItemsSummary(4)).toBe('4');
  });

  it('maps last_org_admin, generalized last_admin, and 409 confirmPassword errors in en and ko', () => {
    void setLocale('en', { reload: false });
    expect(operatorErrorMessage(new BackendError(409, { reason: 'last_org_admin' }))).toContain(
      'shared organization',
    );
    const lastAdminEn = operatorErrorMessage(new BackendError(409, { reason: 'last_admin' }));
    expect(lastAdminEn).toContain('suspend');
    expect(lastAdminEn).toContain('erase');
    expect(operatorErrorMessage(new BackendError(409), { confirmingPassword: true })).toContain(
      'Set a password',
    );
    expect(
      operatorErrorMessage(new BackendError(409), { confirmingPassword: true, hasPassword: true }),
    ).not.toContain('Set a password');
    expect(operatorErrorMessage(new BackendError(409), { hasPassword: false })).toContain(
      'Set a password',
    );
    expect(operatorErrorMessage(new BackendError(409))).not.toContain('Set a password');

    void setLocale('ko', { reload: false });
    expect(operatorErrorMessage(new BackendError(409, { reason: 'last_org_admin' }))).toContain(
      '공유 조직',
    );
    const lastAdminKo = operatorErrorMessage(new BackendError(409, { reason: 'last_admin' }));
    expect(lastAdminKo).toContain('처리정지');
    expect(lastAdminKo).toContain('파기');
    expect(operatorErrorMessage(new BackendError(409), { confirmingPassword: true })).toContain(
      '비밀번호를 설정',
    );
    expect(
      operatorErrorMessage(new BackendError(409), { confirmingPassword: true, hasPassword: true }),
    ).not.toContain('비밀번호를 설정');
  });
});
