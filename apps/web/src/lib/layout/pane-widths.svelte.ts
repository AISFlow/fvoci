/**
 * Per-browser layout geometry and frame preferences, persisted in `localStorage`
 * with safe fallbacks and range clamping:
 * - `sidebarWidth`: 256 default (`200..420`)
 * - `treeWidth`: 288 default (`220..480`) for wiki and course TOC columns
 * - `ganttTitleWidth`: 224 default (`160..440`) for the Gantt title column
 * - `cardDialogWidth`: 768 default (`640..min(1280, 90vw)`)
 * - `cardPanelWidth`: 520 default (`400..min(960, 68vw)`)
 * - `cardPreferredFrame`: `'dialog' | 'panel'` on `expanded` desktop screens
 * - `wideContent`: `false` (768px `max-w-3xl`) or `true` (full width) for documents
 *
 * A column beside content is shown no wider than its box leaves `CONTENT_ROOM`
 * for that content (`roomMax`); the stored width is kept for a wider window.
 * Along a pointer drag the widths are saved once, when it ends (`holdSaves`).
 */

export const PANE_WIDTHS_STORAGE_KEY = 'fvoci:pane-widths';

export const SIDEBAR_WIDTH = { default: 256, min: 200, max: 420 } as const;
export const TREE_WIDTH = { default: 288, min: 220, max: 480 } as const;
export const GANTT_TITLE_WIDTH = { default: 224, min: 160, max: 440 } as const;
export const CARD_DIALOG_WIDTH = {
  default: 768,
  min: 640,
  max: 1280,
  maxViewportRatio: 0.9,
} as const;
export const CARD_PANEL_WIDTH = {
  default: 520,
  min: 400,
  max: 960,
  maxViewportRatio: 0.68,
} as const;

export const KEYBOARD_RESIZE_STEP = 16;

/** What a column beside content leaves for it: the page of a wiki or a unit, the days of a Gantt. */
export const CONTENT_ROOM = 256;

export type CardPreferredFrame = 'dialog' | 'panel';

export interface StoredPaneWidths {
  sidebarWidth: number;
  treeWidth: number;
  ganttTitleWidth: number;
  cardDialogWidth: number;
  cardPanelWidth: number;
  cardPreferredFrame: CardPreferredFrame;
  wideContent: boolean;
}

/** Clamps a pixel width to `[min, max]` as a whole integer. */
export function clampWidth(value: number, min: number, max: number): number {
  const upper = Math.max(min, max);
  if (!Number.isFinite(value)) return Math.round(min);
  return Math.round(Math.min(upper, Math.max(min, value)));
}

/**
 * The widest a column of `range` may be shown in a box `room` pixels wide, so
 * that `CONTENT_ROOM` stays beside it. A box not measured yet (`0`) sets no limit.
 */
export function roomMax(
  range: { readonly min: number; readonly max: number },
  room: number,
): number {
  if (!(room > 0) || !Number.isFinite(room)) return range.max;
  return Math.max(range.min, Math.min(range.max, Math.floor(room - CONTENT_ROOM)));
}

/** Upper bound for the centered card dialog at `viewportWidth` (`min(1280, 90vw)`). */
export function maxCardDialogWidth(viewportWidth: number): number {
  if (!(viewportWidth > 0) || !Number.isFinite(viewportWidth)) return CARD_DIALOG_WIDTH.max;
  return Math.max(
    CARD_DIALOG_WIDTH.min,
    Math.min(CARD_DIALOG_WIDTH.max, Math.floor(viewportWidth * CARD_DIALOG_WIDTH.maxViewportRatio)),
  );
}

/** Upper bound for the right card panel at `viewportWidth` (`min(960, 68vw)`). */
export function maxCardPanelWidth(viewportWidth: number): number {
  if (!(viewportWidth > 0) || !Number.isFinite(viewportWidth)) return CARD_PANEL_WIDTH.max;
  return Math.max(
    CARD_PANEL_WIDTH.min,
    Math.min(CARD_PANEL_WIDTH.max, Math.floor(viewportWidth * CARD_PANEL_WIDTH.maxViewportRatio)),
  );
}

function readNumber(raw: unknown, fallback: number, min: number, max: number): number {
  if (typeof raw !== 'number' || !Number.isFinite(raw)) return clampWidth(fallback, min, max);
  return clampWidth(raw, min, max);
}

/** Validates and clamps an untrusted JSON payload from `localStorage`. */
export function readStoredPaneWidths(raw: unknown, viewportWidth = 0): StoredPaneWidths {
  const source = (typeof raw === 'object' && raw !== null ? raw : {}) as Record<string, unknown>;
  return {
    sidebarWidth: readNumber(
      source.sidebarWidth,
      SIDEBAR_WIDTH.default,
      SIDEBAR_WIDTH.min,
      SIDEBAR_WIDTH.max,
    ),
    treeWidth: readNumber(source.treeWidth, TREE_WIDTH.default, TREE_WIDTH.min, TREE_WIDTH.max),
    ganttTitleWidth: readNumber(
      source.ganttTitleWidth,
      GANTT_TITLE_WIDTH.default,
      GANTT_TITLE_WIDTH.min,
      GANTT_TITLE_WIDTH.max,
    ),
    cardDialogWidth: readNumber(
      source.cardDialogWidth,
      CARD_DIALOG_WIDTH.default,
      CARD_DIALOG_WIDTH.min,
      maxCardDialogWidth(viewportWidth),
    ),
    cardPanelWidth: readNumber(
      source.cardPanelWidth,
      CARD_PANEL_WIDTH.default,
      CARD_PANEL_WIDTH.min,
      maxCardPanelWidth(viewportWidth),
    ),
    cardPreferredFrame: source.cardPreferredFrame === 'panel' ? 'panel' : 'dialog',
    wideContent: source.wideContent === true,
  };
}

function loadFromStorage(): StoredPaneWidths {
  try {
    if (typeof localStorage === 'undefined') return readStoredPaneWidths({});
    const text = localStorage.getItem(PANE_WIDTHS_STORAGE_KEY);
    if (!text) return readStoredPaneWidths({});
    return readStoredPaneWidths(JSON.parse(text));
  } catch {
    return readStoredPaneWidths({});
  }
}

export class PaneWidthsState {
  sidebarWidth = $state<number>(SIDEBAR_WIDTH.default);
  treeWidth = $state<number>(TREE_WIDTH.default);
  ganttTitleWidth = $state<number>(GANTT_TITLE_WIDTH.default);
  cardDialogWidth = $state<number>(CARD_DIALOG_WIDTH.default);
  cardPanelWidth = $state<number>(CARD_PANEL_WIDTH.default);
  cardPreferredFrame = $state<CardPreferredFrame>('dialog');
  wideContent = $state(false);
  /** Holds on saving (drags under way), and whether a save waits for them to end. */
  #held = 0;
  #waiting = false;

  constructor() {
    this.reload();
  }

  get sidebar(): number {
    return this.sidebarWidth;
  }

  get tree(): number {
    return this.treeWidth;
  }

  get ganttTitle(): number {
    return this.ganttTitleWidth;
  }

  setSidebarWidth(px: number): void {
    this.sidebarWidth = clampWidth(px, SIDEBAR_WIDTH.min, SIDEBAR_WIDTH.max);
    this.#save();
  }

  resetSidebarWidth(): void {
    this.sidebarWidth = SIDEBAR_WIDTH.default;
    this.#save();
  }

  setTreeWidth(px: number): void {
    this.treeWidth = clampWidth(px, TREE_WIDTH.min, TREE_WIDTH.max);
    this.#save();
  }

  resetTreeWidth(): void {
    this.treeWidth = TREE_WIDTH.default;
    this.#save();
  }

  setGanttTitleWidth(px: number): void {
    this.ganttTitleWidth = clampWidth(px, GANTT_TITLE_WIDTH.min, GANTT_TITLE_WIDTH.max);
    this.#save();
  }

  resetGanttTitleWidth(): void {
    this.ganttTitleWidth = GANTT_TITLE_WIDTH.default;
    this.#save();
  }

  setCardDialogWidth(px: number, viewportWidth = 0): void {
    this.cardDialogWidth = clampWidth(px, CARD_DIALOG_WIDTH.min, maxCardDialogWidth(viewportWidth));
    this.#save();
  }

  resetCardDialogWidth(): void {
    this.cardDialogWidth = CARD_DIALOG_WIDTH.default;
    this.#save();
  }

  setCardPanelWidth(px: number, viewportWidth = 0): void {
    this.cardPanelWidth = clampWidth(px, CARD_PANEL_WIDTH.min, maxCardPanelWidth(viewportWidth));
    this.#save();
  }

  resetCardPanelWidth(): void {
    this.cardPanelWidth = CARD_PANEL_WIDTH.default;
    this.#save();
  }

  setCardPreferredFrame(frame: CardPreferredFrame): void {
    this.cardPreferredFrame = frame;
    this.#save();
  }

  toggleCardPreferredFrame(): void {
    this.cardPreferredFrame = this.cardPreferredFrame === 'panel' ? 'dialog' : 'panel';
    this.#save();
  }

  setWideContent(wide: boolean): void {
    this.wideContent = wide;
    this.#save();
  }

  toggleWideContent(): void {
    this.wideContent = !this.wideContent;
    this.#save();
  }

  /**
   * Saves wait until the returned release: a drag changes a width at every
   * pointer move and is kept once, when it ends. Releasing twice is once.
   */
  holdSaves(): () => void {
    this.#held += 1;
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.#held -= 1;
      if (this.#held === 0 && this.#waiting) this.#save();
    };
  }

  /** Re-reads `localStorage` into reactive fields. */
  reload(): void {
    const loaded = loadFromStorage();
    this.sidebarWidth = loaded.sidebarWidth;
    this.treeWidth = loaded.treeWidth;
    this.ganttTitleWidth = loaded.ganttTitleWidth;
    this.cardDialogWidth = loaded.cardDialogWidth;
    this.cardPanelWidth = loaded.cardPanelWidth;
    this.cardPreferredFrame = loaded.cardPreferredFrame;
    this.wideContent = loaded.wideContent;
  }

  /** Resets all fields to defaults and removes the `localStorage` entry. */
  resetAll(): void {
    this.sidebarWidth = SIDEBAR_WIDTH.default;
    this.treeWidth = TREE_WIDTH.default;
    this.ganttTitleWidth = GANTT_TITLE_WIDTH.default;
    this.cardDialogWidth = CARD_DIALOG_WIDTH.default;
    this.cardPanelWidth = CARD_PANEL_WIDTH.default;
    this.cardPreferredFrame = 'dialog';
    this.wideContent = false;
    this.#waiting = false;
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.removeItem(PANE_WIDTHS_STORAGE_KEY);
      }
    } catch {
      // Storage unavailable: in-memory defaults still apply.
    }
  }

  #save(): void {
    if (this.#held > 0) {
      this.#waiting = true;
      return;
    }
    this.#waiting = false;
    const snapshot: StoredPaneWidths = {
      sidebarWidth: this.sidebarWidth,
      treeWidth: this.treeWidth,
      ganttTitleWidth: this.ganttTitleWidth,
      cardDialogWidth: this.cardDialogWidth,
      cardPanelWidth: this.cardPanelWidth,
      cardPreferredFrame: this.cardPreferredFrame,
      wideContent: this.wideContent,
    };
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem(PANE_WIDTHS_STORAGE_KEY, JSON.stringify(snapshot));
      }
    } catch {
      // Storage full or restricted: in-memory state still applies for this visit.
    }
  }
}

export const paneWidths = new PaneWidthsState();
