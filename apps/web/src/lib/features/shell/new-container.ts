/**
 * Makes what the window of new things asked for in the workspace shown: a
 * board (with its first view and columns, or the review-and-response board of
 * the `academic-rnr` template), a wiki, a course, a diary or a trip. The code
 * of the review board and of the trip comes when one is first made.
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import type { Container } from '$lib/logic/wire.ts';
import { createCourse } from '$lib/state/course-parts.ts';
import { newDiary } from '$lib/state/diary.svelte.ts';
import type { ContainerDraft, NewKind } from '$lib/state/new-container.ts';
import { createWiki } from '$lib/state/wiki-parts.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

export function makeNew(
  workspace: Workspace,
  kind: NewKind,
  draft: ContainerDraft,
): Promise<Container | undefined> {
  switch (kind) {
    case 'board': {
      if (draft.template === 'academic-rnr') {
        const into = workspace.info;
        return import('$lib/state/rnr-board.ts').then(({ newRnrBoard }) =>
          newRnrBoard(workspace, draft, into),
        );
      }
      return workspace.createBoard(
        { ...draft, scaffold: true },
        m['View.NewBoardTitle'](),
        m.shell_new_board_status(),
      );
    }
    case 'wiki':
      return createWiki(workspace, draft);
    case 'course':
      return createCourse(workspace, { ...draft, minimumRole: 'commenter' });
    case 'diary':
      return newDiary(workspace, draft.title);
    case 'trip': {
      // The space is the one shown now, not when the chunk has come.
      const into = workspace.info;
      return import('$lib/state/trip-create.ts').then(({ newTrip }) =>
        newTrip(workspace, draft, into),
      );
    }
  }
}
