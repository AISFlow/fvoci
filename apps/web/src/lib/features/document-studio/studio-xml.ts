/**
 * A reader of the XML parts of a Word (`.docx`) or Hangul (`.hwpx`) package
 * that keeps where everything is: each element knows the offsets of its tags
 * and each run of text the offsets of its markup in the part. An edit is then
 * made by splicing escaped text into the part as it was (studio-splice.ts),
 * and everything the studio does not touch stays byte for byte.
 *
 * Only what those packages hold is read: elements, attributes, text,
 * comments, processing instructions and CDATA. A part that declares a
 * document type (`<!DOCTYPE`, where entities could be declared and expanded)
 * is refused, as is one that is not well formed: neither is a part these
 * formats write. Names are resolved against their namespaces, so a part that
 * names Word's namespace by another prefix reads the same.
 */

export interface XmlText {
  readonly type: 'text';
  /** Where its markup starts and ends in the part. */
  readonly start: number;
  readonly end: number;
  /** It is a CDATA section: its markup is no escaped text. */
  readonly cdata: boolean;
}

export interface XmlElement {
  readonly type: 'element';
  /** The prefix as written, and the local name. */
  readonly prefix: string;
  readonly local: string;
  /** The namespace its prefix stands for there; empty for none. */
  readonly ns: string;
  /** Its attributes by the name as written. */
  readonly attributes: ReadonlyMap<string, string>;
  /** Where its start tag starts, and where its start tag ends (after `>`). */
  readonly start: number;
  readonly openEnd: number;
  /** Where its end tag starts (`openEnd` for an empty element written `<a/>`), and ends. */
  closeStart: number;
  end: number;
  readonly selfClosing: boolean;
  readonly children: (XmlElement | XmlText)[];
  readonly parent: XmlElement | undefined;
}

const NAME = /^[A-Za-z_][\w.-]*(?::[A-Za-z_][\w.-]*)?$/;
const ATTRIBUTE = /([A-Za-z_][\w.:-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
const ENTITY = /&(?:#(\d+)|#x([0-9a-fA-F]+)|(lt|gt|amp|quot|apos));/g;
const NAMED: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', apos: "'" };

/** Text as it reads, its entities and character references replaced. */
export function decodeText(raw: string): string {
  return raw.replace(ENTITY, (_, decimal: string, hex: string, name: string) => {
    if (name) return NAMED[name] ?? '';
    const code = decimal ? Number(decimal) : parseInt(hex, 16);
    return Number.isFinite(code) && code <= 0x10ffff ? String.fromCodePoint(code) : '';
  });
}

/**
 * What XML 1.0 has no place for: the control characters but tab, line feed
 * and return, U+FFFE and U+FFFF, and a surrogate without its pair. Pasted in,
 * one would make the document a file Word and Hangul refuse.
 */
const UNWRITABLE =
  // eslint-disable-next-line no-control-regex -- the control characters are what it finds.
  /[\u0000-\u0008\u000B\u000C\u000E-\u001F\uFFFE\uFFFF]|[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/g;

/** Text written so that it reads as itself inside an element; what XML cannot hold is left out. */
export function escapeText(text: string): string {
  return text
    .replace(UNWRITABLE, '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

/** Where the start tag that begins at `at` ends (its `>`), quotes respected; -1 for none. */
function tagEnd(xml: string, at: number): number {
  let quote = '';
  for (let index = at; index < xml.length; index += 1) {
    const char = xml[index];
    if (quote) {
      if (char === quote) quote = '';
    } else if (char === '"' || char === "'") {
      quote = char;
    } else if (char === '>') {
      return index;
    }
  }
  return -1;
}

/**
 * The namespaces in scope, by prefix: what each element open declared, and
 * what that hid, put back as it closes. A prefix is found at once, however
 * deep the element: a part nested deep is read in a time that grows with its
 * length, not with its length times its depth.
 */
class Scope {
  readonly #current = new Map<string, string>([['xml', 'http://www.w3.org/XML/1998/namespace']]);
  /** For each element open, the prefixes it declared and what they were before. */
  readonly #hidden: (readonly [string, string | undefined])[][] = [];

  push(attributes: ReadonlyMap<string, string>): void {
    const hidden: (readonly [string, string | undefined])[] = [];
    for (const [name, value] of attributes) {
      const prefix = name === 'xmlns' ? '' : name.startsWith('xmlns:') ? name.slice(6) : undefined;
      if (prefix === undefined) continue;
      hidden.push([prefix, this.#current.get(prefix)]);
      this.#current.set(prefix, value);
    }
    this.#hidden.push(hidden);
  }

  pop(): void {
    for (const [prefix, before] of (this.#hidden.pop() ?? []).reverse()) {
      if (before === undefined) this.#current.delete(prefix);
      else this.#current.set(prefix, before);
    }
  }

  resolve(prefix: string): string {
    return this.#current.get(prefix) ?? '';
  }
}

/** The attributes of a start tag; undefined where one is written twice, which XML does not allow. */
function attributesOf(source: string): Map<string, string> | undefined {
  const attributes = new Map<string, string>();
  for (const match of source.matchAll(ATTRIBUTE)) {
    const [, name = '', double, single] = match;
    if (attributes.has(name)) return undefined;
    attributes.set(name, decodeText(double ?? single ?? ''));
  }
  return attributes;
}

/** Skips a comment, processing instruction or CDATA at `at`; the offset after it, or -1. */
function skipSpecial(xml: string, at: number, open: string, close: string): number {
  if (!xml.startsWith(open, at)) return -2;
  const found = xml.indexOf(close, at + open.length);
  return found < 0 ? -1 : found + close.length;
}

/**
 * The root element of a part, or undefined when the part is not one this
 * reads: not well formed, or declaring a document type.
 */
export function readXml(xml: string): XmlElement | undefined {
  const scope = new Scope();
  const stack: XmlElement[] = [];
  let root: XmlElement | undefined;
  let at = 0;
  while (at < xml.length) {
    const lt = xml.indexOf('<', at);
    const textEnd = lt < 0 ? xml.length : lt;
    if (textEnd > at) {
      const parent = stack.at(-1);
      if (parent) parent.children.push({ type: 'text', start: at, end: textEnd, cdata: false });
      else if (xml.slice(at, textEnd).trim() !== '') return undefined;
    }
    if (lt < 0) break;
    if (xml.startsWith('<!DOCTYPE', lt) || xml.startsWith('<!doctype', lt)) return undefined;
    const cdata = skipSpecial(xml, lt, '<![CDATA[', ']]>');
    if (cdata !== -2) {
      const parent = stack.at(-1);
      if (cdata < 0 || !parent) return undefined;
      parent.children.push({ type: 'text', start: lt, end: cdata, cdata: true });
      at = cdata;
      continue;
    }
    const special = Math.max(skipSpecial(xml, lt, '<!--', '-->'), skipSpecial(xml, lt, '<?', '?>'));
    if (special !== -2) {
      if (special < 0) return undefined;
      at = special;
      continue;
    }
    const gt = tagEnd(xml, lt + 1);
    if (gt < 0) return undefined;
    if (xml[lt + 1] === '/') {
      const open = stack.pop();
      const name = xml.slice(lt + 2, gt).trim();
      if (!open || name !== (open.prefix ? `${open.prefix}:${open.local}` : open.local)) {
        return undefined;
      }
      open.closeStart = lt;
      open.end = gt + 1;
      scope.pop();
      at = gt + 1;
      continue;
    }
    const selfClosing = xml[gt - 1] === '/';
    const inner = xml.slice(lt + 1, selfClosing ? gt - 1 : gt);
    const qname = /^[^\s/>]+/.exec(inner)?.[0] ?? '';
    if (!NAME.test(qname)) return undefined;
    const attributes = attributesOf(inner.slice(qname.length));
    if (!attributes) return undefined;
    scope.push(attributes);
    const colon = qname.indexOf(':');
    const prefix = colon < 0 ? '' : qname.slice(0, colon);
    const parent = stack.at(-1);
    const element: XmlElement = {
      type: 'element',
      prefix,
      local: colon < 0 ? qname : qname.slice(colon + 1),
      ns: scope.resolve(prefix),
      attributes,
      start: lt,
      openEnd: gt + 1,
      closeStart: gt + 1,
      end: gt + 1,
      selfClosing,
      children: [],
      parent,
    };
    if (parent) parent.children.push(element);
    else if (root) return undefined;
    else root = element;
    if (selfClosing) scope.pop();
    else stack.push(element);
    at = gt + 1;
  }
  return stack.length === 0 ? root : undefined;
}

/** The element's children that are elements. */
export function elementsOf(element: XmlElement): XmlElement[] {
  return element.children.filter((child): child is XmlElement => child.type === 'element');
}

/**
 * The elements under `element`, in the order of the document, walked without
 * recursion: a part may nest as deep as it likes. `into` says whether to go on
 * into an element met, once it was given.
 */
export function* elementsUnder(
  element: XmlElement,
  into: (element: XmlElement) => boolean = () => true,
): Generator<XmlElement> {
  const stack: XmlElement[] = [];
  // One by one, not spread: a part may hold more children than a call takes arguments.
  const add = (parent: XmlElement): void => {
    for (const child of elementsOf(parent).reverse()) stack.push(child);
  };
  add(element);
  for (let next = stack.pop(); next; next = stack.pop()) {
    yield next;
    if (into(next)) add(next);
  }
}

/** An attribute by its local name, whatever its prefix. */
export function attributeOf(element: XmlElement, local: string): string | undefined {
  for (const [name, value] of element.attributes) {
    if (name === local || name.endsWith(`:${local}`)) return value;
  }
  return undefined;
}
