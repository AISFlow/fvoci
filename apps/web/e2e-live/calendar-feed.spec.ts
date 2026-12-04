/**
 * Live `.ics` calendar subscription feed end-to-end against the real server:
 * issuing a secret feed link in Account Settings (both desktop and 390px mobile),
 * one-time display and copy of HTTP(S) and `webcal://` URLs, fetching the live
 * RFC 5545 feed (cards, course meetings/exams, unit reviews, 0% personal diary
 * exposure), rotating with confirmation warning, and revoking immediately.
 */
import { expect, request, test, type Page } from '@playwright/test';

import { clipboardPermissions } from '../e2e/keyboard.support.ts';

import { person, register, type Schemas, signedIn, signInOnPage, watchErrors } from './support.ts';

test.use({ locale: 'en-US' });

const DIARY_SENTINEL = 'SECRET_DIARY_LIVE_E2E_0xBEEF';

function utcDateOffset(days: number): string {
  const date = new Date(Date.now() + days * 24 * 60 * 60 * 1_000);
  return date.toISOString().slice(0, 10);
}

async function openCalendarFeedSection(page: Page) {
  await page.getByTestId('open-settings').click();
  const section = page.getByTestId('settings-dialog').getByTestId('calendar-feed');
  await section.scrollIntoViewIfNeeded();
  await expect(section).toBeVisible();
  return section;
}

test('issues, fetches, rotates, and revokes a live .ics feed without leaking diaries', async ({
  page,
  baseURL,
}) => {
  const base = baseURL ?? '';
  const who = person('calfeed');
  await register(base, who);
  const api = await signedIn(base, who);

  const me = (await (await api.get('/api/v1/users/me')).json()) as Schemas['Me'];
  const workspaces = (await (
    await api.get('/api/v1/users/me/workspaces')
  ).json()) as Schemas['UserWorkspace'][];
  const sharedWs = workspaces.find((ws) => ws.kind === 'shared') ?? workspaces[0];
  const personalWs = workspaces.find((ws) => ws.kind === 'personal');
  if (!sharedWs || !personalWs) {
    throw new Error('expected both shared and personal workspaces');
  }

  const dueDate = utcDateOffset(3);
  const examDate = utcDateOffset(5);
  const reviewDate = utcDateOffset(4);
  const todayDate = utcDateOffset(0);

  // Create a due board + assigned card.
  const boardRes = await api.post(`/api/v1/w/${sharedWs.id}/boards`, {
    data: {
      visibility: 'open',
      title: 'Calendar Feed Board',
      dueDatePropertyId: 'due',
      cardProperties: [
        { id: 'assignee', name: 'Assignee', type: 'person', options: [] },
        { id: 'due', name: 'Due', type: 'date', options: [] },
      ],
    },
  });
  expect(boardRes.status()).toBe(201);
  const board = (await boardRes.json()) as Schemas['Container'];
  const cardRes = await api.post(`/api/v1/w/${sharedWs.id}/boards/${board.id}/cards`, {
    data: {
      title: 'Release Calendar Feed',
      properties: { assignee: me.id, due: { from: dueDate } },
    },
  });
  expect(cardRes.status()).toBe(201);

  // Create a course with meeting, exam, and scheduled unit review.
  const courseRes = await api.post(`/api/v1/w/${sharedWs.id}/courses`, {
    data: { visibility: 'private', title: 'Systems Course' },
  });
  expect(courseRes.status()).toBe(201);
  const course = (await courseRes.json()) as Schemas['Container'];
  const unitRes = await api.post(`/api/v1/w/${sharedWs.id}/courses/${course.id}/units`, {
    data: { kind: 'unit', title: 'Spaced Review Unit' },
  });
  expect(unitRes.status()).toBe(201);
  const unit = (await unitRes.json()) as Schemas['Unit'];
  expect(
    (
      await api.post(`/api/v1/w/${sharedWs.id}/courses/${course.id}/meetings`, {
        data: {
          title: 'Weekly Sync',
          startsAt: Date.now() + 2 * 24 * 60 * 60 * 1_000,
          location: 'Room 101',
          notes: 'Review milestones',
        },
      })
    ).status(),
  ).toBe(201);
  expect(
    (
      await api.post(`/api/v1/w/${sharedWs.id}/courses/${course.id}/exams`, {
        data: {
          title: 'Final Exam',
          examDate,
          maxScore: 100,
          description: 'Cumulative test',
        },
      })
    ).status(),
  ).toBe(201);
  expect(
    (
      await api.post(`/api/v1/w/${sharedWs.id}/courses/${course.id}/units/${unit.id}/reviews`, {
        data: { scheduledDate: reviewDate, intervalDays: 3 },
      })
    ).status(),
  ).toBe(201);

  // Create a personal diary entry on today's date — must never leak into the .ics feed.
  const diaryRes = await api.post(`/api/v1/w/${personalWs.id}/diaries`, { data: {} });
  expect(diaryRes.status()).toBe(201);
  const diary = (await diaryRes.json()) as Schemas['Container'];
  const entryRes = await api.post(`/api/v1/w/${personalWs.id}/diaries/${diary.id}/entries`, {
    data: { date: todayDate, place: DIARY_SENTINEL },
  });
  expect(entryRes.status()).toBe(201);
  const entry = (await entryRes.json()) as { id: string; updatedAt: number };
  expect(
    (
      await api.patch(`/api/v1/w/${personalWs.id}/diaries/${diary.id}/entries/${entry.id}`, {
        data: {
          readAt: entry.updatedAt,
          body: {
            type: 'doc',
            content: [{ type: 'paragraph', content: [{ type: 'text', text: DIARY_SENTINEL }] }],
          },
        },
      })
    ).status(),
  ).toBe(200);

  const errors = watchErrors(page);
  const engine = page.context().browser()?.browserType().name() ?? 'chromium';
  const perms = clipboardPermissions(engine);
  if (perms.length > 0) await page.context().grantPermissions(perms);

  await page.goto('/');
  await signInOnPage(page, who);

  const section = await openCalendarFeedSection(page);
  await section.getByTestId('calendar-feed-issue').click();

  const issued = section.getByTestId('calendar-feed-issued');
  await expect(issued).toBeVisible();
  const httpsUrl = (
    (await issued.getByTestId('calendar-feed-https-url').textContent()) ?? ''
  ).trim();
  const webcalUrl = (
    (await issued.getByTestId('calendar-feed-webcal-url').textContent()) ?? ''
  ).trim();
  expect(httpsUrl).toMatch(new RegExp(`^${base}/api/v1/calendar/[A-Za-z0-9_-]+\\.ics$`));
  expect(webcalUrl).toMatch(/^webcal:\/\/.+\/api\/v1\/calendar\/[A-Za-z0-9_-]+\.ics$/);

  // Copy buttons work on Chromium and do not throw on WebKit.
  await issued.getByTestId('calendar-feed-copy-https').click();
  if (engine === 'chromium') {
    await expect(issued.getByTestId('calendar-feed-copy-https')).toHaveText('Copied');
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(httpsUrl);
  }
  await issued.getByTestId('calendar-feed-copy-webcal').click();
  if (engine === 'chromium') {
    await expect(issued.getByTestId('calendar-feed-copy-webcal')).toHaveText('Copied');
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(webcalUrl);
  }

  // Verify 390px mobile layout fits without horizontal overflow.
  await page.setViewportSize({ width: 390, height: 844 });
  const overflow = await section.evaluate((el) => el.scrollWidth - el.clientWidth);
  expect(overflow).toBeLessThanOrEqual(1);
  await page.setViewportSize({ width: 1280, height: 800 });

  // Fetch live .ics feed without any session cookie.
  const anon = await request.newContext({ baseURL: base });
  const firstPath = new URL(httpsUrl).pathname;
  const icsRes = await anon.get(firstPath);
  expect(icsRes.status()).toBe(200);
  expect(icsRes.headers()['content-type']).toBe('text/calendar; charset=utf-8');
  expect(icsRes.headers()['cache-control']).toBe('private, no-store');
  const icsBody = await icsRes.text();
  expect(icsBody).toContain('BEGIN:VCALENDAR\r\n');
  expect(icsBody).toContain('END:VCALENDAR\r\n');
  expect(icsBody).toContain('Release Calendar Feed');
  expect(icsBody).toContain('Weekly Sync');
  expect(icsBody).toContain('Final Exam');
  expect(icsBody).toContain('Review: Spaced Review Unit');
  expect(icsBody).not.toContain(DIARY_SENTINEL);

  // Dismiss one-time panel, reopen settings, verify URL is never re-exposed and last synced shows.
  await issued.getByTestId('calendar-feed-done').click();
  await expect(section.getByTestId('calendar-feed-issued')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('settings-dialog')).toHaveCount(0);

  const reopened = await openCalendarFeedSection(page);
  await expect(reopened.getByTestId('calendar-feed-issued')).toHaveCount(0);
  await expect(reopened.getByTestId('calendar-feed-active')).toContainText('Last synced');

  // Rotate link after confirming warning dialog -> old URL immediately returns 404.
  await reopened.getByTestId('calendar-feed-rotate').click();
  const rotateDialog = page.getByRole('alertdialog');
  await expect(rotateDialog).toContainText('stop working immediately');
  await rotateDialog.getByRole('button', { name: 'Rotate link' }).click();

  const rotatedPanel = reopened.getByTestId('calendar-feed-issued');
  await expect(rotatedPanel).toBeVisible();
  const rotatedUrl = (
    (await rotatedPanel.getByTestId('calendar-feed-https-url').textContent()) ?? ''
  ).trim();
  expect(rotatedUrl).not.toBe(httpsUrl);
  expect((await anon.get(firstPath)).status()).toBe(404);
  const rotatedPath = new URL(rotatedUrl).pathname;
  expect((await anon.get(rotatedPath)).status()).toBe(200);

  // Revoke link -> new URL immediately returns 404 and section returns to inactive state.
  await reopened.getByTestId('calendar-feed-revoke').click();
  const revokeDialog = page.getByRole('alertdialog');
  await revokeDialog.getByRole('button', { name: 'Revoke subscription' }).click();
  await expect(reopened.getByTestId('calendar-feed-issue')).toBeVisible();
  expect((await anon.get(rotatedPath)).status()).toBe(404);

  await anon.dispose();
  await api.dispose();
  expect(errors).toEqual([]);
});
