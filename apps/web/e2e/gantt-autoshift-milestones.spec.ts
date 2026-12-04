/**
 * End-to-end tests for Gantt dependency violation visual warnings, cascading
 * Auto-shift (topological order, 4 dependency kinds + lag, cycle safety, and
 * single Cmd/Ctrl+Z undo), and Milestone (`◆`) diamond rendering & interactions.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import {
  arrowEnds,
  bar,
  chooseDependencies,
  dayScale,
  gantt,
  openRelated,
  scroller,
  setAfterLinks,
  setDates,
  type Dev,
} from './gantt.support.ts';
import { dialog, Finger, pointOn, undo } from './kanban.support.ts';
import { tabKey } from './keyboard.support.ts';

test.use({ timezoneId: 'Asia/Seoul', locale: 'en-US' });

const row = (page: Page, title: string): Locator =>
  gantt(page)
    .locator('[data-row]')
    .filter({ has: page.locator('[data-row-title]', { hasText: title }) });

const grip = (page: Page, title: string, end: 'start' | 'end'): Locator =>
  row(page, title).locator(`[data-grip="${end}"]`);

const dragged = (page: Page): Locator => gantt(page).locator('[data-bar][data-dragged]');

async function due(page: Page, title: string): Promise<unknown> {
  return page.evaluate((wanted) => {
    const store = (window as unknown as { fvociDev: Dev }).fvociDev.workspace.board;
    const property = store.board.cardProperties.find((each) => each.name === 'Day');
    const card = store.cards.find((each) => each.title === wanted) as
      { fields: { properties: Record<string, unknown> } } | undefined;
    return property ? card?.fields.properties[property.id] : undefined;
  }, title);
}

async function settled(page: Page): Promise<void> {
  let last = -1;
  await expect
    .poll(async () => {
      const now = await scroller(page).evaluate((element) => element.scrollLeft);
      const still = now === last;
      last = now;
      return still;
    })
    .toBe(true);
}

async function centre(page: Page, target: Locator): Promise<void> {
  await target.scrollIntoViewIfNeeded();
  const box = await target.boundingBox();
  const titles = await gantt(page).locator('[data-gantt-corner]').boundingBox();
  const sight = await scroller(page).boundingBox();
  if (!box || !titles || !sight) throw new Error('nothing to centre');
  const middle = (titles.x + titles.width + sight.x + sight.width) / 2;
  await scroller(page).evaluate(
    (element, by) => {
      element.scrollLeft += by;
    },
    box.x + box.width / 2 - middle,
  );
  await settled(page);
}

async function dragTargetByDays(
  page: Page,
  hasTouch: boolean,
  target: Locator,
  days: number,
): Promise<void> {
  await centre(page, target);
  const { width } = await dayScale(page);
  if (hasTouch) {
    const finger = await Finger.on(page);
    const on = await pointOn(target);
    await finger.down(on);
    await expect(dragged(page)).toHaveCount(1);
    await finger.move({ x: on.x + days * width, y: on.y });
    await finger.up();
    await expect(dragged(page)).toHaveCount(0);
    return;
  }
  await target.hover();
  const from = await pointOn(target);
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + days * width, from.y, { steps: 12 });
  await page.mouse.up();
  await expect(dragged(page)).toHaveCount(0);
}

test('violated dependencies highlight arrows and badges with destructive color, dashed line/border, warning icon, and aria-label', async ({
  page,
}, info) => {
  await openRelated(page, info);
  await setDates(page, {
    'Write in the body': { from: '2026-11-12', to: '2026-11-16' },
    'Open a card': { from: '2026-11-14' },
    'Filter, sort and group': { from: '2026-11-13', to: '2026-11-17' },
    'Keep your documents in a wiki': { from: '2026-11-14', to: '2026-11-15' },
  });
  await setAfterLinks(page, {
    // FS 0 violated (starts Nov 14 < Nov 16)
    'Open a card': [{ card: 'Write in the body', kind: 'fs', lagDays: 0 }],
    // SS +3 violated (starts Nov 13 < Nov 15)
    'Filter, sort and group': [{ card: 'Write in the body', kind: 'ss', lagDays: 3 }],
    // FF +1 violated (ends Nov 15 < Nov 18)
    'Keep your documents in a wiki': [{ card: 'Filter, sort and group', kind: 'ff', lagDays: 1 }],
  });

  await expect(gantt(page)).toHaveAttribute('data-late', '3');
  await expect(gantt(page).locator('[data-arrow][data-violated]')).toHaveCount(3);
  await expect(gantt(page).locator('[data-arrow][data-violated] path').first()).toHaveAttribute(
    'stroke-dasharray',
    '6 4',
  );

  const violatedTriggers = gantt(page).locator('[data-arrow-trigger][data-violated]');
  await expect(violatedTriggers).toHaveCount(3);
  for (let i = 0; i < 3; i += 1) {
    const trigger = violatedTriggers.nth(i);
    await expect(trigger.locator('[data-arrow-icon="late"]')).toBeAttached();
    await expect(trigger).toHaveClass(/text-destructive/);
    await expect(trigger).toHaveClass(/border-dashed/);
    await expect(trigger).toHaveAccessibleName(/Out of order\./);
  }
});

test('Auto-shift toggle cascades topological shifts across FS/SS/FF with lag, reverts all in one undo, and stops safely on cycles', async ({
  page,
  hasTouch,
}, info) => {
  await openRelated(page, info);
  await setDates(page, {
    'Write in the body': { from: '2026-11-10', to: '2026-11-12' },
    'Open a card': { from: '2026-11-13' },
    'Filter, sort and group': { from: '2026-11-14', to: '2026-11-17' },
    'Keep your documents in a wiki': { from: '2026-11-16', to: '2026-11-18' },
  });
  await setAfterLinks(page, {
    'Open a card': [{ card: 'Write in the body', kind: 'fs', lagDays: 1 }],
    'Filter, sort and group': [{ card: 'Open a card', kind: 'ss', lagDays: 1 }],
    'Keep your documents in a wiki': [{ card: 'Filter, sort and group', kind: 'ff', lagDays: 1 }],
  });

  const toggle = page.getByTestId('gantt-autoshift');
  await toggle.scrollIntoViewIfNeeded();
  await expect(toggle).toBeVisible();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');

  // Keyboard toggle ON via Space
  await toggle.focus();
  await page.keyboard.press('Space');
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await expect(gantt(page)).toHaveAttribute('data-autoshift', '');

  // Drag predecessor "Write in the body" 4 days later -> Nov 14..16:
  // - "Open a card" (FS +1, milestone): shifts to Nov 17
  // - "Filter, sort and group" (SS +1, 4-day bar): shifts to Nov 18..21
  // - "Keep your documents in a wiki" (FF +1, 3-day bar): shifts to Nov 20..22
  await dragTargetByDays(page, hasTouch, bar(page, 'Write in the body'), 4);
  await expect(page.locator('[data-settling]')).toHaveCount(0);

  expect(await due(page, 'Write in the body')).toEqual({
    from: '2026-11-14',
    to: '2026-11-16',
  });
  expect(await due(page, 'Open a card')).toEqual({ from: '2026-11-17' });
  expect(await due(page, 'Filter, sort and group')).toEqual({
    from: '2026-11-18',
    to: '2026-11-21',
  });
  expect(await due(page, 'Keep your documents in a wiki')).toEqual({
    from: '2026-11-20',
    to: '2026-11-22',
  });
  await expect(gantt(page)).toHaveAttribute('data-late', '0');

  // Single undo (`ControlOrMeta+z` on desktop, `undo` helper waiting on settling) reverts all 4 cards at once!
  if (!hasTouch) {
    await page.getByTestId('gantt-today').focus();
    await page.keyboard.press('ControlOrMeta+z');
  } else {
    await undo(page);
  }
  await expect
    .poll(() => due(page, 'Write in the body'))
    .toEqual({ from: '2026-11-10', to: '2026-11-12' });
  expect(await due(page, 'Open a card')).toEqual({ from: '2026-11-13' });
  expect(await due(page, 'Filter, sort and group')).toEqual({
    from: '2026-11-14',
    to: '2026-11-17',
  });
  expect(await due(page, 'Keep your documents in a wiki')).toEqual({
    from: '2026-11-16',
    to: '2026-11-18',
  });

  // Cycle safety: introduce a loop and verify Auto-shift drag stops safely without hanging
  await setAfterLinks(page, {
    'Write in the body': [{ card: 'Open a card', kind: 'fs', lagDays: 0 }],
  });
  await expect(page.getByTestId('gantt-loops')).toBeVisible();
  await dragTargetByDays(page, hasTouch, bar(page, 'Write in the body'), 3);
  await expect(page.locator('[data-settling]')).toHaveCount(0);
  expect(await due(page, 'Write in the body')).toEqual({
    from: '2026-11-13',
    to: '2026-11-15',
  });
  // Cyclic successor was not looped infinitely
  expect(await due(page, 'Open a card')).toEqual({ from: '2026-11-13' });
  await expect(page.getByTestId('gantt-autoshift-status')).toContainText(
    'Stopped auto-shift safely at a dependency loop.',
  );

  // Turning dependencies off hides the Auto-shift toggle and clears data-autoshift
  await chooseDependencies(page, '(none)');
  await expect(page.getByTestId('gantt-autoshift')).toHaveCount(0);
  await expect(gantt(page)).not.toHaveAttribute('data-autoshift');
});

test('single-day cards render as Milestone diamonds (`◆`) with right-side labels, tip-anchored arrows, and clean diamond-tip click/drag at week and month zoom', async ({
  page,
  hasTouch,
}, info) => {
  await openRelated(page, info);
  await setAfterLinks(page, {
    'Open a card': [{ card: 'Write in the body', kind: 'fs', lagDays: 0 }],
    'Keep your documents in a wiki': [{ card: 'Open a card', kind: 'fs', lagDays: 0 }],
  });
  const milestoneRow = row(page, 'Open a card');
  const milestoneBar = bar(page, 'Open a card');
  const milestoneDiamond = milestoneRow.locator('[data-milestone-diamond]');
  const rangeBar = bar(page, 'Filter, sort and group');

  // 1-day card has diamond marker + right-side label; multi-day card does not
  await expect(milestoneBar).toHaveAttribute('data-milestone', '');
  await expect(milestoneBar).toHaveAttribute('aria-roledescription', 'Milestone');
  await expect(milestoneDiamond).toBeVisible();
  await expect(milestoneRow.locator('[data-milestone-label]')).toHaveText('Open a card');
  await expect(rangeBar).not.toHaveAttribute('data-milestone');

  // Incoming & outgoing dependency arrows anchor at the diamond's outer visual tips at week AND month zoom
  const checkMilestoneArrows = async (): Promise<void> => {
    await centre(page, milestoneBar);
    const incoming = await arrowEnds(page, 'Write in the body', 'Open a card');
    const outgoing = await arrowEnds(page, 'Open a card', 'Keep your documents in a wiki');
    const dBox = await milestoneDiamond.boundingBox();
    if (!dBox) throw new Error('missing milestone diamond box');
    expect(Math.abs(incoming.end.x - dBox.x)).toBeLessThan(2);
    expect(Math.abs(outgoing.start.x - (dBox.x + dBox.width))).toBeLessThan(2);
  };
  await checkMilestoneArrows();

  // Clicking the outer left/right tips of the milestone diamond opens the card instead of resizing
  if (!hasTouch) {
    for (const zoomOut of [false, true]) {
      if (zoomOut) {
        await page.getByTestId('gantt-zoom-out').click();
        await expect(gantt(page)).toHaveAttribute('data-zoom', 'month');
        await checkMilestoneArrows();
      }
      await centre(page, milestoneBar);
      const dBox = await milestoneDiamond.boundingBox();
      if (!dBox) throw new Error('missing milestone diamond box');
      const tipY = dBox.y + dBox.height / 2;
      // Click right outer tip inside the diamond (1px inside right edge) -> opens card, stays 1-day
      await page.mouse.click(dBox.x + dBox.width - 1, tipY);
      await expect(dialog(page)).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(dialog(page)).toHaveCount(0);
      // Click left outer tip inside the diamond (1px inside left edge) -> opens card, stays 1-day
      await page.mouse.click(dBox.x + 1, tipY);
      await expect(dialog(page)).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(dialog(page)).toHaveCount(0);
      expect(await due(page, 'Open a card')).toEqual({ from: '2026-11-12' });
    }
    // Zoom back to week for drag/resize assertions
    await page.getByTestId('gantt-zoom-in').click();
    await expect(gantt(page)).toHaveAttribute('data-zoom', 'week');

    // Dragging from the right tip of the diamond MOVES the milestone (does NOT resize it)
    await centre(page, milestoneBar);
    const { width } = await dayScale(page);
    const dBox = await milestoneDiamond.boundingBox();
    if (!dBox) throw new Error('missing milestone diamond box');
    const tipX = dBox.x + dBox.width - 1;
    const tipY = dBox.y + dBox.height / 2;
    await page.mouse.move(tipX, tipY);
    await page.mouse.down();
    await page.mouse.move(tipX + 2 * width, tipY, { steps: 12 });
    await page.mouse.up();
    await expect(dragged(page)).toHaveCount(0);
    await expect(page.locator('[data-settling]')).toHaveCount(0);
    expect(await due(page, 'Open a card')).toEqual({ from: '2026-11-14' });
    await expect(milestoneBar).toHaveAttribute('data-milestone', '');
  } else {
    // Dragging the milestone moves it while keeping it a milestone diamond
    await dragTargetByDays(page, hasTouch, milestoneBar, 2);
    await expect(page.locator('[data-settling]')).toHaveCount(0);
    expect(await due(page, 'Open a card')).toEqual({ from: '2026-11-14' });
    await expect(milestoneBar).toHaveAttribute('data-milestone', '');
  }

  // Dragging its end grip (outside the diamond tip) stretches it into a multi-day range bar
  if (!hasTouch) {
    await milestoneRow.hover();
    await dragTargetByDays(page, false, grip(page, 'Open a card', 'end'), 2);
    await expect(page.locator('[data-settling]')).toHaveCount(0);
    expect(await due(page, 'Open a card')).toEqual({ from: '2026-11-14', to: '2026-11-16' });
    await expect(milestoneBar).not.toHaveAttribute('data-milestone');
    await undo(page);
    await expect(milestoneBar).toHaveAttribute('data-milestone', '');
  }

  // Keyboard navigation and Enter to open card work on milestones identically
  await page.getByTestId('gantt-undated').focus();
  await page.keyboard.press(await tabKey(page));
  await page.keyboard.press('Home');
  await expect(milestoneBar).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  await expect(milestoneBar).toBeFocused();
});
