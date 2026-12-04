/**
 * A chart saved as an SVG of its own (`insights-svg.ts`): the colours the
 * page worked out written onto each shape, nothing left that needs the
 * page (classes, theme variables, focus rings, roles), and a title and a
 * background that make the file read alone.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  colorReader,
  standaloneSvg,
  type Resolve,
} from '$lib/features/board-insights/insights-svg.ts';

const SVG_NS = 'http://www.w3.org/2000/svg';

function chart(): SVGSVGElement {
  const holder = document.createElement('div');
  holder.innerHTML = `
    <svg class="chart" viewBox="0 0 320 88" role="group" aria-label="Status" data-testid="bars">
      <title>Old</title>
      <g role="button" tabindex="0" aria-pressed="false" data-row="planned" class="row">
        <rect data-export="skip" class="hit" width="320" height="44"></rect>
        <rect data-export="skip" class="focus" width="320" height="44"></rect>
        <text class="label" x="0" y="22">Planned</text>
        <path data-part="planned" style="fill: var(--option-gray)" d="M0,0 H10 V20 H0 Z"></path>
        <text class="value" x="20" y="22">2</text>
      </g>
    </svg>`;
  const svg = holder.querySelector('svg');
  if (!(svg instanceof SVGSVGElement)) throw new Error('no svg');
  return svg;
}

/** Paints a path grey, text dark, the rest with nothing. */
const resolve: Resolve = (element) => {
  if (element.localName === 'path') return { fill: '#d4d4d8', stroke: 'none' };
  if (element.localName === 'text') {
    return {
      fill: '#18181b',
      'font-family': 'Inter, sans-serif',
      'font-size': '13px',
      'text-anchor': 'end',
    };
  }
  return {};
};

function parsed(text: string): Document {
  return new DOMParser().parseFromString(text, 'image/svg+xml');
}

describe('a chart as an SVG file', () => {
  it('is a document of its own, sized by its view box, titled, on its background', () => {
    const text = standaloneSvg(chart(), { title: 'Distribution', background: '#ffffff', resolve });
    expect(text.startsWith('<?xml version="1.0" encoding="UTF-8"?>\n<svg')).toBe(true);
    const doc = parsed(text);
    expect(doc.querySelector('parsererror')).toBeNull();
    const root = doc.documentElement;
    expect(root.namespaceURI).toBe(SVG_NS);
    expect(root.getAttribute('xmlns')).toBe(SVG_NS);
    expect(root.getAttribute('width')).toBe('320');
    expect(root.getAttribute('height')).toBe('88');
    const [first, second] = [...root.children];
    expect(first?.localName).toBe('title');
    expect(first?.textContent).toBe('Distribution');
    expect(root.querySelectorAll(':scope > title')).toHaveLength(1);
    expect(second?.localName).toBe('rect');
    expect(second?.getAttribute('fill')).toBe('#ffffff');
  });

  it('carries the colours worked out, and nothing that needs the page', () => {
    const text = standaloneSvg(chart(), { title: 'Status', background: '#09090b', resolve });
    expect(text).not.toContain('var(');
    expect(text).not.toMatch(/\sclass=/);
    expect(text).not.toMatch(/\sstyle=/);
    expect(text).not.toMatch(/\s(role|tabindex|aria-[a-z]+|data-[a-z]+)=/);
    const doc = parsed(text);
    expect(doc.querySelector('path')?.getAttribute('fill')).toBe('#d4d4d8');
    const label = doc.querySelector('text');
    expect(label?.getAttribute('fill')).toBe('#18181b');
    expect(label?.getAttribute('font-size')).toBe('13px');
    expect(label?.getAttribute('text-anchor')).toBe('end');
    // The hit area and the focus ring are gone; the background is the one rect left.
    expect(doc.querySelectorAll('rect')).toHaveLength(1);
  });

  it('leaves the chart on the page as it was', () => {
    const svg = chart();
    const before = svg.outerHTML;
    standaloneSvg(svg, { title: 'Status', background: '#ffffff', resolve });
    expect(svg.outerHTML).toBe(before);
  });

  it('takes the size from its attributes where there is no view box', () => {
    const svg = chart();
    svg.removeAttribute('viewBox');
    svg.setAttribute('width', '200');
    svg.setAttribute('height', '50');
    const root = parsed(
      standaloneSvg(svg, { title: 'x', background: 'white', resolve }),
    ).documentElement;
    expect(root.getAttribute('viewBox')).toBe('0 0 200 50');
  });

  it('leaves out the control characters XML has no place for, so that the file parses', () => {
    const svg = chart();
    const label = svg.querySelector('text.label');
    label?.replaceChildren('Plan\u0001ned\u000B\u001F');
    label?.setAttribute('aria-describedby', 'x');
    svg.querySelector('path')?.setAttribute('d', 'M0,0\u0008 H10 V20 H0 Z');
    const text = standaloneSvg(svg, { title: 'Sta\u0002tus\ttab', background: 'white', resolve });
    const controls = Array.from({ length: text.length }, (_, at) => text.charCodeAt(at)).filter(
      (code) => code < 0x20 && code !== 0x09 && code !== 0x0a && code !== 0x0d,
    );
    expect(controls).toEqual([]);
    const doc = parsed(text);
    expect(doc.querySelector('parsererror')).toBeNull();
    expect(doc.querySelector('text')?.textContent).toBe('Planned');
    expect(doc.querySelector('title')?.textContent).toBe('Status\ttab');
  });
});

describe('reading a colour', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  /** A canvas that, like a browser's, keeps its last fill where it is given one it cannot read. */
  function fakeCanvas(): void {
    const known: Record<string, number[]> = {
      transparent: [0, 0, 0, 0],
      '#ff0000': [255, 0, 0, 255],
      'rgb(0 0 255 / 50%)': [0, 0, 255, 128],
    };
    let fill = '#000000';
    let pixel = [0, 0, 0, 0];
    const context = {
      clearRect: () => {
        pixel = [0, 0, 0, 0];
      },
      get fillStyle() {
        return fill;
      },
      set fillStyle(value: string) {
        if (value in known) fill = value;
      },
      fillRect: () => {
        pixel = known[fill] ?? [0, 0, 0, 0];
      },
      getImageData: () => ({ data: Uint8ClampedArray.from(pixel) }),
    };
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
      context as unknown as CanvasRenderingContext2D,
    );
  }

  it('reads a colour as sRGB hex and its alpha', () => {
    fakeCanvas();
    const read = colorReader();
    expect(read('#ff0000')).toEqual({ color: '#ff0000', alpha: 1 });
    expect(read('rgb(0 0 255 / 50%)')).toEqual({ color: '#0000ff', alpha: 128 / 255 });
  });

  it('never gives a colour it cannot read the fill of the one before', () => {
    fakeCanvas();
    const read = colorReader();
    expect(read('#ff0000').color).toBe('#ff0000');
    expect(read('not-a-colour')).toEqual({ color: 'none', alpha: 0 });
    expect(read('')).toEqual({ color: 'none', alpha: 0 });
    expect(read('none')).toEqual({ color: 'none', alpha: 0 });
  });

  it('reads every colour as none where the browser gives no canvas', () => {
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    expect(colorReader()('#ff0000')).toEqual({ color: 'none', alpha: 0 });
  });
});
