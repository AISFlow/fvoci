/**
 * An intake form's address on the server, without an account: `getPublicForm`
 * and `submitPublicForm` under `/forms/{token}`.
 */
import { isAskedType } from '../logic/intake-form.ts';
import type {
  FormSubmission,
  PublicForm,
  PublicFormField,
  PublicForms,
} from '../state/board-form-types.ts';

import type { Schemas } from './convert.ts';
import type { Http } from './http.ts';

/** The questions of a form the web can ask: one of a type it does not know is left out. */
function fieldsOf(fields: readonly Schemas['PublicFormField'][]): PublicFormField[] {
  const asked: PublicFormField[] = [];
  for (const { type, showWhen, ...field } of fields) {
    if (!isAskedType(type)) continue;
    asked.push(showWhen ? { ...field, type, showWhen } : { ...field, type });
  }
  return asked;
}

export class ServerPublicForms implements PublicForms {
  readonly #http: Http;

  constructor(http: Http) {
    this.#http = http;
  }

  async read(token: string, signal?: AbortSignal): Promise<PublicForm> {
    const form = await this.#http.request<Schemas['PublicBoardForm']>(
      '/api/v1/forms/{token}',
      { token },
      signal ? { signal } : {},
    );
    const { consentDigest, ...asked } = form;
    return {
      ...asked,
      fields: fieldsOf(form.fields),
      // Told only while the form asks for consent.
      ...(consentDigest ? { consentDigest } : {}),
    };
  }

  async submit(token: string, submission: FormSubmission) {
    const json: Schemas['FormSubmission'] = submission;
    const sent = await this.#http.request<Schemas['FormSubmitted']>(
      '/api/v1/forms/{token}/submit',
      { token },
      { method: 'POST', json },
    );
    return { thankYouMessage: sent.thankYouMessage };
  }
}
