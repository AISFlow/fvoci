/**
 * The insights of a board as the specs reach them: the header's tools,
 * the dialog, its headline counts, charts and their marks, the list of a
 * part's cards, and the way a reader opens it on their screen.
 */
import { expect, type Locator, type Page } from '@playwright/test';

export const header = (page: Page): Locator => page.getByTestId('view-header');
export const tool = (page: Page, name: string): Locator =>
  header(page).locator(`[data-tool="${name}"]`);
export const cards = (page: Page): Locator => page.locator('[data-card]');
export const insights = (page: Page): Locator => page.getByTestId('board-insights');
export const kpi = (page: Page, key: string): Locator =>
  insights(page).locator(`[data-kpi="${key}"]`);
export const chart = (page: Page, testId: string): Locator => insights(page).getByTestId(testId);
/** The bars or legend lines of a chart, by what they say to a screen reader. */
export const marks = (page: Page, testId: string): Locator =>
  chart(page, testId).getByRole('button');
export const labels = (scope: Locator): Promise<(string | null)[]> =>
  scope.evaluateAll((all) => all.map((one) => one.getAttribute('aria-label')));
export const drill = (page: Page): Locator => insights(page).getByTestId('insights-drill');

/**
 * Opens the insights as a reader of that screen does: its button in the
 * row, or "…" where the row is folded (`auto`: whichever the header shows).
 */
export async function openInsights(page: Page, from: 'row' | 'menu' | 'auto'): Promise<void> {
  await expect(tool(page, 'views')).toBeVisible();
  const row = from === 'auto' ? (await tool(page, 'insights').count()) > 0 : from === 'row';
  if (row) {
    await tool(page, 'insights').click();
  } else {
    await expect(tool(page, 'insights')).toHaveCount(0);
    await tool(page, 'more').click();
    await page.getByRole('menuitem', { name: 'Insights', exact: true }).click();
  }
  await expect(insights(page)).toBeVisible();
  await expect(kpi(page, 'total')).toBeVisible();
  // It opens with a zoom from 95%: what it holds is measured once that is over.
  await insights(page).evaluate(async (dialog) => {
    await Promise.all(dialog.getAnimations({ subtree: true }).map((one) => one.finished));
  });
}
