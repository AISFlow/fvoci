/** What follows `/w/{workspace}` in an address: a board, wiki, diary, course, trip, graph or studio (`route-path.ts`). */
import type { Route } from './route-path.ts';
import { tripAddress } from './trip-route.ts';

/** A four-digit year (`0001`–`9999`) for a diary page's `?year=YYYY` query; undefined for anything else. */
export function diaryYear(raw: string | null | undefined): string | undefined {
  return raw && /^\d{4}$/.test(raw) && raw !== '0000' ? raw : undefined;
}

/** `/w/{workspace}/containers/{container}/files/{file}/studio`, given what follows `containers`. */
function studioRoute(workspaceId: string, segments: readonly string[]): Route {
  const [containerId, files, fileId, studio, ...rest] = segments;
  if (!containerId || files !== 'files' || !fileId || studio !== 'studio' || rest.length > 0) {
    return { kind: 'unknown' };
  }
  return { kind: 'studio', workspaceId, containerId, fileId };
}

/** The route of `/w/{workspace}/…`, given every segment of the path after the base path and the query. */
export function workspaceRoute(segments: readonly string[], search: string): Route {
  const [w, workspaceId, section, boardId, viewId, cardId, ...rest] = segments;
  if (w !== 'w' || workspaceId === undefined) return { kind: 'unknown' };
  if (section === 'wikis' && boardId !== undefined && cardId === undefined) {
    return {
      kind: 'wiki',
      workspaceId,
      wikiId: boardId,
      ...(viewId !== undefined ? { pageId: viewId } : {}),
    };
  }
  if (section === 'diaries' && boardId !== undefined && cardId === undefined) {
    const rawYear = viewId !== undefined ? new URLSearchParams(search).get('year') : null;
    const year = diaryYear(rawYear);
    return {
      kind: 'diary',
      workspaceId,
      diaryId: boardId,
      ...(viewId !== undefined ? { monthDay: viewId } : {}),
      ...(year ? { year } : {}),
    };
  }
  if (section === 'courses' && boardId !== undefined && cardId === undefined) {
    const params = new URLSearchParams(search);
    const rawTab = params.get('tab');
    const courseTab = rawTab === 'meetings' || rawTab === 'exams' ? rawTab : undefined;
    const rawMeeting = courseTab === 'meetings' ? params.get('meeting') : null;
    const meetingId = rawMeeting ? rawMeeting : undefined;
    return {
      kind: 'course',
      workspaceId,
      courseId: boardId,
      ...(viewId !== undefined ? { unitId: viewId } : {}),
      ...(courseTab ? { courseTab } : {}),
      ...(meetingId ? { meetingId } : {}),
    };
  }
  if (section === 'trips') return tripAddress(workspaceId, boardId, viewId, search);
  if (section === 'learning' && boardId === 'today' && viewId === undefined) {
    return { kind: 'learningToday', workspaceId };
  }
  if (section === 'containers') return studioRoute(workspaceId, segments.slice(3));
  if (section === 'graph' && boardId === undefined) return { kind: 'graph', workspaceId };
  if (
    section === 'learning' &&
    boardId === 'reviews' &&
    viewId === 'today' &&
    cardId === undefined
  ) {
    return { kind: 'reviewsToday', workspaceId };
  }
  if ((section !== undefined && section !== 'boards') || rest.length > 0) {
    return { kind: 'unknown' };
  }
  if (boardId === undefined) return { kind: 'workspace', workspaceId };
  return {
    kind: 'board',
    workspaceId,
    boardId,
    ...(viewId !== undefined ? { viewId } : {}),
    ...(cardId !== undefined ? { cardId } : {}),
  };
}
