/**
 * The text of a Word (`.docx`) or Hangul (`.hwpx`) document, a paragraph a
 * line and a blank line between paragraphs, as the letter's parser reads
 * text. A paragraph of an automatic list starts with what the list shows
 * before it as the parser knows it ("1. " for a numbered one, "- " for a
 * bulleted one): neither format writes the number into the text. Only the
 * text is read, by one pass over the tags that only goes forward (no
 * pattern looks for the end of a tag left open again and again, so a part
 * of any shape is read in time proportional to its length): no part is
 * built as a tree, a document type (`<!DOCTYPE`) is refused, and only XML's
 * own entities and character references are read. A Hangul document is
 * read to the letter's length (`MAX_LETTER_CHARS`), no further.
 */
import { MAX_LETTER_CHARS } from './decision-letter.ts';
import { openPackage, partNames, partText, type Package } from './zip-read.ts';

const ENTITY = /&(?:#(\d{1,7})|#x([0-9a-fA-F]{1,6})|(lt|gt|amp|quot|apos));/g;
const NAMED: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', apos: "'" };

function decoded(raw: string): string {
  return raw.replace(ENTITY, (_, decimal: string, hex: string, name: string) => {
    if (name) return NAMED[name] ?? '';
    const code = decimal ? Number(decimal) : parseInt(hex, 16);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : '';
  });
}

interface Tag {
  closing: boolean;
  /** Its name without its prefix: `p` of `w:p`. */
  local: string;
  attributes: string;
  selfClosing: boolean;
}

type Token = { tag: Tag } | { text: string };

/** Where the tag whose name starts at `from` ends: its `>` outside quotes, a `<` that breaks it, or -1. */
function tagEnd(xml: string, from: number): number {
  for (let at = from; at < xml.length; at += 1) {
    const char = xml[at];
    if (char === '>' || char === '<') return at;
    if (char === '"' || char === "'") {
      const close = xml.indexOf(char, at + 1);
      if (close < 0) return -1;
      at = close;
    }
  }
  return -1;
}

const NAME = /^(?:[A-Za-z_][\w.-]*:)?[A-Za-z_][\w.-]*$/;

/** A tag from what is between its `<` and `>`; undefined for one that is no element's. */
function tagOf(inner: string): Tag | undefined {
  const closing = inner.startsWith('/');
  const selfClosing = !closing && inner.endsWith('/');
  const body = inner.slice(closing ? 1 : 0, selfClosing ? -1 : undefined);
  const nameEnd = body.search(/[\s/]|$/);
  const name = body.slice(0, nameEnd);
  if (!NAME.test(name)) return undefined;
  return {
    closing,
    local: name.slice(name.indexOf(':') + 1),
    attributes: body.slice(nameEnd),
    selfClosing,
  };
}

/** Skips what starts at `at` with `opener` to its `closer`: where reading goes on, or -1 at the end. */
function past(xml: string, at: number, opener: string, closer: string): number {
  const end = xml.indexOf(closer, at + opener.length);
  return end < 0 ? -1 : end + closer.length;
}

/** The tags and the runs of text of a part, in order; reading stops at a comment or a tag left open. */
function* tokensOf(xml: string): Generator<Token> {
  let at = 0;
  while (at < xml.length) {
    const open = xml.indexOf('<', at);
    if (open < 0) {
      yield { text: decoded(xml.slice(at)) };
      return;
    }
    if (open > at) yield { text: decoded(xml.slice(at, open)) };
    if (xml.startsWith('<![CDATA[', open)) {
      at = past(xml, open, '<![CDATA[', ']]>');
      if (at < 0) return;
      yield { text: xml.slice(open + 9, at - 3) };
    } else if (xml.startsWith('<!--', open)) at = past(xml, open, '<!--', '-->');
    else if (xml.startsWith('<?', open)) at = past(xml, open, '<?', '?>');
    else {
      const end = tagEnd(xml, open + 1);
      if (end >= 0 && xml[end] === '>') {
        const tag = tagOf(xml.slice(open + 1, end));
        if (tag) yield { tag };
      }
      // A tag broken by a `<` is passed over, and reading goes on from that `<`.
      at = end < 0 ? -1 : xml[end] === '<' ? end : end + 1;
    }
    if (at < 0) return;
  }
}

function attribute(attributes: string, local: string): string | undefined {
  const match = new RegExp(`(?:^|\\s)(?:[\\w.-]+:)?${local}\\s*=\\s*("([^"]*)"|'([^']*)')`).exec(
    attributes,
  );
  return match ? decoded(match[2] ?? match[3] ?? '') : undefined;
}

/** How a format names its paragraphs, its text, and what marks a list. */
interface Reading {
  paragraph: string;
  text: string;
  tab: readonly string[];
  lineBreak: readonly string[];
  /** What a paragraph starts with, from its own start tag's attributes; undefined: nothing. */
  start?: (attributes: string) => string | undefined;
  /** What a paragraph starts with, from a tag inside it (and its attributes); undefined: nothing. */
  mark?: (local: string, attributes: string) => string | undefined;
  /** Elements whose insides are asked nothing of (`mark`): a tracked change's old properties. */
  skip?: readonly string[];
  /** What a paragraph starts with, known only at its end (asked of each that `start` began); undefined: nothing. */
  end?: () => string | undefined;
}

/** The paragraphs of `xml`, a line each. */
export function paragraphsOf(xml: string, reading: Reading): string[] {
  if (xml.toUpperCase().includes('<!DOCTYPE')) return [];
  const out: string[] = [];
  const open: { text: string; mark: string }[] = [];
  let inText = 0;
  /** How deep in elements to `skip` the reading is; a paragraph's ending ends them. */
  let skipped = 0;
  for (const token of tokensOf(xml)) {
    const current = open.at(-1);
    if ('text' in token) {
      if (current && inText > 0) current.text += token.text;
      continue;
    }
    const { closing, local, attributes, selfClosing } = token.tag;
    if (local === reading.paragraph) {
      skipped = 0;
      if (closing) {
        const done = open.pop();
        if (!done) continue;
        // Asked of every paragraph that ends, as `start` of every one that begins.
        const late = reading.end?.() ?? '';
        out.push(`${done.mark || late}${done.text}`.replace(/[ \t]+/g, ' ').trim());
      } else if (!selfClosing) open.push({ text: '', mark: reading.start?.(attributes) ?? '' });
      continue;
    }
    // A stray end of text is passed over: it does not hide the text after it.
    if (local === reading.text && !selfClosing)
      inText = closing ? Math.max(0, inText - 1) : inText + 1;
    if (reading.skip?.includes(local) && !selfClosing) {
      skipped = closing ? Math.max(0, skipped - 1) : skipped + 1;
      continue;
    }
    if (!current || closing || skipped > 0) continue;
    if (reading.tab.includes(local)) current.text += ' ';
    else if (reading.lineBreak.includes(local)) current.text += '\n';
    const mark = reading.mark?.(local, attributes);
    if (mark !== undefined && current.mark === '') current.mark = mark;
  }
  return out;
}

/** The start tags of a part, with the end tags that close them as `closing`. */
function* tagsOf(xml: string): Generator<Tag> {
  for (const token of tokensOf(xml)) if ('tag' in token) yield token.tag;
}

/** Word's list formats, by `numId`: whether its first level is bulleted. */
function wordBullets(numbering: string | undefined): (numId: string) => boolean {
  if (!numbering) return () => false;
  const bulletAbstract = new Set<string>();
  const abstractOf = new Map<string, string>();
  let [abstractId, level, numId] = [undefined, undefined, undefined] as (string | undefined)[];
  const inside = (tag: Tag, name: string): string | undefined =>
    tag.closing || tag.selfClosing ? undefined : attribute(tag.attributes, name);
  for (const tag of tagsOf(numbering)) {
    if (tag.local === 'abstractNum') abstractId = inside(tag, 'abstractNumId');
    else if (tag.local === 'lvl') level = inside(tag, 'ilvl');
    else if (tag.local === 'num') numId = inside(tag, 'numId');
    else if (tag.closing) continue;
    else if (tag.local === 'numFmt' && abstractId !== undefined && level === '0') {
      if (attribute(tag.attributes, 'val') === 'bullet') bulletAbstract.add(abstractId);
    } else if (tag.local === 'abstractNumId' && numId !== undefined) {
      abstractOf.set(numId, attribute(tag.attributes, 'val') ?? '');
    }
  }
  return (id) => bulletAbstract.has(abstractOf.get(id) ?? '');
}

/** A list a paragraph has, or its style gives: its `numId`, and the level in it. */
interface WordList {
  numId?: string;
  level?: string;
}

/** The most styles followed along `basedOn` for a style's list. */
const STYLE_DEPTH = 10;

/**
 * Word's paragraph styles that number their paragraphs, by style id: the
 * list of the style or of the nearest style it is based on (`w:basedOn`,
 * followed to `STYLE_DEPTH`, a loop stopped).
 */
function wordStyleLists(styles: string | undefined): Map<string, WordList> {
  const own = new Map<string, WordList & { basedOn?: string }>();
  let style: (WordList & { basedOn?: string }) | undefined;
  /** How deep in a tracked change's old properties the reading is: what it had is not read. */
  let changed = 0;
  for (const tag of tagsOf(styles ?? '')) {
    if (tag.local === 'style') {
      const id = tag.closing || tag.selfClosing ? undefined : attribute(tag.attributes, 'styleId');
      style = id === undefined ? undefined : {};
      changed = 0;
      if (id !== undefined && style) own.set(id, style);
    } else if (tag.local === 'pPrChange' && !tag.selfClosing) {
      changed = tag.closing ? Math.max(0, changed - 1) : changed + 1;
    } else if (style && !tag.closing && changed === 0) {
      const value = attribute(tag.attributes, 'val');
      if (tag.local === 'basedOn') style.basedOn ??= value;
      else if (tag.local === 'numId') style.numId ??= value;
      else if (tag.local === 'ilvl') style.level ??= value;
    }
  }
  const lists = new Map<string, WordList>();
  for (const id of own.keys()) {
    const list: WordList = {};
    const seen = new Set<string>();
    for (let at: string | undefined = id; at !== undefined && !seen.has(at);) {
      seen.add(at);
      const step = own.get(at);
      list.numId ??= step?.numId;
      list.level ??= step?.level;
      at = seen.size < STYLE_DEPTH ? step?.basedOn : undefined;
    }
    if (list.numId !== undefined) lists.set(id, list);
  }
  return lists;
}

async function docxText(pkg: Package): Promise<string | undefined> {
  const document = await partText(pkg, 'word/document.xml');
  if (document === undefined) return undefined;
  const bullet = wordBullets(await partText(pkg, 'word/numbering.xml'));
  const styleLists = wordStyleLists(await partText(pkg, 'word/styles.xml'));
  /** The paragraphs open now (one in a text box is in another): each one's style and own list. */
  const open: (WordList & { style?: string })[] = [];
  const paragraphs = paragraphsOf(document, {
    paragraph: 'p',
    text: 't',
    tab: ['tab'],
    lineBreak: ['br', 'cr'],
    skip: ['pPrChange'],
    start: () => {
      open.push({});
      return undefined;
    },
    mark: (local, attributes) => {
      const paragraph = open.at(-1);
      const value = attribute(attributes, 'val');
      if (!paragraph) return undefined;
      // The first wins (a paragraph has one of each; what a tracked change had is skipped).
      if (local === 'pStyle') paragraph.style ??= value;
      else if (local === 'ilvl') paragraph.level ??= value;
      else if (local === 'numId') paragraph.numId ??= value;
      return undefined;
    },
    // The paragraph's own list wins over its style's; numId 0 is no list.
    end: () => {
      const paragraph = open.pop() ?? {};
      const style = paragraph.style === undefined ? undefined : styleLists.get(paragraph.style);
      const numId = paragraph.numId ?? style?.numId;
      if (numId === undefined || numId === '0') return undefined;
      const level = paragraph.level ?? style?.level ?? '0';
      // A level under the first is a point of the item above it.
      return level !== '0' || bullet(numId) ? '- ' : '1. ';
    },
  });
  return paragraphs.join('\n\n');
}

/** Hangul's paragraph shapes that number or bullet a paragraph, by id. */
function hangulLists(header: string | undefined): Map<string, string> {
  const marks = new Map<string, string>();
  let id: string | undefined;
  for (const tag of tagsOf(header ?? '')) {
    if (tag.local === 'paraPr') {
      id = tag.closing || tag.selfClosing ? undefined : attribute(tag.attributes, 'id');
    } else if (tag.local === 'heading' && !tag.closing && id !== undefined) {
      const type = attribute(tag.attributes, 'type');
      if (type === 'NUMBER' || type === 'OUTLINE') marks.set(id, '1. ');
      else if (type === 'BULLET') marks.set(id, '- ');
    }
  }
  return marks;
}

async function hwpxText(pkg: Package): Promise<string | undefined> {
  const sections = [...new Set(partNames(pkg))]
    .filter((name) => /^Contents\/section\d+\.xml$/.test(name))
    .sort((a, b) => Number(/\d+/.exec(a)?.[0]) - Number(/\d+/.exec(b)?.[0]));
  if (sections.length === 0) return undefined;
  const lists = hangulLists(await partText(pkg, 'Contents/header.xml'));
  const texts: string[] = [];
  let length = 0;
  for (const name of sections) {
    const xml = await partText(pkg, name);
    if (xml === undefined) return undefined;
    const paragraphs = paragraphsOf(xml, {
      paragraph: 'p',
      text: 't',
      tab: ['tab'],
      lineBreak: ['lineBreak'],
      // A paragraph's shape is on its own start tag: a list's marks it.
      start: (attributes) => lists.get(attribute(attributes, 'paraPrIDRef') ?? ''),
    });
    const text = paragraphs.join('\n\n');
    texts.push(text);
    length += text.length;
    // The letter is read to its length: the sections after it are not unpacked.
    if (length > MAX_LETTER_CHARS) break;
  }
  return texts.join('\n\n');
}

/** The text of the package `bytes` is, as `kind`; undefined when it cannot be read. */
export async function packageText(
  bytes: Uint8Array,
  kind: 'docx' | 'hwpx',
): Promise<string | undefined> {
  const pkg = openPackage(bytes);
  if (!pkg) return undefined;
  return kind === 'docx' ? docxText(pkg) : hwpxText(pkg);
}
