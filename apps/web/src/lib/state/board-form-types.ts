/**
 * The intake forms of a board: what its admins make and change
 * (`BoardForms`, through the backend's `boardForms`), and what whoever holds a
 * form's address reads and sends (`PublicForms`), without an account.
 */
import type { AskedType, Condition } from '../logic/intake-form.ts';
import type { PropertyOption } from '../logic/wire.ts';

export type FieldCondition = Condition;

/** A question of a form: the board's property it fills in. */
export interface FormField {
  propertyId: string;
  /** Its label; the property's name where it is empty. */
  label: string;
  helpText: string;
  required: boolean;
  /** Shown only while an earlier select or checkbox question has this answer. */
  showWhen?: FieldCondition | undefined;
}

/** How the option of a form's assignment is drawn: any, or one drawn the fewest times. */
export type AssignmentStrategy = 'uniform' | 'balanced';

/** An option of a select property drawn for every card a form takes. */
export interface RandomAssignment {
  propertyId: string;
  optionIds: string[];
  strategy: AssignmentStrategy;
}

/** What a board's admins set of a form. */
export interface BoardFormSettings {
  title: string;
  description: string;
  /** Whether its address takes cards. */
  enabled: boolean;
  submitLabel: string;
  thankYouMessage: string;
  titleFieldLabel: string;
  fields: FormField[];
  /** The values every card it takes has, unasked, by property. */
  defaultProperties: Record<string, unknown>;
  consentRequired: boolean;
  consentText: string;
  randomAssignment?: RandomAssignment | undefined;
}

/** A form as its board's admins read it. */
export interface BoardForm extends BoardFormSettings {
  id: string;
  boardId: string;
  /** The secret of its address: whoever holds it sends cards. */
  token: string;
  /** How many cards each option of the assignment was drawn for. */
  assignmentCounts: Record<string, number>;
  submissionCount: number;
  createdBy: string;
  createdAt: number;
  updatedAt: number;
}

/** A change of a form: what it names is replaced; `randomAssignment: null` takes the assignment away. */
export type BoardFormPatch = Partial<Omit<BoardFormSettings, 'randomAssignment'>> & {
  randomAssignment?: RandomAssignment | null;
};

/** The forms of the boards the reader is an admin of. */
export interface BoardForms {
  /** The forms of a board, the oldest first. */
  list(workspaceId: string, boardId: string): Promise<BoardForm[]>;
  /** Makes a form; one that takes cards is refused while the organization's public links are off. */
  create(workspaceId: string, boardId: string, settings: BoardFormSettings): Promise<BoardForm>;
  update(
    workspaceId: string,
    boardId: string,
    formId: string,
    patch: BoardFormPatch,
  ): Promise<BoardForm>;
  /** Gives the form a new token: its old address opens nothing from then on. */
  rotate(workspaceId: string, boardId: string, formId: string): Promise<BoardForm>;
  /** Deletes the form; the cards it took stay. */
  remove(workspaceId: string, boardId: string, formId: string): Promise<void>;
}

/** The forms' calls, which the server's backend fetches as their own chunk the first time. */
export interface BoardFormsOfBackend {
  readonly boardForms?: () => Promise<BoardForms>;
}

/** A question as whoever holds the address reads it. */
export interface PublicFormField {
  propertyId: string;
  label: string;
  helpText: string;
  required: boolean;
  type: AskedType;
  /** The options of a select or a multi-select. */
  options: PropertyOption[];
  showWhen?: FieldCondition | undefined;
}

/** A form as whoever holds its address reads it: what it asks, and nothing of the board. */
export interface PublicForm {
  title: string;
  description: string;
  titleFieldLabel: string;
  submitLabel: string;
  thankYouMessage: string;
  consentRequired: boolean;
  consentText: string;
  /** The digest of `consentText` while consent is required: what a submission agrees to. */
  consentDigest?: string | undefined;
  fields: PublicFormField[];
}

/**
 * What a filled-in form sends: the card's title, a note for its body, the
 * answers by property, and where consent is required, that it was given and to
 * which words (`consentDigest`, as the form read had it).
 */
export interface FormSubmission {
  title: string;
  note: string;
  values: Record<string, unknown>;
  consentAccepted: boolean;
  consentDigest?: string;
}

/** A form's address, read and sent to without an account. */
export interface PublicForms {
  /** The form; 404 for an address that takes no cards. */
  read(token: string, signal?: AbortSignal): Promise<PublicForm>;
  /** Sends a card; the answer is the form's thank-you message. */
  submit(token: string, submission: FormSubmission): Promise<{ thankYouMessage: string }>;
}
