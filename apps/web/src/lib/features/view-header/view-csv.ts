/**
 * The view shown as a CSV file the reader saves (logic/csv.ts): the cards it
 * shows now, filtered, sorted and searched, with the properties it shows.
 * People are named as the board names them, once all of them are known by name,
 * a related card by its title, a file by its name.
 *
 * Not offered on a public link: its views have their people taken out, and
 * a file of them would say something else than the board does.
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import { csvText, tableRows } from '$lib/logic/csv.ts';
import type { DisplayContext } from '$lib/logic/format.ts';
import { isGone, userDisplayName } from '$lib/logic/users.ts';
import {
  cardProperty,
  viewQuery,
  type BoardView,
  type Card,
  type PropertyTemplate,
  type PropertyType,
} from '$lib/logic/wire.ts';
import { fileName, saveBlob } from '$lib/save.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';
import { isBackendError } from '$lib/state/problems.ts';

import { viewTitle } from './texts.ts';

/** The name a person is shown by on the board, as a person property shows them. */
function personName(board: BoardStore): (userId: string) => string {
  const { workspace } = board;
  return (userId) => {
    const user = workspace.user(userId) ?? (userId === workspace.me?.id ? workspace.me : undefined);
    if (!user) return m['centerPanel.unknown-user']();
    // What is left of a deleted account has no name: the card keeps who it was set to.
    return isGone(user) ? m.people_deleted_user() : userDisplayName(user);
  };
}

/** The name of the file: the board's title and the view's, with nothing a system refuses. */
export function csvFileName(boardTitle: string, shownTitle: string): string {
  return fileName(`${boardTitle} - ${shownTitle}`, '.csv', 'view');
}

/** The identifiers the values of `cards` name in the properties of the kinds of `types`, each once. */
function namedIn(
  cards: readonly Card[],
  templates: readonly PropertyTemplate[],
  types: readonly PropertyType[],
): string[] {
  const named = new Set<string>();
  for (const template of templates) {
    if (!types.includes(template.type)) continue;
    for (const card of cards) {
      const value = cardProperty(card, template.id);
      for (const id of Array.isArray(value) ? value : [value]) {
        if (typeof id === 'string' && id !== '') named.add(id);
      }
    }
  }
  return [...named];
}

/** How many names of files are asked at once. */
const FILES_AT_ONCE = 8;

/** The names of the files of `fileIds` that are there; one that is gone has none. */
async function fileNames(
  board: BoardStore,
  fileIds: readonly string[],
): Promise<Map<string, string>> {
  const names = new Map<string, string>();
  for (let at = 0; at < fileIds.length; at += FILES_AT_ONCE) {
    const asked = fileIds.slice(at, at + FILES_AT_ONCE).map(async (fileId) => {
      try {
        const { name } = await board.workspace.backend.fileDetails(board.boardId, fileId);
        names.set(fileId, name);
      } catch (error) {
        // Gone, or not to be read: named by its identifier. Another failure is told as well.
        if (!isBackendError(error) || (error.status !== 403 && error.status !== 404)) {
          board.workspace.report('load', error);
        }
      }
    });
    await Promise.all(asked);
  }
  return names;
}

/**
 * Saves the cards of the view, as it shows them, as a CSV file, once the people
 * they name are known by name and the files they name by theirs.
 */
export async function saveViewCsv(
  board: BoardStore,
  view: BoardView,
  cards: readonly Card[],
): Promise<void> {
  const { workspace } = board;
  const templates = board.board?.cardProperties ?? [];
  const people = [
    ...cards.flatMap((card) => [card.createdBy, card.modifiedBy]),
    ...namedIn(cards, templates, ['person', 'multiPerson']),
  ];
  const [, files] = await Promise.all([
    workspace.learnUsers(people),
    fileNames(board, namedIn(cards, templates, ['file'])),
  ]);
  const context: DisplayContext = {
    locale: workspace.locale,
    timeZone: workspace.regional.timeZone,
    hourCycle: workspace.regional.hourCycle,
    cardTitle: (cardId) => board.cardsById.get(cardId)?.title,
    personName: personName(board),
    fileName: (fileId) => files.get(fileId),
  };
  const rows = tableRows(
    cards,
    templates,
    viewQuery(view),
    m['default-properties.title'](),
    context,
  );
  const boardTitle = board.board?.title || m['Sidebar.untitled-board']();
  const blob = new Blob([csvText(rows)], { type: 'text/csv;charset=utf-8' });
  saveBlob(blob, csvFileName(boardTitle, viewTitle(view)));
}
