/**
 * The studio's keys. Saving is Ctrl+S (⌘S on Apple devices). Going to one of
 * the first nine tabs and closing the tab shown take neither the browser's
 * own keys (Ctrl+1–9 and Ctrl+W, ⌘1–9 and ⌘W, which it keeps for its tabs)
 * nor keys that type a character: Alt+1–9 and Alt+W elsewhere, ⌃1–9 and ⌃W
 * on Apple devices, where Option types one (⌥1 is ¡). AltGr, which is Ctrl
 * with Alt, is left to type. Where the browser leaves Ctrl+1–9 (⌘1–9) to the
 * page, as an installed app does, they go to the tabs as well.
 */
import { isApplePlatform, isSaveKey, primaryModifier } from '$lib/keys.ts';

export type StudioKey =
  | { readonly kind: 'save' }
  | { readonly kind: 'tab'; readonly index: number }
  | { readonly kind: 'close' };

type Pressed = Pick<KeyboardEvent, 'key' | 'code' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>;

/** The tabs' modifier alone: Control on Apple devices, Alt elsewhere. */
function tabModifier(event: Pressed, platform?: string): boolean {
  return isApplePlatform(platform)
    ? event.ctrlKey && !event.metaKey && !event.altKey
    : event.altKey && !event.ctrlKey && !event.metaKey;
}

/** What a key press asks of the studio, if anything. Keys are read by where they are (`code`). */
export function studioKey(event: Pressed, platform?: string): StudioKey | undefined {
  if (isSaveKey(event, platform)) return { kind: 'save' };
  if (event.shiftKey) return undefined;
  const digit = /^Digit([1-9])$/.exec(event.code)?.[1];
  if (digit) {
    const browsers = primaryModifier(event, platform) && !event.altKey;
    return tabModifier(event, platform) || browsers
      ? { kind: 'tab', index: Number(digit) - 1 }
      : undefined;
  }
  return event.code === 'KeyW' && tabModifier(event, platform) ? { kind: 'close' } : undefined;
}

/** The hint of the key to the tab at `index` (from 0): ⌃1 on Apple devices, Alt+1 elsewhere. */
export function tabKeyLabel(index: number, platform?: string): string {
  return `${isApplePlatform(platform) ? '⌃' : 'Alt+'}${index + 1}`;
}

/** The hint of the key that closes the tab shown: ⌃W on Apple devices, Alt+W elsewhere. */
export function closeKeyLabel(platform?: string): string {
  return isApplePlatform(platform) ? '⌃W' : 'Alt+W';
}
