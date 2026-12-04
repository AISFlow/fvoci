/**
 * In-memory document-to-wiki-page import parser for fast UI and E2E tests.
 * Mirrors the server's title derivation and 422 Problem Details refusals
 * (`document_encrypted`, `document_unsupported`, `document_unreadable`).
 */
import type { DocNode } from '../../editor/schema.ts';

import { fail } from './refuse.ts';

const ALLOWED_EXTENSIONS = ['.hwp', '.hwpx', '.docx'] as const;
const MAX_MEMORY_IMPORT_BYTES = 32 * 1024 * 1024;

/** Derives an NFC-normalized page title from an explicit title or uploaded filename stem. */
export function deriveImportedTitle(explicit: string | undefined, filename: string): string {
  const trimmed = explicit?.trim().normalize('NFC') ?? '';
  if (trimmed !== '') return trimmed;
  const normalized = filename.normalize('NFC');
  const base = normalized.split(/[/\\]/).at(-1) ?? '';
  const lower = base.toLowerCase();
  for (const ext of ALLOWED_EXTENSIONS) {
    if (lower.endsWith(ext) && base.length > ext.length) {
      return base.slice(0, base.length - ext.length).trim();
    }
  }
  return base.trim();
}

/**
 * Simulates server-side `.hwp` / `.hwpx` / `.docx` validation and conversion
 * for the in-memory backend, producing a valid ProseMirror `DocNode` with
 * headings, paragraphs, and tables or throwing the matching 422/413 `BackendError`.
 */
export async function parseMemoryDocument(file: File): Promise<DocNode> {
  if (file.size > MAX_MEMORY_IMPORT_BYTES) {
    fail(413, 'the uploaded document exceeds the size limit', {
      reason: 'file_too_large',
      limit: MAX_MEMORY_IMPORT_BYTES,
    });
  }

  const lower = file.name.toLowerCase();
  const supported = ALLOWED_EXTENSIONS.some((ext) => lower.endsWith(ext));
  const raw = await file.text();

  if (raw.startsWith('ENCRYPTED:') || lower.includes('encrypted')) {
    fail(422, 'the uploaded document is encrypted or password-protected', {
      reason: 'document_encrypted',
    });
  }
  if (!supported) {
    fail(422, 'unsupported document format; upload a .hwp, .hwpx, or .docx file', {
      reason: 'document_unsupported',
    });
  }
  if (raw.startsWith('CORRUPT:') || lower.includes('corrupt') || file.size === 0) {
    fail(422, 'the uploaded document is corrupt or truncated', {
      reason: 'document_unreadable',
    });
  }

  return buildStructuredNodes(raw, deriveImportedTitle(undefined, file.name));
}

function textNode(text: string): DocNode {
  return { type: 'text', text };
}

function paragraphNode(text: string): DocNode {
  return text === '' ? { type: 'paragraph' } : { type: 'paragraph', content: [textNode(text)] };
}

function tableNode(rows: readonly (readonly string[])[]): DocNode {
  const width = Math.max(...rows.map((row) => row.length), 1);
  return {
    type: 'table',
    content: rows.map((row, rowIndex) => ({
      type: 'tableRow',
      content: Array.from({ length: width }, (_, colIndex) => ({
        type: rowIndex === 0 ? 'tableHeader' : 'tableCell',
        content: [paragraphNode(row[colIndex] ?? '')],
      })),
    })),
  };
}

function buildStructuredNodes(raw: string, fallbackHeading: string): DocNode {
  const lines = raw
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line !== '');
  const content: DocNode[] = [];
  let tableRows: string[][] = [];

  const flushTable = (): void => {
    if (tableRows.length === 0) return;
    content.push(tableNode(tableRows));
    tableRows = [];
  };

  for (const line of lines) {
    if (line.includes('|')) {
      tableRows.push(line.split('|').map((cell) => cell.trim()));
      continue;
    }
    flushTable();
    const headingMatch = /^(#{1,3})\s+(.+)$/.exec(line);
    if (headingMatch) {
      const level = (headingMatch[1]?.length ?? 1) as 1 | 2 | 3;
      content.push({
        type: 'heading',
        attrs: { level },
        content: [textNode(headingMatch[2] ?? '')],
      });
    } else {
      content.push(paragraphNode(line));
    }
  }
  flushTable();

  if (content.length === 0) {
    content.push({
      type: 'heading',
      attrs: { level: 1 },
      content: [textNode(fallbackHeading || 'Imported document')],
    });
  }
  return { type: 'doc', content };
}
