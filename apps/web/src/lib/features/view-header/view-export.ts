/**
 * Lazy-loaded CSV and iCalendar menu actions for `ViewHeader.svelte`, the
 * lines that open the spreadsheet import, the R&R studio and the board's
 * insights beside them, and the whole of "…" put together (`viewMenuActions`):
 * snapshots `board`, `view`, and `cards()` synchronously when clicked so
 * switching views or filters while the export module downloads never exports
 * another view's cards, and reports chunk load failures to the workspace.
 */
import CalendarPlusIcon from '@lucide/svelte/icons/calendar-plus';
import ChartPieIcon from '@lucide/svelte/icons/chart-pie';
import FileInputIcon from '@lucide/svelte/icons/file-input';
import FileSpreadsheetIcon from '@lucide/svelte/icons/file-spreadsheet';
import GraduationCapIcon from '@lucide/svelte/icons/graduation-cap';

import { loadModule } from '$lib/chunk-reload.svelte.ts';
import type { MenuAction } from '$lib/components/menu/actions.ts';
import { m } from '$lib/i18n/paraglide/messages.js';
import { displayProperty } from '$lib/logic/calendar.ts';
import { isRnrBoard } from '$lib/logic/rnr-schema.ts';
import type { BoardView, Card } from '$lib/logic/wire.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';

export interface ViewExportLoaders {
  csv?: () => Promise<{
    saveViewCsv: (board: BoardStore, view: BoardView, cards: readonly Card[]) => Promise<void>;
  }>;
  ics?: () => Promise<{
    saveViewIcs: (
      board: BoardStore,
      view: BoardView,
      cards: readonly Card[],
      cardHref: (cardId: string) => string,
    ) => void;
  }>;
}

/** Whether the view has a property to put its cards on days by. */
export function canSaveViewIcs(board: BoardStore, view: BoardView): boolean {
  return displayProperty(view.fields.dateProperty, board.board?.cardProperties ?? []) !== undefined;
}

/**
 * "Import spreadsheet…", beside the export, for an editor of the board, where
 * the page offers it (`open`; a public link does not).
 */
export function importSpreadsheetActions(
  board: BoardStore,
  separated: boolean,
  open: (() => void) | undefined,
): MenuAction[] {
  if (!open || !board.canEdit) return [];
  return [
    {
      id: 'import-spreadsheet',
      label: m.board_import_open(),
      icon: FileInputIcon,
      separated,
      run: open,
    },
  ];
}

/**
 * "R&R studio", where the page offers it (`open`; a public link does not):
 * for an editor of any board (who can add a letter's items to it), and for
 * a reader of a board that already holds R&R items (who can follow them and
 * compile the response letter).
 */
export function rnrStudioActions(
  board: BoardStore,
  separated: boolean,
  open: (() => void) | undefined,
): MenuAction[] {
  if (!open || !(board.canEdit || isRnrBoard(board.board?.cardProperties ?? []))) return [];
  return [
    { id: 'rnr-studio', label: m.view_rnr_studio(), icon: GraduationCapIcon, separated, run: open },
  ];
}

/** Builds the CSV (and, when dated, iCalendar) export menu items for a view. */
export function viewExportActions(
  board: BoardStore,
  view: BoardView,
  exportCards: (() => readonly Card[]) | undefined,
  cardHref: ((cardId: string) => string) | undefined,
  separated: boolean,
  loaders?: ViewExportLoaders,
): MenuAction[] {
  if (!exportCards) return [];
  const loadCsv = loaders?.csv ?? (() => import('./view-csv.ts'));
  const loadIcs = loaders?.ics ?? (() => import('./view-ics.ts'));
  const save: MenuAction = {
    id: 'export-csv',
    label: m['ViewHeader.export-csv'](),
    icon: FileSpreadsheetIcon,
    separated,
    run: () => {
      const [currentBoard, currentView, snapshotCards] = [board, view, exportCards()];
      void loadModule(loadCsv, (error) => {
        currentBoard.workspace.report('load', error);
      }).then((mod) => mod?.saveViewCsv(currentBoard, currentView, snapshotCards));
    },
  };
  if (!cardHref || !canSaveViewIcs(board, view)) return [save];
  const href = cardHref;
  const calendar: MenuAction = {
    id: 'export-ics',
    label: m.view_export_ics(),
    icon: CalendarPlusIcon,
    run: () => {
      const [currentBoard, currentView, snapshotCards] = [board, view, exportCards()];
      const urls = new Map(snapshotCards.map((card) => [card.id, href(card.id)]));
      void loadModule(loadIcs, (error) => {
        currentBoard.workspace.report('load', error);
      }).then((mod) => {
        mod?.saveViewIcs(currentBoard, currentView, snapshotCards, (id) => urls.get(id) ?? '');
      });
    },
  };
  return [save, calendar];
}

/** The icon of the board's insights: a button of the row, or a line of "…". */
export const INSIGHTS_ICON = ChartPieIcon;

/**
 * "Insights", where "…" holds them (`open`: in the folded row, where the
 * row has no button for them), for every reader of the board.
 */
export function insightsActions(separated: boolean, open: (() => void) | undefined): MenuAction[] {
  if (!open) return [];
  return [{ id: 'insights', label: m.insights_open(), icon: ChartPieIcon, separated, run: open }];
}

/** What "…" offers beside the tools it holds. */
export interface ViewMenuOptions {
  exportCards: (() => readonly Card[]) | undefined;
  cardHref: ((cardId: string) => string) | undefined;
  onImportSpreadsheet: (() => void) | undefined;
  onOpenRnrStudio: (() => void) | undefined;
  /** Opens the insights from "…"; undefined where the row has a button for them. */
  onOpenInsights: (() => void) | undefined;
}

/**
 * The lines of "…": the tools it holds (`tools`, an editor's), the imports,
 * the file of the view, then the board's insights, each kind parted from
 * the one before it.
 */
export function viewMenuActions(
  board: BoardStore,
  view: BoardView,
  tools: readonly MenuAction[],
  options: ViewMenuOptions,
): MenuAction[] {
  const spreadsheet = importSpreadsheetActions(
    board,
    tools.length > 0,
    options.onImportSpreadsheet,
  );
  const studio = rnrStudioActions(
    board,
    tools.length > 0 && spreadsheet.length === 0,
    options.onOpenRnrStudio,
  );
  const importing = [...spreadsheet, ...studio];
  const separated = tools.length > 0 && importing.length === 0;
  const exports = viewExportActions(board, view, options.exportCards, options.cardHref, separated);
  const before = [...tools, ...importing, ...exports];
  return [...before, ...insightsActions(before.length > 0, options.onOpenInsights)];
}
