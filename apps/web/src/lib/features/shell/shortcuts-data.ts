/**
 * Platform-aware catalog of real, verified keyboard shortcuts in fvoci,
 * rendered inside `ShortcutsDialogBody.svelte`.
 *
 * Every entry corresponds directly to an active listener or Tiptap extension
 * keymap in the codebase. Reuses `isApplePlatform` from `$lib/keys.ts` so
 * macOS/iOS show `⌥` / `⇧` / `⌘` in native Apple order and Windows/Linux show
 * `Ctrl` / `Alt` / `Shift`.
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import { isApplePlatform } from '$lib/keys.ts';

export type ShortcutCategoryId = 'global' | 'board' | 'editor' | 'docs';

/** One key chord rendered as a sequence of `<kbd>` keycaps (e.g. `['⌘', 'K']` or `['Ctrl', 'K']`). */
export type KeyChord = readonly string[];

export interface ShortcutEntry {
  readonly id: string;
  readonly label: string;
  /** One or more alternative chords separated visually (e.g. `?` or `⌘/`). */
  readonly chords: readonly KeyChord[];
}

export interface ShortcutCategory {
  readonly id: ShortcutCategoryId;
  readonly title: string;
  readonly items: readonly ShortcutEntry[];
}

interface ModOptions {
  mod?: boolean;
  alt?: boolean;
  shift?: boolean;
}

type ChordBuilder = (key: string, options?: ModOptions) => KeyChord;

function combo(apple: boolean, key: string, options: ModOptions = {}): KeyChord {
  const keys: string[] = [];
  if (apple) {
    if (options.alt) keys.push('⌥');
    if (options.shift) keys.push('⇧');
    if (options.mod) keys.push('⌘');
  } else {
    if (options.mod) keys.push('Ctrl');
    if (options.alt) keys.push('Alt');
    if (options.shift) keys.push('Shift');
  }
  keys.push(key);
  return keys;
}

function globalCategory(k: ChordBuilder): ShortcutCategory {
  return {
    id: 'global',
    title: m.shortcuts_cat_global(),
    items: [
      { id: 'search', label: m.shortcuts_global_search(), chords: [k('K', { mod: true })] },
      { id: 'help', label: m.shortcuts_global_help(), chords: [['?'], k('/', { mod: true })] },
      { id: 'escape', label: m.shortcuts_global_escape(), chords: [['Esc']] },
      { id: 'undo', label: m.shortcuts_global_undo(), chords: [k('Z', { mod: true })] },
      {
        id: 'redo',
        label: m.shortcuts_global_redo(),
        chords: [k('Z', { mod: true, shift: true })],
      },
      {
        id: 'notifications-move',
        label: m.shortcuts_global_notifications_move(),
        chords: [['J'], ['K']],
      },
      {
        id: 'notifications-actions',
        label: m.shortcuts_global_notifications_actions(),
        chords: [['E'], ['U'], k('U', { shift: true })],
      },
      { id: 'transfers', label: m.shortcuts_global_transfers(), chords: [['F8']] },
    ],
  };
}

function boardCategory(k: ChordBuilder): ShortcutCategory {
  const click = m.shortcuts_key_click();
  return {
    id: 'board',
    title: m.shortcuts_cat_board(),
    items: [
      {
        id: 'select-toggle',
        label: m.shortcuts_board_select_toggle(),
        chords: [k(click, { mod: true }), k('Enter', { mod: true })],
      },
      {
        id: 'select-range',
        label: m.shortcuts_board_select_range(),
        chords: [k(click, { shift: true }), k('Enter', { shift: true })],
      },
      { id: 'table-select', label: m.shortcuts_board_table_select(), chords: [['X']] },
      {
        id: 'grid-move',
        label: m.shortcuts_board_grid_move(),
        chords: [['↑', '↓', '←', '→'], ['Home'], ['End']],
      },
      { id: 'table-edit', label: m.shortcuts_board_table_edit(), chords: [['Enter'], ['F2']] },
      {
        id: 'reorder-diff',
        label: m.shortcuts_board_reorder_diff(),
        chords: [k('↑', { alt: true }), k('↓', { alt: true })],
      },
      {
        id: 'submit-comment',
        label: m.shortcuts_board_submit_comment(),
        chords: [k('Enter', { mod: true })],
      },
      {
        id: 'save-version',
        label: m.shortcuts_board_save_version(),
        chords: [k('S', { mod: true })],
      },
    ],
  };
}

function editorCategory(k: ChordBuilder): ShortcutCategory {
  const space = m.shortcuts_key_space();
  return {
    id: 'editor',
    title: m.shortcuts_cat_editor(),
    items: [
      { id: 'slash', label: m.shortcuts_editor_slash(), chords: [['/']] },
      { id: 'reference', label: m.shortcuts_editor_reference(), chords: [['[['], ['#']] },
      { id: 'mention-emoji', label: m.shortcuts_editor_mention_emoji(), chords: [['@'], [':']] },
      { id: 'bold', label: m.shortcuts_editor_bold(), chords: [k('B', { mod: true })] },
      { id: 'italic', label: m.shortcuts_editor_italic(), chords: [k('I', { mod: true })] },
      {
        id: 'strike',
        label: m.shortcuts_editor_strike(),
        chords: [k('S', { mod: true, shift: true })],
      },
      {
        id: 'inline-code',
        label: m.shortcuts_editor_inline_code(),
        chords: [k('E', { mod: true })],
      },
      {
        id: 'heading',
        label: m.shortcuts_editor_heading(),
        chords: [k('1–3', { mod: true, alt: true }), k('0', { mod: true, alt: true })],
      },
      {
        id: 'lists',
        label: m.shortcuts_editor_lists(),
        chords: [
          k('7', { mod: true, shift: true }),
          k('8', { mod: true, shift: true }),
          k('9', { mod: true, shift: true }),
        ],
      },
      {
        id: 'quote-code',
        label: m.shortcuts_editor_quote_code(),
        chords: [k('B', { mod: true, shift: true }), k('C', { mod: true, alt: true })],
      },
      { id: 'math', label: m.shortcuts_editor_math(), chords: [['$…$'], ['$$', space]] },
      {
        id: 'close-place',
        label: m.shortcuts_editor_close_place(),
        chords: [k('Enter', { mod: true }), ['Esc']],
      },
      {
        id: 'indent-table',
        label: m.shortcuts_editor_indent_table(),
        chords: [['Tab'], k('Tab', { shift: true })],
      },
      {
        id: 'hard-break',
        label: m.shortcuts_editor_hard_break(),
        chords: [k('Enter', { shift: true })],
      },
      { id: 'tidy', label: m.shortcuts_editor_tidy(), chords: [k('F', { mod: true, alt: true })] },
    ],
  };
}

function docsCategory(k: ChordBuilder): ShortcutCategory {
  return {
    id: 'docs',
    title: m.shortcuts_cat_docs(),
    items: [
      {
        id: 'tree-nav',
        label: m.shortcuts_docs_tree_nav(),
        chords: [['↑', '↓', '←', '→'], ['Enter']],
      },
      {
        id: 'tree-move',
        label: m.shortcuts_docs_tree_move(),
        chords: [k('↑ ↓ ← →', { alt: true })],
      },
      {
        id: 'context-menu',
        label: m.shortcuts_docs_context_menu(),
        chords: [k('F10', { shift: true })],
      },
      { id: 'title-edit', label: m.shortcuts_docs_title_edit(), chords: [['Enter'], ['Esc']] },
      { id: 'docs-save', label: m.shortcuts_docs_save_version(), chords: [k('S', { mod: true })] },
    ],
  };
}

/** Builds all shortcut categories formatted for `platform` (defaults to `navigator.platform`). */
export function shortcutCategories(platform?: string): readonly ShortcutCategory[] {
  const apple = isApplePlatform(platform);
  const k: ChordBuilder = (key, options) => combo(apple, key, options);
  return [globalCategory(k), boardCategory(k), editorCategory(k), docsCategory(k)];
}
