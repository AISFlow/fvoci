/** The words of the knowledge graph's screen. */
import { m } from '$lib/i18n/paraglide/messages.js';
import type { GraphNodeKind } from '$lib/state/graph-types.ts';

import type { GraphFilter } from './graph.ts';

export const KIND_NAMES: Record<GraphNodeKind, () => string> = {
  board: m.graph_kind_board,
  card: m.graph_kind_card,
  wiki: m.graph_kind_wiki,
  page: m.graph_kind_page,
  course: m.graph_kind_course,
  unit: m.graph_kind_unit,
};

export const FILTER_NAMES: Record<GraphFilter, () => string> = {
  all: m.graph_filter_all,
  boards: m.graph_filter_boards,
  wikis: m.graph_filter_wikis,
  learning: m.graph_filter_learning,
};
