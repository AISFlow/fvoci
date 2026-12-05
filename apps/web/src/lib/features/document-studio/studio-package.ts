/**
 * A Word (`.docx`) or Hangul (`.hwpx`) document as the studio edits it: its
 * paragraphs (studio-blocks.ts), read from its parts, and the document again
 * with some of them changed.
 *
 * An edit is spliced into the part as it was: the runs of text it touches are
 * written anew, escaped, and nothing else of the part changes (a Hangul
 * paragraph's cached line layout, `hp:linesegarray`, is dropped where its text
 * changed, for Hangul to lay its lines out again). The document written is
 * checked to be of the format it was (`examine`) before it is handed on.
 */
import { examine } from '$lib/file-viewer/formats.ts';
import { escapeXml } from '$lib/logic/xml.ts';

import {
  hangulBlocks,
  levelOfStyleName,
  outlineLevel,
  wordBlocks,
  type Block,
  type PackageFormat,
} from './studio-blocks.ts';
import { attributeOf, elementsOf, elementsUnder, readXml, type XmlElement } from './studio-xml.ts';
import { openArchive, readPart, rewriteArchive, type Archive } from './studio-zip.ts';

export type { Block, PackageFormat };

export interface StudioPackage {
  readonly format: PackageFormat;
  readonly archive: Archive;
  /** The text of each part that has paragraphs, as it was read. */
  readonly parts: ReadonlyMap<string, { readonly xml: string; readonly bom: boolean }>;
  readonly blocks: readonly Block[];
}

const WORD_MAIN = 'word/document.xml';
const WORD_STYLES = 'word/styles.xml';
const HANGUL_HEADER = 'Contents/header.xml';
const HANGUL_SECTION = /^Contents\/section(\d+)\.xml$/;
const BOM = [0xef, 0xbb, 0xbf];

const decoder = new TextDecoder('utf-8', { fatal: true });
const encoder = new TextEncoder();

async function readText(
  archive: Archive,
  name: string,
): Promise<{ xml: string; bom: boolean } | undefined> {
  const bytes = await readPart(archive, name);
  if (!bytes) return undefined;
  try {
    return { xml: decoder.decode(bytes), bom: BOM.every((byte, index) => bytes[index] === byte) };
  } catch {
    return undefined;
  }
}

const childNamed = (element: XmlElement | undefined, local: string): XmlElement | undefined =>
  element && elementsOf(element).find((each) => each.local === local);

/** The heading levels of Word paragraphs: their own outline level, else their style's. */
function wordLevels(styles: XmlElement | undefined): (paragraph: XmlElement) => number {
  const byStyle = new Map<string, number>();
  for (const style of styles ? elementsOf(styles).filter((each) => each.local === 'style') : []) {
    const id = attributeOf(style, 'styleId');
    const outline = childNamed(childNamed(style, 'pPr'), 'outlineLvl');
    const name = childNamed(style, 'name');
    const level =
      (outline ? outlineLevel(attributeOf(outline, 'val')) : 0) ||
      levelOfStyleName(name && attributeOf(name, 'val'));
    if (id && level) byStyle.set(id, level);
  }
  return (paragraph) => {
    const properties = childNamed(paragraph, 'pPr');
    const outline = childNamed(properties, 'outlineLvl');
    if (outline) return outlineLevel(attributeOf(outline, 'val'));
    const style = childNamed(properties, 'pStyle');
    const id = style && attributeOf(style, 'val');
    if (!id) return 0;
    return byStyle.get(id) ?? levelOfStyleName(id.replace(/^heading(\d)$/i, 'heading $1'));
  };
}

/** The heading levels of Hangul paragraphs: their style's ("개요 1"), else their shape's outline. */
function hangulLevels(header: XmlElement | undefined): (paragraph: XmlElement) => number {
  const byStyle = new Map<string, number>();
  const byShape = new Map<string, number>();
  for (const element of header ? elementsUnder(header) : []) {
    const id = attributeOf(element, 'id');
    if (id === undefined) continue;
    if (element.local === 'style') {
      const level =
        levelOfStyleName(attributeOf(element, 'engName')) ||
        levelOfStyleName(attributeOf(element, 'name'));
      if (level) byStyle.set(id, level);
    } else if (element.local === 'paraPr') {
      const heading = childNamed(element, 'heading');
      if (heading && attributeOf(heading, 'type') === 'OUTLINE') {
        const level = outlineLevel(attributeOf(heading, 'level'));
        if (level) byShape.set(id, level);
      }
    }
  }
  return (paragraph) =>
    byStyle.get(attributeOf(paragraph, 'styleIDRef') ?? '') ??
    byShape.get(attributeOf(paragraph, 'paraPrIDRef') ?? '') ??
    0;
}

async function wordPackage(archive: Archive): Promise<StudioPackage | undefined> {
  const main = await readText(archive, WORD_MAIN);
  const root = main && readXml(main.xml);
  if (!main || !root) return undefined;
  const styles = await readText(archive, WORD_STYLES);
  const levels = wordLevels(styles ? readXml(styles.xml) : undefined);
  const blocks = wordBlocks(WORD_MAIN, main.xml, root, levels);
  return { format: 'docx', archive, parts: new Map([[WORD_MAIN, main]]), blocks };
}

async function hangulPackage(archive: Archive): Promise<StudioPackage | undefined> {
  const sections = archive.entries
    .map((entry) => ({ name: entry.name, order: Number(HANGUL_SECTION.exec(entry.name)?.[1]) }))
    .filter((section) => Number.isInteger(section.order))
    .sort((a, b) => a.order - b.order);
  if (sections.length === 0) return undefined;
  const header = await readText(archive, HANGUL_HEADER);
  const levels = hangulLevels(header ? readXml(header.xml) : undefined);
  const parts = new Map<string, { xml: string; bom: boolean }>();
  const blocks: Block[] = [];
  for (const { name } of sections) {
    const section = await readText(archive, name);
    const root = section && readXml(section.xml);
    if (!section || !root) return undefined;
    parts.set(name, section);
    blocks.push(...hangulBlocks(name, section.xml, root, levels));
  }
  return { format: 'hwpx', archive, parts, blocks };
}

/** The document the bytes are, for the studio; undefined for one it does not edit. */
export async function openPackage(bytes: Uint8Array): Promise<StudioPackage | undefined> {
  const examined = examine(bytes);
  if (examined.kind !== 'format') return undefined;
  const archive = openArchive(bytes);
  if (!archive) return undefined;
  if (examined.format === 'docx') return wordPackage(archive);
  if (examined.format === 'hwpx') return hangulPackage(archive);
  return undefined;
}

interface Splice {
  readonly start: number;
  readonly end: number;
  readonly insert: string;
}

const isHighSurrogate = (code: number): boolean => code >= 0xd800 && code <= 0xdbff;
const isLowSurrogate = (code: number): boolean => code >= 0xdc00 && code <= 0xdfff;

/**
 * Where the changed text starts and ends in the old: the parts both share at
 * their ends stay. Neither end falls inside a character written as two code
 * units (an emoji): half of one would be left in one run and half put in another.
 */
function changedRange(old: string, next: string): { from: number; to: number; inserted: string } {
  let from = 0;
  while (from < old.length && from < next.length && old[from] === next[from]) from += 1;
  if (from > 0 && isHighSurrogate(old.charCodeAt(from - 1))) from -= 1;
  let tail = 0;
  while (
    tail < old.length - from &&
    tail < next.length - from &&
    old[old.length - 1 - tail] === next[next.length - 1 - tail]
  ) {
    tail += 1;
  }
  if (tail > 0 && isLowSurrogate(old.charCodeAt(old.length - tail))) tail -= 1;
  return { from, to: old.length - tail, inserted: next.slice(from, next.length - tail) };
}

/**
 * The splices that give `block` the text `wanted`, its runs keeping their
 * formatting. A paragraph is one line: a tab or a line break pasted in is a
 * space (the document's own are markup, which a locked paragraph keeps).
 */
export function blockSplices(block: Block, wanted: string, format: PackageFormat): Splice[] {
  const next = wanted.replace(/[\t\r\n]/g, ' ');
  if (block.locked || next === block.text) return [];
  const splices: Splice[] = [];
  if (block.layout) splices.push({ start: block.layout.start, end: block.layout.end, insert: '' });
  const insertion = block.insertion;
  if (block.segments.length === 0) {
    if (!insertion || next === '') return [];
    const { at, replaces, before, after } = insertion;
    splices.push({ start: at, end: at + replaces, insert: before + escapeXml(next) + after });
    return splices;
  }
  const { from, to, inserted } = changedRange(block.text, next);
  let offset = 0;
  let anchored = false;
  for (const segment of block.segments) {
    const a = offset;
    const b = offset + segment.text.length;
    offset = b;
    // The run the change starts in (or at the end of) takes what was typed.
    const anchor = !anchored && from <= b;
    const touched = anchor || (from < b && to > a);
    if (!touched) continue;
    if (anchor) anchored = true;
    const keepHead = segment.text.slice(0, Math.max(0, Math.min(from, b) - a));
    const keepTail = segment.text.slice(Math.max(0, Math.min(Math.max(to, a), b) - a));
    const text = keepHead + (anchor ? inserted : '') + keepTail;
    if (text === segment.text) continue;
    splices.push({ start: segment.start, end: segment.end, insert: escapeXml(text) });
    if (format === 'docx' && !segment.preserved && /^\s|\s$|\s\s/.test(text)) {
      // One that says otherwise ("default") is written over: an element has an attribute once.
      const { start, end } = segment.space ?? { start: segment.tagEnd, end: segment.tagEnd };
      splices.push({ start, end, insert: ' xml:space="preserve"' });
    }
  }
  return splices;
}

/** The parts the edits change, their new text; `edits` by the index of the block in `blocks`. */
export function editedParts(
  document: StudioPackage,
  edits: ReadonlyMap<number, string>,
): Map<string, string> {
  const byPart = new Map<string, Splice[]>();
  for (const [index, text] of edits) {
    const block = document.blocks[index];
    if (!block) continue;
    const splices = blockSplices(block, text, document.format);
    if (splices.length === 0) continue;
    const ofPart = byPart.get(block.part);
    if (ofPart) ofPart.push(...splices);
    else byPart.set(block.part, splices);
  }
  const changed = new Map<string, string>();
  for (const [name, splices] of byPart) {
    let xml = document.parts.get(name)?.xml;
    if (xml === undefined) continue;
    // From the end, so that what is spliced in moves nothing still to be spliced.
    splices.sort((x, y) => y.start - x.start || y.end - x.end);
    for (const { start, end, insert } of splices)
      xml = xml.slice(0, start) + insert + xml.slice(end);
    changed.set(name, xml);
  }
  return changed;
}

/** The document with the edits made, as bytes of its format; undefined when it cannot be written. */
export async function savePackage(
  document: StudioPackage,
  edits: ReadonlyMap<number, string>,
): Promise<Uint8Array<ArrayBuffer> | undefined> {
  const changed = new Map<string, Uint8Array>();
  for (const [name, xml] of editedParts(document, edits)) {
    const bom = document.parts.get(name)?.bom === true;
    const body = encoder.encode(xml);
    changed.set(name, bom ? new Uint8Array([...BOM, ...body]) : body);
  }
  const bytes = await rewriteArchive(document.archive, changed);
  if (!bytes) return undefined;
  const examined = examine(bytes);
  return examined.kind === 'format' && examined.format === document.format ? bytes : undefined;
}
