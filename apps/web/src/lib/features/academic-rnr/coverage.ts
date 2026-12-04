/**
 * The R&R cards of a board as the response letter reads them: each with
 * its code, who asked, its severity and stage (by the labels of the
 * options it has), where the manuscript changed, and the three sections of
 * its body. In the letter's order: the editor first, then the associate
 * editor, the three reviewers and the rest, each source's items by their
 * codes' natural order (`R1.2` before `R1.10`). And how far each source's
 * items are answered: an item is answered when its stage is, whatever its
 * body says; one with nothing under its response heading is told apart.
 */
import type { DocNode } from '$lib/editor/schema.ts';
import {
  compareCodes,
  RNR_SOURCES,
  rnrProperties,
  severityOfLabel,
  sourceOfLabel,
  sourceRank,
  stageOfLabel,
  type RnrRole,
  type RnrSeverity,
  type RnrSource,
  type RnrStage,
} from '$lib/logic/rnr-schema.ts';
import type { Card, PropertyTemplate } from '$lib/logic/wire.ts';

import { NO_NAMES, sectionsOf, type InlineNames, type ItemSections } from './body.ts';

export interface RnrEntry {
  cardId: string;
  code: string;
  title: string;
  source: RnrSource | undefined;
  severity: RnrSeverity | undefined;
  stage: RnrStage | undefined;
  location: string;
  /** The user the item is given to, if any. */
  owner: string | undefined;
  sections: ItemSections;
  /** Whether its body was read: one not read yet has empty sections. */
  read: boolean;
}

const stringOf = (value: unknown): string => (typeof value === 'string' ? value : '');

/** The label of the option a select of `card` has, if any. */
function labelOf(card: Card, property: PropertyTemplate | undefined): string {
  if (!property) return '';
  const id = stringOf(card.fields.properties[property.id]);
  return property.options.find((option) => option.id === id)?.label ?? '';
}

/** Whether a card is one of the board's R&R items: it has a code or a source. */
function isItem(card: Card, found: Partial<Record<RnrRole, PropertyTemplate>>): boolean {
  if (card.fields.isTemplate) return false;
  const code = found.code ? stringOf(card.fields.properties[found.code.id]).trim() : '';
  return code !== '' || labelOf(card, found.source) !== '';
}

/** The letter's order of two entries. */
export function compareEntries(first: RnrEntry, second: RnrEntry): number {
  return (
    sourceRank(first.source) - sourceRank(second.source) ||
    compareCodes(first.code, second.code) ||
    first.title.localeCompare(second.title)
  );
}

/** The bodies before any were read. */
export const NO_BODIES: ReadonlyMap<string, DocNode | null> = new Map();

/**
 * The R&R items among `cards`, in the letter's order, their bodies as read
 * (`bodies`), a mention or a reference in them read by `names`.
 */
export function entriesOf(
  cards: readonly Card[],
  properties: readonly PropertyTemplate[],
  bodies: ReadonlyMap<string, DocNode | null>,
  names: InlineNames = NO_NAMES,
): RnrEntry[] {
  const found = rnrProperties(properties);
  const entries = cards
    .filter((card) => isItem(card, found))
    .map((card): RnrEntry => {
      const values = card.fields.properties;
      const owner = found.owner ? stringOf(values[found.owner.id]) : '';
      return {
        cardId: card.id,
        code: found.code ? stringOf(values[found.code.id]).trim() : '',
        title: card.title,
        source: sourceOfLabel(labelOf(card, found.source)),
        severity: severityOfLabel(labelOf(card, found.severity)),
        stage: stageOfLabel(labelOf(card, found.status)),
        location: found.location ? stringOf(values[found.location.id]).trim() : '',
        owner: owner || undefined,
        sections: sectionsOf(bodies.get(card.id), names),
        read: bodies.has(card.id),
      };
    });
  return entries.sort(compareEntries);
}

/** Whether an entry is answered: its stage says so. */
export const isAnswered = (entry: RnrEntry): boolean => entry.stage === 'answered';
/** Whether an entry has nothing under its response heading (once its body was read). */
export const lacksResponse = (entry: RnrEntry): boolean =>
  entry.read && entry.sections.response.trim() === '';

export interface SourceProgress {
  source: RnrSource | undefined;
  answered: number;
  total: number;
  /** Of them, how many have no response written. */
  empty: number;
}

/** How far each source's items are answered, sources in the letter's order, those with none left out. */
export function progressOf(entries: readonly RnrEntry[]): SourceProgress[] {
  const sources: (RnrSource | undefined)[] = [...RNR_SOURCES, undefined];
  return sources
    .map((source) => {
      const mine = entries.filter((entry) => entry.source === source);
      return {
        source,
        answered: mine.filter(isAnswered).length,
        total: mine.length,
        empty: mine.filter(lacksResponse).length,
      };
    })
    .filter((one) => one.total > 0);
}

export type EntryFilter = 'all' | 'open' | 'empty';

/** The entries a filter shows: all, those not answered, those without a response. */
export function filtered(entries: readonly RnrEntry[], filter: EntryFilter): RnrEntry[] {
  if (filter === 'open') return entries.filter((entry) => !isAnswered(entry));
  if (filter === 'empty') return entries.filter(lacksResponse);
  return [...entries];
}
