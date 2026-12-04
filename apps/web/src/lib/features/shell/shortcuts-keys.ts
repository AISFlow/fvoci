/**
 * Keyboard triggers for the in-app shortcuts help dialog (`ShortcutsDialog`):
 * - `?` outside text inputs (`input`, `textarea`, `select`, `[contenteditable]`,
 *   `[role="textbox"]`, `[data-body-editor]`), without `Ctrl`/`Meta`/`Alt`;
 * - `Mod+/` (`⌘/` on Apple devices, `Ctrl+/` elsewhere) from anywhere on the page.
 *
 * Never triggers while an input method is composing (`isComposing`), on key
 * repeats, or on an event already handled (`defaultPrevented`).
 */
import { inField, isComposing, primaryModifier, shortcutKeys, shortcutLabel } from '$lib/keys.ts';

type KeyPress = Pick<
  KeyboardEvent,
  'key' | 'code' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey' | 'target' | 'defaultPrevented'
> &
  Partial<Pick<KeyboardEvent, 'repeat' | 'isComposing' | 'keyCode'>>;

/** Whether `event` toggles the keyboard shortcuts dialog (`?` outside fields, or `Mod+/` anywhere). */
export function togglesShortcuts(event: KeyPress, platform?: string): boolean {
  if (event.defaultPrevented || event.repeat || isComposing(event)) return false;

  if (primaryModifier(event, platform) && !event.altKey) {
    if (event.key === '/') return true;
    // Allow physical `Slash` fallback for non-Latin layouts, but never hijack
    // another printable ASCII key (e.g. `Ctrl+-` / `⌘-` Zoom Out on ISO layouts).
    return !event.shiftKey && event.code === 'Slash' && !/^[\x21-\x7e]$/.test(event.key);
  }

  if (event.ctrlKey || event.metaKey || event.altKey) return false;
  if (event.key !== '?') return false;
  return !inField(event.target);
}

/** Visible platform-appropriate hint for the trigger button (`⌘/` or `Ctrl+/`). */
export function shortcutsKeysLabel(platform?: string): string {
  return shortcutLabel('/', {}, platform);
}

/** `aria-keyshortcuts` value advertising both `Mod+/` and `?`. */
export function shortcutsKeysNames(platform?: string): string {
  return `${shortcutKeys('/', {}, platform)} ?`;
}
