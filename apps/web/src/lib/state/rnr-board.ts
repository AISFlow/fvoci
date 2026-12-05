/**
 * A journal's revise-and-resubmit board (`logic/rnr-schema.ts`): made from
 * the window of new things with its six properties and three views, given
 * the properties it lacks when the R&R studio works on another board, its
 * items added as cards in one step of the history, and its cards' bodies
 * read for the response letter. Fetched only when one of those is asked for,
 * so that neither the shell nor the board carries it.
 */
import { m } from '../i18n/paraglide/messages.js';
import type { DocNode } from '../editor/schema.ts';
import {
  RNR_MARK,
  RNR_ROLES,
  RNR_SEVERITIES,
  RNR_SOURCES,
  RNR_STAGES,
  RNR_TYPES,
  rnrProperties,
  severityOfLabel,
  SEVERITY_LABELS,
  sourceOfLabel,
  SOURCE_LABELS,
  stageOfLabel,
  TEMPLATE_SOURCES,
  type RnrRole,
  type RnrSource,
} from '../logic/rnr-schema.ts';
import {
  createBoardView,
  createId,
  type Container,
  type PropertyColor,
  type PropertyOption,
  type PropertyTemplate,
} from '../logic/wire.ts';

import { CARD_BATCH_LIMIT } from './authority-types.ts';
import type { CardDraft, ViewDraft } from './backend.ts';
import type { BoardStore } from './board.svelte.ts';
import { sendInBatches } from './card-batches.ts';
import type { ContainerDraft } from './new-container.ts';
import type { Workspace } from './workspace.svelte.ts';

/** The most cards one materializing adds: one batch of the board's batch routes. */
export const RNR_BATCH_LIMIT = CARD_BATCH_LIMIT;

const ROLE_NAME: Record<RnrRole, () => string> = {
  source: m.rnr_prop_source,
  code: m.rnr_prop_code,
  severity: m.rnr_prop_severity,
  status: m.rnr_prop_status,
  location: m.rnr_prop_location,
  owner: m.rnr_prop_owner,
};

const STAGE_LABEL = {
  todo: m.rnr_stage_todo,
  analysis: m.rnr_stage_analysis,
  revised: m.rnr_stage_revised,
  answered: m.rnr_stage_answered,
} as const;

const option = (label: string, color: PropertyColor): PropertyOption => ({
  id: createId('none'),
  label,
  color,
});

/** The editors', then each reviewer's: the template's five, then four to nine as a letter names them. */
const SOURCE_COLORS: readonly PropertyColor[] = [
  'purple',
  'pink',
  'blue',
  'green',
  'orange',
  'yellow',
  'brown',
  'red',
  'gray',
  'blue',
  'green',
];
const SEVERITY_COLORS: readonly PropertyColor[] = ['red', 'yellow', 'gray'];
const STAGE_COLORS: readonly PropertyColor[] = ['gray', 'orange', 'blue', 'green'];

/**
 * The options a select of `role` has to have: those it lacks, in their
 * order. A source select has the template's (the editors, three reviewers)
 * and those of `sources`, the items about to be added.
 */
function missingOptions(
  role: RnrRole,
  have: readonly PropertyOption[],
  sources: readonly RnrSource[],
): PropertyOption[] {
  const labels = have.map((one) => one.label);
  if (role === 'source') {
    const known = new Set(labels.map(sourceOfLabel));
    const wanted = new Set([...TEMPLATE_SOURCES, ...sources]);
    return RNR_SOURCES.flatMap((source, at) =>
      known.has(source) || !wanted.has(source)
        ? []
        : [option(SOURCE_LABELS[source], SOURCE_COLORS[at] ?? 'default')],
    );
  }
  if (role === 'severity') {
    const known = new Set(labels.map(severityOfLabel));
    return RNR_SEVERITIES.flatMap((severity, at) =>
      known.has(severity)
        ? []
        : [option(SEVERITY_LABELS[severity], SEVERITY_COLORS[at] ?? 'default')],
    );
  }
  if (role === 'status') {
    const known = new Set(labels.map(stageOfLabel));
    return RNR_STAGES.flatMap((stage, at) =>
      known.has(stage) ? [] : [option(STAGE_LABEL[stage](), STAGE_COLORS[at] ?? 'default')],
    );
  }
  return [];
}

/**
 * The card properties of a board with all of the R&R ones: those it has,
 * a select among them given the options it lacks (a reviewer of `sources`
 * after the third too), and the missing ones after them under the reader's
 * language's names. The same list when nothing is missing.
 */
export function withRnrProperties(
  have: readonly PropertyTemplate[],
  sources: readonly RnrSource[] = [],
): PropertyTemplate[] {
  const found = rnrProperties(have);
  const kept = have.map((property) => {
    const role = RNR_ROLES.find((each) => found[each]?.id === property.id);
    if (!role || RNR_TYPES[role] !== 'select') return property;
    const more = missingOptions(role, property.options, sources);
    return more.length > 0 ? { ...property, options: [...property.options, ...more] } : property;
  });
  const taken = new Set(have.map((property) => property.name.trim().toLowerCase()));
  const added = RNR_ROLES.filter((role) => !found[role]).map((role): PropertyTemplate => {
    const name = ROLE_NAME[role]();
    return {
      id: createId('block'),
      // A board's own "Status" keeps its name; the items' stage is told apart.
      name: taken.has(name.toLowerCase()) ? `${name}${RNR_MARK}` : name,
      type: RNR_TYPES[role],
      options: missingOptions(role, [], sources),
    };
  });
  return [...kept, ...added];
}

/** Whether `next` adds anything to `have` (a property, or an option of one). */
export function addsToProperties(
  have: readonly PropertyTemplate[],
  next: readonly PropertyTemplate[],
): boolean {
  if (next.length !== have.length) return true;
  return next.some((property, at) => property.options.length !== have[at]?.options.length);
}

/** The three views of an R&R board: by reviewer, a table of the items in order, by stage. */
export function rnrViews(properties: readonly PropertyTemplate[]): ViewDraft[] {
  const found = rnrProperties(properties);
  const shown = (roles: readonly RnrRole[]): string[] =>
    roles.flatMap((role) => (found[role] ? [found[role].id] : []));
  const grouped = (title: string, role: RnrRole, roles: readonly RnrRole[]): ViewDraft => {
    const fields = createBoardView().fields;
    const by = found[role];
    fields.viewType = 'board';
    fields.groupBy = by?.id;
    fields.visibleGroups = [...(by?.options.map((one) => one.id) ?? []), ''];
    fields.shownProperties = shown(roles);
    return { title, fields };
  };
  const table = createBoardView().fields;
  table.viewType = 'table';
  table.shownProperties = shown(['code', 'source', 'severity', 'status', 'location', 'owner']);
  const code = found.code;
  table.sort = code ? [{ propertyId: code.id, reversed: false }] : [];
  return [
    grouped(m.rnr_view_by_source(), 'source', ['code', 'severity', 'status', 'owner']),
    { title: m.rnr_view_table(), fields: table },
    grouped(m.rnr_view_by_stage(), 'status', ['code', 'source', 'severity', 'owner']),
  ];
}

/**
 * Makes an R&R board in `into` (the space shown when it was asked for, not
 * when this module came), with its properties and its three views, and puts
 * it in the sidebar; undefined where refused (told). A view after the first
 * that is refused (told) leaves the board with the others: it is given all
 * the same, to be opened.
 */
export async function newRnrBoard(
  workspace: Workspace,
  draft: ContainerDraft,
  into: Workspace['info'],
): Promise<Container | undefined> {
  if (!into) return undefined;
  const cardProperties = withRnrProperties([]);
  const [first, ...rest] = rnrViews(cardProperties);
  if (!first) return undefined;
  try {
    const { board } = await workspace.backend.createBoard(
      into.id,
      {
        title: draft.title || m.rnr_template_title(),
        visibility: draft.visibility,
        icon: '🎓',
        cardProperties,
      },
      first,
    );
    workspace.receiveContainer(board);
    for (const view of rest) {
      try {
        await workspace.backend.createView(board.id, view);
      } catch (error) {
        workspace.report('save', error);
      }
    }
    return board;
  } catch (error) {
    workspace.report('save', error);
    return undefined;
  }
}

/**
 * Gives the board the R&R properties (and options, a reviewer of `sources`
 * among them) it lacks, as one step of
 * the history; the properties it has then. Who may not change the board's
 * properties gets them as they are.
 */
export async function ensureRnrProperties(
  board: BoardStore,
  sources: readonly RnrSource[] = [],
): Promise<PropertyTemplate[]> {
  const have = board.board?.cardProperties ?? [];
  const next = withRnrProperties(have, sources);
  if (!addsToProperties(have, next) || !board.canManageProperties) return have;
  await board.changeBoard((container) => ({ ...container, cardProperties: next }), 'rnrProperties');
  return board.board?.cardProperties ?? have;
}

/**
 * Deletes the cards (undo), a batch at a time; a batch refused for a card
 * deleted or moved meanwhile goes a card at a time (card-batches.ts), and
 * that card is gone from this board all the same.
 */
async function deleteMade(board: BoardStore, ids: readonly string[]): Promise<void> {
  for (const id of ids) board.deleting(id);
  await sendInBatches(ids, (batch) =>
    board.workspace.backend.batchDeleteCards(board.boardId, batch),
  );
  const gone = new Set(ids);
  board.cards = board.cards.filter((card) => !gone.has(card.id));
  if (board.openCard && gone.has(board.openCard.cardId)) board.closeCard();
}

/**
 * Adds the cards to the board, in order, as one step of the history (the
 * first write joins an open board first). A card refused halfway stops the
 * rest; those made stay, and undoing the step deletes them. Redoing it
 * brings them back. Resolves to how many were made.
 */
export async function materializeRnrCards(
  board: BoardStore,
  drafts: readonly CardDraft[],
): Promise<number> {
  if (drafts.length === 0 || drafts.length > RNR_BATCH_LIMIT) return 0;
  const backend = board.workspace.backend;
  const made: string[] = [];
  let problem: unknown;
  let first = true;
  const performing = board.workspace.undo.perform(
    () =>
      board.writeJoined(async () => {
        if (!first) {
          const passedOver = await sendInBatches(made, async (batch) => {
            board.receiveCards(await backend.batchRestoreCards(board.boardId, batch));
          });
          // A card passed over is back already (brought by another) or gone for good: the board, read again, says which.
          if (passedOver) await board.refresh();
          return made;
        }
        first = false;
        for (const draft of drafts) {
          try {
            const card = await backend.createCard(board.boardId, draft);
            made.push(card.id);
            board.receiveCard(card);
          } catch (error) {
            if (made.length === 0) throw error;
            problem = error;
            break;
          }
        }
        return made;
      }),
    (ids) => deleteMade(board, ids),
    'rnrMaterialize',
  );
  try {
    await performing;
  } catch (error) {
    problem = error;
  }
  if (problem !== undefined) board.workspace.report('save', problem);
  return made.length;
}

/** How many bodies are read at once. */
const READING_AT_ONCE = 4;
/** The most cards whose bodies one page of a reading reads; a reading reads page after page. */
export const RNR_READ_LIMIT = 400;

/**
 * The order in which `cardIds`' bodies are read: those `read` lacks first,
 * then the others, so that a reading cut short has read what was never read.
 */
export function readingOrder(
  cardIds: readonly string[],
  read: ReadonlyMap<string, unknown>,
): string[] {
  return [...cardIds.filter((id) => !read.has(id)), ...cardIds.filter((id) => read.has(id))];
}

/**
 * The bodies of `cardIds` as last read: those of `page`, read now, over
 * those of `earlier`. A card no longer asked for (deleted, or no item now)
 * is let go.
 */
export function withPage(
  earlier: ReadonlyMap<string, DocNode | null>,
  page: ReadonlyMap<string, DocNode | null>,
  cardIds: readonly string[],
): Map<string, DocNode | null> {
  const bodies = new Map<string, DocNode | null>();
  for (const id of cardIds) {
    const body = page.has(id) ? page.get(id) : earlier.get(id);
    if (body !== undefined) bodies.set(id, body);
  }
  return bodies;
}

/**
 * The bodies of the cards, read a few at a time. A card that cannot be read
 * (deleted meanwhile, refused, or the network down) is left out, so that it
 * reads as unread and not as a card with no response written. Stops, and
 * resolves to what it has, once `stopped` says so: the studio closed or
 * read again.
 */
export async function readRnrBodies(
  board: BoardStore,
  cardIds: readonly string[],
  stopped: () => boolean,
): Promise<Map<string, DocNode | null>> {
  const bodies = new Map<string, DocNode | null>();
  const queue = cardIds.slice(0, RNR_READ_LIMIT);
  const worker = async (): Promise<void> => {
    for (let id = queue.shift(); id !== undefined && !stopped(); id = queue.shift()) {
      try {
        const detail = await board.workspace.backend.card(board.boardId, id);
        bodies.set(id, detail.body);
      } catch (error) {
        // Left out: unread, and the letter says so. A session or workspace that ended stops the reading.
        if (board.workspace.ends(error, true)) queue.length = 0;
      }
    }
  };
  await Promise.all(Array.from({ length: READING_AT_ONCE }, worker));
  return bodies;
}
