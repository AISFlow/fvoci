/**
 * The page of an intake form's address: its own route, the questions a select
 * or a checkbox shows, what is missing said before anything is sent, the
 * server's refusals and its limit said where they belong, the thanks and
 * another response; an address that takes no cards says only that; a form
 * that changed while it was filled in is read again, and a reading again that
 * fails offers to try once more over what was typed.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import FormApp from '$lib/features/forms/FormApp.svelte';
import type { FormSubmission, PublicForm, PublicForms } from '$lib/state/board-form-types.ts';
import { BackendError } from '$lib/state/backend.ts';

import { parseRoute, routePath } from '../../../src/app/route-path.ts';

afterEach(() => {
  cleanup();
});

const FORM: PublicForm = {
  title: 'Report a problem',
  description: 'Tell us what broke.',
  titleFieldLabel: 'Summary',
  submitLabel: '',
  thankYouMessage: '',
  consentRequired: true,
  consentText: 'You may write back to me.',
  consentDigest: 'a'.repeat(64),
  fields: [
    {
      propertyId: 'kind',
      label: 'Kind',
      helpText: '',
      required: false,
      type: 'select',
      options: [
        { id: 'bug', label: 'Bug', color: 'blue' },
        { id: 'idea', label: 'Idea', color: 'blue' },
      ],
    },
    {
      propertyId: 'steps',
      label: 'Steps',
      helpText: 'What you did',
      required: true,
      type: 'text',
      options: [],
      showWhen: { propertyId: 'kind', equalsOptionId: 'bug' },
    },
  ],
};

function shown(submit: (submission: FormSubmission) => Promise<{ thankYouMessage: string }>) {
  const forms: PublicForms = {
    read: () => Promise.resolve(FORM),
    submit: (_token, submission) => submit(submission),
  };
  render(FormApp, { forms: Promise.resolve(forms), token: 'secret' });
}

describe('the page of an intake form', () => {
  it('is a route of its own', () => {
    expect(parseRoute('/forms/abc', '')).toEqual({ kind: 'form', formToken: 'abc' });
    expect(parseRoute('/app/forms/a%2Fb', 'app')).toEqual({ kind: 'form', formToken: 'a/b' });
    expect(parseRoute('/forms', '').kind).toBe('unknown');
    expect(parseRoute('/forms/a/b', '').kind).toBe('unknown');
    expect(routePath({ kind: 'form', formToken: 'a/b' }, 'app')).toBe('/app/forms/a%2Fb');
  });

  it('shows a question while the answer it waits for is given, and sends only what is shown', async () => {
    const submit = vi.fn((_submission: FormSubmission) =>
      Promise.resolve({ thankYouMessage: 'Thanks, we read every one.' }),
    );
    shown(submit);
    await screen.findByRole('heading', { name: 'Report a problem' });
    expect(screen.queryByLabelText(/^Steps/)).toBeNull();
    await fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'bug' } });
    const steps = screen.getByLabelText(/^Steps/);
    await fireEvent.input(steps, { target: { value: 'Pressed export' } });
    await fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'idea' } });
    expect(screen.queryByLabelText(/^Steps/)).toBeNull();
    await fireEvent.input(screen.getByTestId('intake-title'), { target: { value: ' A wish ' } });
    await fireEvent.click(screen.getByTestId('intake-consent'));
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByTestId('intake-thanks')).toHaveTextContent(
      'Thanks, we read every one.',
    );
    expect(submit).toHaveBeenCalledExactlyOnceWith({
      title: 'A wish',
      note: '',
      values: { kind: 'idea' },
      consentAccepted: true,
      consentDigest: 'a'.repeat(64),
    });
    await fireEvent.click(screen.getByTestId('intake-another'));
    expect(screen.getByTestId('intake-title')).toHaveValue('');
  });

  it('says what is missing before anything is sent', async () => {
    const submit = vi.fn(() => Promise.resolve({ thankYouMessage: '' }));
    shown(submit);
    await screen.findByTestId('intake-form');
    await fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'bug' } });
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(screen.getByTestId('intake-failure')).toHaveTextContent('Some answers need attention.');
    expect(screen.getAllByText('This answer is required.')).toHaveLength(2);
    expect(screen.getByText('Agree to send your response.')).toBeInTheDocument();
    expect(screen.getByLabelText(/^Steps/)).toHaveAttribute('aria-invalid', 'true');
    expect(submit).not.toHaveBeenCalled();
  });

  it('says a refused answer under its question, and the limit with its wait', async () => {
    const refusal = new BackendError(422, {
      errors: [{ pointer: '/values/steps', detail: 'too long', reason: 'too_long' }],
    });
    const submit = vi
      .fn<(submission: FormSubmission) => Promise<{ thankYouMessage: string }>>()
      .mockRejectedValueOnce(refusal)
      .mockRejectedValueOnce(new BackendError(429, { retryAfter: 125 }));
    shown(submit);
    await screen.findByTestId('intake-form');
    await fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'bug' } });
    await fireEvent.input(screen.getByLabelText(/^Steps/), { target: { value: 'x' } });
    await fireEvent.input(screen.getByTestId('intake-title'), { target: { value: 'Broken' } });
    await fireEvent.click(screen.getByTestId('intake-consent'));
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText('Check this answer.')).toBeInTheDocument();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText(/Try again in 3 min\./)).toBeInTheDocument();
  });

  it('says only that it is not there for an address that takes no cards', async () => {
    const forms: PublicForms = {
      read: () => Promise.reject(new BackendError(404, {})),
      submit: () => Promise.reject(new Error('not sent')),
    };
    render(FormApp, { forms: Promise.resolve(forms), token: 'gone' });
    expect(await screen.findByTestId('intake-missing')).toHaveTextContent(
      "This form isn't available",
    );
    expect(screen.queryByTestId('intake-form')).toBeNull();
  });

  it('says a refused note under it, and takes it away once the note changes', async () => {
    const refusal = new BackendError(400, {
      errors: [{ pointer: '/note', detail: 'no body', reason: 'invalid' }],
    });
    shown(() => Promise.reject(refusal));
    await screen.findByTestId('intake-form');
    await fireEvent.input(screen.getByTestId('intake-title'), { target: { value: 'Broken' } });
    await fireEvent.click(screen.getByTestId('intake-consent'));
    await fireEvent.click(screen.getByTestId('intake-submit'));
    const note = screen.getByTestId('intake-note');
    await waitFor(() => {
      expect(note).toHaveAttribute('aria-invalid', 'true');
    });
    expect(note).toHaveAccessibleDescription('Check this answer.');
    await fireEvent.input(note, { target: { value: 'More' } });
    expect(note).not.toHaveAttribute('aria-invalid');
    expect(screen.queryByText('Check this answer.')).toBeNull();
  });

  it('marks every box of a choice that is missing', async () => {
    const tags: PublicForm = {
      ...FORM,
      consentRequired: false,
      fields: [
        {
          propertyId: 'tags',
          label: 'Tags',
          helpText: '',
          required: true,
          type: 'multiSelect',
          options: [
            { id: 'x', label: 'X', color: 'blue' },
            { id: 'y', label: 'Y', color: 'blue' },
          ],
        },
      ],
    };
    const forms: PublicForms = {
      read: () => Promise.resolve(tags),
      submit: () => Promise.reject(new Error('not sent')),
    };
    render(FormApp, { forms: Promise.resolve(forms), token: 'secret' });
    await screen.findByTestId('intake-form');
    await fireEvent.click(screen.getByTestId('intake-submit'));
    for (const box of [screen.getByLabelText('X'), screen.getByLabelText('Y')]) {
      expect(box).toHaveAttribute('aria-invalid', 'true');
    }
  });

  it('says that the form changed, reads it again, and shows only the last reading', async () => {
    let answerLater: (form: PublicForm) => void = () => undefined;
    const later = new Promise<PublicForm>((resolve) => {
      answerLater = resolve;
    });
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce(FORM)
      .mockReturnValueOnce(later)
      .mockResolvedValueOnce({ ...FORM, title: 'Read last', fields: [] });
    const refusal = new BackendError(400, {
      errors: [{ pointer: '/values/kind', detail: 'not asked', reason: 'unknown' }],
    });
    const forms: PublicForms = { read, submit: () => Promise.reject(refusal) };
    render(FormApp, { forms: Promise.resolve(forms), token: 'secret' });
    await screen.findByTestId('intake-form');
    await fireEvent.input(screen.getByTestId('intake-title'), { target: { value: 'Broken' } });
    await fireEvent.click(screen.getByTestId('intake-consent'));
    // The server's form no longer asks the kind: the answer is under no question of its.
    await fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'idea' } });
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText(/This form changed while you filled it in/)).toBeInTheDocument();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByRole('heading', { name: 'Read last' })).toBeInTheDocument();
    answerLater({ ...FORM, title: 'Read too late' });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(screen.getByRole('heading', { name: 'Read last' })).toBeInTheDocument();
    // The form read anew is filled in again: what was said of the old one stays until then.
    expect(screen.getByTestId('intake-failure')).toHaveTextContent(
      /This form changed while you filled it in/,
    );
    expect(read).toHaveBeenCalledTimes(3);
  });

  it('reads the form again when it asks for consent it did not, and shows it said as missing', async () => {
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce({ ...FORM, consentRequired: false, consentDigest: undefined })
      .mockResolvedValue(FORM);
    const refusal = new BackendError(409, { reason: 'consent_changed' });
    const submit = vi.fn((_submission: FormSubmission) => Promise.reject(refusal));
    const forms: PublicForms = { read, submit: (_token, submission) => submit(submission) };
    render(FormApp, { forms: Promise.resolve(forms), token: 'secret' });
    await screen.findByTestId('intake-form');
    expect(screen.queryByTestId('intake-consent')).toBeNull();
    await fireEvent.input(screen.getByTestId('intake-title'), { target: { value: 'Broken' } });
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText(/The consent text changed/)).toBeInTheDocument();
    expect(submit.mock.calls[0]?.[0]).not.toHaveProperty('consentDigest');
    expect(await screen.findByText('Agree to send your response.')).toBeInTheDocument();
    const consent = screen.getByTestId('intake-consent');
    expect(consent).toHaveAttribute('aria-invalid', 'true');
    expect(read).toHaveBeenCalledTimes(2);
    expect(screen.getByTestId('intake-title')).toHaveValue('Broken');
  });

  it('keeps the form and what was typed when reading it again fails, and offers to try again', async () => {
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce(FORM)
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockResolvedValue(FORM);
    const refusal = new BackendError(400, {
      errors: [{ pointer: '/values/gone', detail: 'not asked', reason: 'unknown' }],
    });
    const forms: PublicForms = { read, submit: () => Promise.reject(refusal) };
    render(FormApp, { forms: Promise.resolve(forms), token: 'secret' });
    await screen.findByTestId('intake-form');
    await fireEvent.input(screen.getByTestId('intake-title'), { target: { value: 'Broken' } });
    await fireEvent.click(screen.getByTestId('intake-consent'));
    await fireEvent.click(screen.getByTestId('intake-submit'));
    const banner = await screen.findByTestId('intake-reread-failed');
    expect(banner).toHaveTextContent('The form could not be read again.');
    expect(screen.getByTestId('intake-title')).toHaveValue('Broken');
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(screen.queryByTestId('intake-reread-failed')).toBeNull();
    });
    expect(read).toHaveBeenCalledTimes(3);
    expect(screen.getByTestId('intake-title')).toHaveValue('Broken');
  });
});
