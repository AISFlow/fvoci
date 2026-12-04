/**
 * What the filing comparison studio holds while it is open: its tab, each
 * year's filing (a file read, text pasted, or a sample) and what the reader
 * calls the year, the comparison made from them when the reader asked, and
 * how its results are shown (which pairs, which one is open, the redline's
 * look). One for the body the studio was last opened from
 * (`filingStudioFor`), known by its card's or page's id: opened again on the
 * same body, even after its editor was made anew, it has what was compared;
 * opened on another, it starts empty and what the first held is let go.
 * Nothing here is stored or sent anywhere.
 */
import { m } from '$lib/i18n/paraglide/messages.js';

import { compareFilings, shows, type Comparison, type PairFilter } from './compare/compare.ts';
import type { RedlineLevel } from './compare/redline.ts';
import { readFiling, textResult, type ChosenFile, type ReadProblem } from './parse/read.ts';
import { SAMPLES, type Sample, type SampleKind } from './samples/index.ts';

export type StudioTab = 'sources' | 'compare';
export type RedlineView = 'split' | 'unified';

/** What a year is called when the reader names it not, nor its file. */
const UNNAMED = { prior: 'FY t-1', current: 'FY t' } as const;

/** What a file's name says of its year: `제55기`, `FY2025`, `2025`. */
export function periodFromName(name: string): string | undefined {
  const found = /제\s*\d{1,3}\s*기|FY\s*-?\d{2,4}|(?:19|20)\d{2}/i.exec(name);
  return found?.[0].replace(/\s+/g, ' ');
}

/** One year's filing: its text from a file, a sample or the reader's typing, and its name. */
export class PeriodSource {
  period = $state('');
  /** What the reader pasted or typed. */
  pasted = $state('');
  /** A file read or a sample taken, kept until the reader types. */
  file = $state.raw<{ name: string; text: string } | undefined>();
  problem = $state<ReadProblem | undefined>();
  reading = $state(false);
  /** Counts the changes of the text: a comparison knows which it was made from. */
  version = $state(0);
  /** The last file asked to be read: one read after another was asked for is let go. */
  #ticket = 0;

  /** The text this year has now, and where it came from; undefined when it has none. */
  get source(): { name: string; text: string } | undefined {
    if (this.file) return this.file;
    return this.pasted.trim() === '' ? undefined : { name: '', text: this.pasted };
  }

  /** Reads a file the reader chose: it takes the place of what was pasted. */
  async readFile(file: ChosenFile): Promise<void> {
    this.#ticket += 1;
    const ticket = this.#ticket;
    this.reading = true;
    this.problem = undefined;
    const read = await readFiling(file);
    if (ticket !== this.#ticket) return;
    this.reading = false;
    if (!read.ok) {
      this.problem = read.problem;
      return;
    }
    this.file = { name: file.name, text: read.text };
    this.pasted = '';
    this.period ||= periodFromName(file.name) ?? '';
    this.version += 1;
  }

  /** The reader typed or pasted: a file read before gives way, one being read is let go. */
  typed(): void {
    this.#ticket += 1;
    this.reading = false;
    this.file = undefined;
    this.problem = undefined;
    this.version += 1;
  }

  /** Takes a sample's year. */
  use(sample: Sample['prior']): void {
    this.#ticket += 1;
    this.reading = false;
    this.problem = undefined;
    this.file = { name: sample.source, text: sample.text };
    this.pasted = '';
    this.period = sample.period;
    this.version += 1;
  }
}

export class FilingStudio {
  tab = $state<StudioTab>('sources');
  readonly prior = new PeriodSource();
  readonly current = new PeriodSource();
  comparison = $state.raw<Comparison | undefined>();
  /** The versions of the two texts the comparison was made from. */
  #compared = $state<[number, number] | undefined>();
  /** The reader asked to compare without both years. */
  missing = $state(false);

  filter = $state<PairFilter>('changes');
  query = $state('');
  /** The pair whose redline is open. */
  opened = $state<string | undefined>();
  view = $state<RedlineView>('split');
  level = $state<RedlineLevel>('word');

  /** The pairs the list shows. */
  readonly shown = $derived(
    this.comparison?.pairs.filter((pair) => shows(pair, this.filter, this.query)) ?? [],
  );
  /** A year's text changed after the comparison was made. */
  readonly stale = $derived(
    this.#compared !== undefined &&
      (this.#compared[0] !== this.prior.version || this.#compared[1] !== this.current.version),
  );

  /**
   * Compares the two years; false, with the reason shown, when it cannot. A year whose text
   * is compared lets go of a problem it had (a file chosen after it that could not be read):
   * the text compared is the one it kept.
   */
  compare(): boolean {
    const before = this.prior.source;
    const after = this.current.source;
    this.missing = !before || !after;
    if (!before || !after) return false;
    const a = textResult(before.text);
    const b = textResult(after.text);
    this.prior.problem = a.ok ? undefined : a.problem;
    this.current.problem = b.ok ? undefined : b.problem;
    if (!a.ok || !b.ok) return false;
    this.comparison = compareFilings(
      {
        period: this.prior.period.trim() || UNNAMED.prior,
        source: before.name || m.filing_source_pasted(),
        text: a.text,
      },
      {
        period: this.current.period.trim() || UNNAMED.current,
        source: after.name || m.filing_source_pasted(),
        text: b.text,
      },
    );
    this.#compared = [this.prior.version, this.current.version];
    this.opened = undefined;
    this.tab = 'compare';
    return true;
  }

  /** Takes a sample pair and compares it at once. */
  useSample(kind: SampleKind): void {
    this.prior.use(SAMPLES[kind].prior);
    this.current.use(SAMPLES[kind].current);
    this.filter = 'changes';
    this.query = '';
    this.compare();
  }
}

/** What keeps the studio's state between openings: the opener of the page that draws the bodies. */
export interface FilingStudioHolder {
  readonly body: string | undefined;
  kept: { body: string; studio: FilingStudio } | undefined;
}

/**
 * The studio's state for the body `holder` is open for: the one kept for it,
 * or a new one that takes the place of another body's. One of its own when
 * there is no body.
 */
export function filingStudioFor(holder: FilingStudioHolder): FilingStudio {
  const { body } = holder;
  if (body === undefined) return new FilingStudio();
  if (holder.kept?.body === body) return holder.kept.studio;
  const studio = new FilingStudio();
  holder.kept = { body, studio };
  return studio;
}
