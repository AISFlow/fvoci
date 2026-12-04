/** The tabs of the hub of today (`TodayTabs.svelte`), and what each counts. */
export type TodayTab = 'all' | 'learning' | 'reviews';

export interface TodayTabCount {
  id: TodayTab;
  label: string;
  count: number;
  /** More are due than were listed: the count is a floor. */
  more: boolean;
}
