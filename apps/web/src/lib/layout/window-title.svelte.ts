/**
 * The window's title, which names what is shown before what holds it:
 * `Item · Container — fvoci`, or `Volume · Date — fvoci` for a diary. The page
 * that shows them names the window while it is shown, and the app's name
 * alone is the title again once it goes.
 *
 * When a child screen (such as `NotFound` or `CheckMailPage`) mounts inside an
 * outer screen that also names the window, the innermost mounted screen wins
 * until it leaves, and the outer screen's title is restored automatically.
 */
export const APP_TITLE = 'fvoci';

interface TitleEntry {
  readonly order: number;
  title: string;
}

let nextOrder = 0;
const activeTitles: TitleEntry[] = [];

function syncDocumentTitle(): void {
  let top: TitleEntry | undefined;
  for (const entry of activeTitles) {
    if (!top || entry.order > top.order) top = entry;
  }
  document.title = top?.title ?? APP_TITLE;
}

/** The title of `parts`, the empty ones left out. */
export function windowTitle(parts: readonly (string | undefined)[]): string {
  const named = parts.map((part) => part?.trim() ?? '').filter((part) => part !== '');
  return named.length === 0 ? APP_TITLE : `${named.join(' · ')} — ${APP_TITLE}`;
}

/** Names the window after what `parts` reads, while the component that calls it is shown. */
export function nameWindow(parts: () => readonly (string | undefined)[]): void {
  const entry: TitleEntry = { order: nextOrder++, title: APP_TITLE };
  $effect(() => {
    if (!activeTitles.includes(entry)) activeTitles.push(entry);
    entry.title = windowTitle(parts());
    syncDocumentTitle();
  });
  $effect(() => {
    return () => {
      const at = activeTitles.indexOf(entry);
      if (at !== -1) activeTitles.splice(at, 1);
      syncDocumentTitle();
    };
  });
}
