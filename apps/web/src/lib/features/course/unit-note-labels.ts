/**
 * Display labels, badge styling, and validation messages for personal unit
 * notes (`UnitNotesPanel.svelte`).
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import {
  UNIT_NOTE_CONTENT_MAX_CHARS,
  validateUnitNoteContent,
  type UnitNoteKind,
} from '$lib/state/course-types.ts';

export const KIND_BADGE_CLASS: Record<UnitNoteKind, string> = {
  question: 'bg-option-blue text-foreground border-border',
  mistake: 'bg-option-red text-foreground border-border',
  review: 'bg-option-green text-foreground border-border',
};

export function kindLabel(kind: UnitNoteKind): string {
  switch (kind) {
    case 'question':
      return m.unit_notes_kind_question();
    case 'mistake':
      return m.unit_notes_kind_mistake();
    case 'review':
      return m.unit_notes_kind_review();
  }
}

export function contentErrorText(raw: string): string {
  const problem = validateUnitNoteContent(raw);
  if (problem === 'empty') return m.unit_notes_error_empty();
  if (problem === 'too_long') {
    return m.unit_notes_error_too_long({ max: UNIT_NOTE_CONTENT_MAX_CHARS });
  }
  if (problem === 'invalid_characters') return m.unit_notes_error_invalid_chars();
  return '';
}
