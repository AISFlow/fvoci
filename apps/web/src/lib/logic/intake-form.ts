/**
 * What an intake form shows and sends, by the answers given so far: for the form
 * a visitor fills in and the form a board's admin edits. The server checks all of
 * it again (`PublicBoardForm::answers`); this is so that the visitor sees at once
 * which questions are there and which still need an answer.
 */
import type { PropertyType } from './wire.ts';

/** The types of property a form asks for. */
export const ASKED_TYPES = [
  'text',
  'number',
  'select',
  'multiSelect',
  'date',
  'checkbox',
  'url',
  'email',
  'phone',
] as const satisfies readonly PropertyType[];

export type AskedType = (typeof ASKED_TYPES)[number];

/** The most questions a form asks. */
export const FORM_FIELDS_MAX = 50;

/** Whether a form may ask for a property of this type. */
export function isAskedType(type: PropertyType): type is AskedType {
  return (ASKED_TYPES as readonly PropertyType[]).includes(type);
}

/** Whether a question's answer may decide whether a later one is shown. */
export function isConditionType(type: PropertyType): boolean {
  return type === 'select' || type === 'checkbox';
}

/** The earlier answer a question waits for: an option of a select, `true` or `false` of a checkbox. */
export interface Condition {
  readonly propertyId: string;
  readonly equalsOptionId: string;
}

/** A question as far as whether it is shown goes. */
export interface ConditionalField {
  readonly propertyId: string;
  readonly type: PropertyType;
  readonly showWhen?: Condition | undefined;
}

/** An answer as the form holds it: the text of a field, the options chosen, a checkbox's `true`. */
export type Answer = string | readonly string[];
export type Answers = Readonly<Record<string, Answer | undefined>>;

/** Whether `answer`, of a question of `type`, is what `condition` waits for. A checkbox not answered is not checked. */
export function answerIs(type: PropertyType, answer: Answer | undefined, condition: Condition) {
  const text = typeof answer === 'string' ? answer : '';
  if (type === 'checkbox' && condition.equalsOptionId === 'false') return text !== 'true';
  return text === condition.equalsOptionId;
}

/**
 * The questions shown, by property: each one without a condition, and each one
 * whose condition an earlier question that is shown answers as it waits for.
 */
export function shownFields(fields: readonly ConditionalField[], answers: Answers): Set<string> {
  const shown = new Set<string>();
  fields.forEach((field, index) => {
    const condition = field.showWhen;
    const visible =
      !condition ||
      fields
        .slice(0, index)
        .some(
          (earlier) =>
            shown.has(earlier.propertyId) &&
            earlier.propertyId === condition.propertyId &&
            answerIs(earlier.type, answers[earlier.propertyId], condition),
        );
    if (visible) shown.add(field.propertyId);
  });
  return shown;
}

/** Whether an answer says nothing: no text but spaces, no option, a checkbox not checked. */
export function isBlank(type: PropertyType, answer: Answer | undefined): boolean {
  if (answer === undefined) return true;
  if (typeof answer !== 'string') return answer.length === 0;
  return answer.trim() === '' || (type === 'checkbox' && answer === 'false');
}

/** The value a card keeps of an answer: a date as `{ from }`, a number or a text trimmed. */
export function answerValue(type: PropertyType, answer: Answer): unknown {
  if (typeof answer !== 'string') return [...new Set(answer)];
  const text = type === 'text' ? answer : answer.trim();
  return type === 'date' ? { from: text } : text;
}

/**
 * The values a form sends: the answers to the questions shown that say
 * something, as a card keeps them. What was typed in a question that is hidden
 * now is kept by the form and not sent.
 */
export function submittedValues(
  fields: readonly ConditionalField[],
  answers: Answers,
): Record<string, unknown> {
  const shown = shownFields(fields, answers);
  const values: Record<string, unknown> = {};
  for (const field of fields) {
    const answer = answers[field.propertyId];
    if (!shown.has(field.propertyId) || answer === undefined || isBlank(field.type, answer)) {
      continue;
    }
    values[field.propertyId] = answerValue(field.type, answer);
  }
  return values;
}

/**
 * The questions that a question at `index` may wait for: the earlier ones whose
 * answer is a select's option or a checkbox, other than itself.
 */
export function conditionCandidates<F extends ConditionalField>(
  fields: readonly F[],
  index: number,
): F[] {
  return fields.slice(0, index).filter((field) => isConditionType(field.type));
}

/**
 * The questions moved so that the one at `from` is at `to`, and every
 * condition that would now wait for a later question taken away: a question is
 * shown only by an earlier one.
 */
export function movedField<F extends ConditionalField>(
  questions: readonly F[],
  from: number,
  to: number,
): F[] {
  const moved = [...questions];
  const [field] = moved.splice(from, 1);
  if (!field) return moved;
  moved.splice(to, 0, field);
  return moved.map((each, index) => {
    const condition = each.showWhen;
    if (!condition) return each;
    const earlier = moved.slice(0, index).some((one) => one.propertyId === condition.propertyId);
    return earlier ? each : { ...each, showWhen: undefined };
  });
}

/**
 * The member a JSON Pointer of the server's refusal names under `/<member>/`,
 * unescaped: `/values/a~1b` names the answer under the property `a/b`.
 */
export function pointerMember(pointer: string, member: string): string | undefined {
  const prefix = `/${member}/`;
  if (!pointer.startsWith(prefix)) return undefined;
  const [name = ''] = pointer.slice(prefix.length).split('/');
  return name.replaceAll('~1', '/').replaceAll('~0', '~');
}

/** A question as far as the choices it offers go. */
export interface ChoiceField {
  readonly propertyId: string;
  readonly type: PropertyType;
  readonly options: readonly { readonly id: string }[];
}

/**
 * The answers kept once the form was read again: each choice of a select or a
 * multi-select that its question no longer offers is dropped, and everything
 * else stays as it was typed (an answer to a question the form no longer asks
 * too: it is not sent while no question asks it). With the questions whose
 * choices were dropped, in the form's order.
 */
export function keptAnswers(
  fields: readonly ChoiceField[],
  answers: Answers,
): { answers: Record<string, Answer>; dropped: string[] } {
  const kept: Record<string, Answer> = {};
  for (const [id, answer] of Object.entries(answers)) {
    if (answer !== undefined) kept[id] = answer;
  }
  const dropped: string[] = [];
  for (const field of fields) {
    const answer = kept[field.propertyId];
    if (answer === undefined || (field.type !== 'select' && field.type !== 'multiSelect')) {
      continue;
    }
    const offered = new Set(field.options.map((option) => option.id));
    const still =
      typeof answer === 'string'
        ? answer === '' || offered.has(answer)
          ? answer
          : ''
        : answer.filter((choice) => offered.has(choice));
    if (still === answer || (typeof still !== 'string' && still.length === answer.length)) {
      continue;
    }
    kept[field.propertyId] = still;
    dropped.push(field.propertyId);
  }
  return { answers: kept, dropped };
}
