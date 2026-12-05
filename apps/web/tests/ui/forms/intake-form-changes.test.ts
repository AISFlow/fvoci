/**
 * An intake form that changed while it was filled in, as the server says when
 * it refuses what was sent: consent given to other words (`consent_changed`,
 * 409) reads the form again with every answer kept and consent unchecked, and
 * says the text changed; a choice its question no longer offers
 * (`unknown_option` under `/values/<property>`) reads the form again once,
 * drops only the choices that went, keeps every other answer, and names the
 * questions whose choices changed.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import FormApp from '$lib/features/forms/FormApp.svelte';
import type {
  FormSubmission,
  PublicForm,
  PublicFormField,
  PublicForms,
} from '$lib/state/board-form-types.ts';
import { BackendError } from '$lib/state/backend.ts';

afterEach(() => {
  cleanup();
});

const OLD_DIGEST = '1'.repeat(64);
const NEW_DIGEST = '2'.repeat(64);

const KIND: PublicFormField = {
  propertyId: 'kind',
  label: 'Kind',
  helpText: '',
  required: false,
  type: 'select',
  options: [
    { id: 'bug', label: 'Bug', color: 'blue' },
    { id: 'idea', label: 'Idea', color: 'blue' },
  ],
};

const TAGS: PublicFormField = {
  propertyId: 'tags',
  label: 'Tags',
  helpText: '',
  required: false,
  type: 'multiSelect',
  options: [
    { id: 'red', label: 'Red', color: 'red' },
    { id: 'blue', label: 'Blue', color: 'blue' },
  ],
};

const WHERE: PublicFormField = {
  propertyId: 'where',
  label: 'Where',
  helpText: '',
  required: false,
  type: 'text',
  options: [],
};

const FORM: PublicForm = {
  title: 'Report a problem',
  description: '',
  titleFieldLabel: 'Summary',
  submitLabel: '',
  thankYouMessage: '',
  consentRequired: true,
  consentText: 'You may write back to me.',
  consentDigest: OLD_DIGEST,
  fields: [KIND, TAGS, WHERE],
};

/** The page of a form read as `read` answers it, sent as `submit` answers. */
function opened(read: PublicForms['read'], submit: (sent: FormSubmission) => Promise<unknown>) {
  const forms: PublicForms = {
    read,
    submit: async (_token, sent) => {
      await submit(sent);
      return { thankYouMessage: '' };
    },
  };
  render(FormApp, { forms: Promise.resolve(forms), token: 'secret' });
}

/** Fills the form in: a title, `Bug`, `Red` and `Blue`, a place, and consent. */
async function filledIn(): Promise<void> {
  await screen.findByTestId('intake-form');
  await fireEvent.input(screen.getByTestId('intake-title'), { target: { value: 'Broken' } });
  await fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'bug' } });
  await fireEvent.click(screen.getByLabelText('Red'));
  await fireEvent.click(screen.getByLabelText('Blue'));
  await fireEvent.input(screen.getByLabelText('Where'), { target: { value: 'Export' } });
  await fireEvent.click(screen.getByTestId('intake-consent'));
}

describe('a form whose consent text changed', () => {
  it('is read again with the answers kept and consent unchecked, and sends the new words', async () => {
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce(FORM)
      .mockResolvedValue({ ...FORM, consentText: 'New words.', consentDigest: NEW_DIGEST });
    const submit = vi
      .fn<(sent: FormSubmission) => Promise<unknown>>()
      .mockRejectedValueOnce(new BackendError(409, { reason: 'consent_changed' }))
      .mockResolvedValue(undefined);
    opened(read, submit);
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText(/The consent text changed/)).toBeInTheDocument();
    expect(await screen.findByText('New words.')).toBeInTheDocument();
    expect(await screen.findByText('Agree to send your response.')).toBeInTheDocument();
    expect(read).toHaveBeenCalledTimes(2);
    const consent = screen.getByTestId('intake-consent');
    expect(consent).not.toBeChecked();
    expect(consent).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByTestId('intake-title')).toHaveValue('Broken');
    expect(screen.getByLabelText('Kind')).toHaveValue('bug');
    expect(screen.getByLabelText('Where')).toHaveValue('Export');
    await fireEvent.click(consent);
    await fireEvent.click(screen.getByTestId('intake-submit'));
    await screen.findByTestId('intake-thanks');
    expect(submit.mock.calls.map(([sent]) => sent.consentDigest)).toEqual([OLD_DIGEST, NEW_DIGEST]);
    expect(submit.mock.calls[1]?.[0]).toMatchObject({
      values: { kind: 'bug', tags: ['red', 'blue'], where: 'Export' },
      consentAccepted: true,
    });
  });

  it('takes no check while it is read again, and a check of the old words is not to the new', async () => {
    let installNew: (form: PublicForm) => void = () => undefined;
    const slow = new Promise<PublicForm>((resolve) => {
      installNew = resolve;
    });
    const read = vi.fn<PublicForms['read']>().mockResolvedValueOnce(FORM).mockReturnValue(slow);
    const submit = vi
      .fn<(sent: FormSubmission) => Promise<unknown>>()
      .mockRejectedValueOnce(new BackendError(409, { reason: 'consent_changed' }))
      .mockResolvedValue(undefined);
    opened(read, submit);
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText(/The consent text changed/)).toBeInTheDocument();
    expect(read).toHaveBeenCalledTimes(2);

    // The old words are still shown while the form is read again: the box takes no check.
    const consent = screen.getByTestId('intake-consent');
    expect(screen.getByText('You may write back to me.')).toBeInTheDocument();
    expect(consent).not.toBeChecked();
    expect(consent).toBeDisabled();
    // A check that reaches the box all the same (jsdom's click passes `disabled`) is to the old words.
    await fireEvent.click(consent);
    expect(consent).toBeChecked();

    installNew({ ...FORM, consentText: 'New words.', consentDigest: NEW_DIGEST });
    expect(await screen.findByText('New words.')).toBeInTheDocument();
    expect(consent).not.toBeChecked();
    await waitFor(() => {
      expect(consent).toBeEnabled();
    });
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText('Agree to send your response.')).toBeInTheDocument();
    expect(consent).toHaveAttribute('aria-invalid', 'true');
    expect(submit).toHaveBeenCalledTimes(1);

    await fireEvent.click(consent);
    expect(consent).toBeChecked();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    await screen.findByTestId('intake-thanks');
    expect(submit.mock.calls.map(([sent]) => sent.consentDigest)).toEqual([OLD_DIGEST, NEW_DIGEST]);
    expect(submit.mock.calls[1]?.[0]).toMatchObject({ consentAccepted: true });
  });

  it('names the questions whose choices went as it was read again, after the new words', async () => {
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce(FORM)
      .mockResolvedValue({
        ...FORM,
        consentText: 'New words.',
        consentDigest: NEW_DIGEST,
        fields: [{ ...KIND, options: [{ id: 'idea', label: 'Idea', color: 'blue' }] }, TAGS, WHERE],
      });
    opened(read, () => Promise.reject(new BackendError(409, { reason: 'consent_changed' })));
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText('New words.')).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByTestId('intake-failure')).toHaveTextContent(
        /^The consent text changed.* The choices of Kind changed while you filled in the form\./,
      );
    });
    expect(screen.getByLabelText('Kind')).toHaveValue('');
    expect(screen.getByLabelText('Kind')).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByText('The choice you made is no longer offered.')).toBeInTheDocument();
    expect(screen.getByTestId('intake-consent')).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByLabelText('Red')).toBeChecked();
    expect(screen.getByLabelText('Where')).toHaveValue('Export');
  });
});

describe('a form whose choices changed', () => {
  it('says the consent went when the form read again only changed its words', async () => {
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce(FORM)
      .mockResolvedValue({ ...FORM, consentText: 'New words.', consentDigest: NEW_DIGEST });
    const unknown = new BackendError(400, {
      errors: [{ pointer: '/values/gone', detail: 'not asked', reason: 'unknown' }],
    });
    opened(read, () => Promise.reject(unknown));
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText('New words.')).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByTestId('intake-failure')).toHaveTextContent(
        /^The consent text changed while you filled in the form\..* This form changed while you filled it in\./,
      );
    });
    expect(screen.getByTestId('intake-consent')).not.toBeChecked();
    expect(screen.getByTestId('intake-consent')).toHaveAttribute('aria-invalid', 'true');
  });

  it('is read again once, drops only the choices that went, and names their questions', async () => {
    const changed: PublicForm = {
      ...FORM,
      fields: [
        { ...KIND, options: [{ id: 'idea', label: 'Idea', color: 'blue' }] },
        { ...TAGS, options: [{ id: 'red', label: 'Red', color: 'red' }] },
        WHERE,
      ],
    };
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce(FORM)
      .mockResolvedValue(changed);
    const stale = new BackendError(400, {
      errors: [
        { pointer: '/values/kind', detail: 'no such option', reason: 'unknown_option' },
        { pointer: '/values/tags', detail: 'no such option', reason: 'unknown_option' },
      ],
    });
    const submit = vi
      .fn<(sent: FormSubmission) => Promise<unknown>>()
      .mockRejectedValueOnce(stale)
      .mockResolvedValue(undefined);
    opened(read, submit);
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(
      await screen.findByText('The choices of Kind, Tags changed while you filled in the form.', {
        exact: false,
      }),
    ).toBeInTheDocument();
    expect(read).toHaveBeenCalledTimes(2);
    expect(screen.getByLabelText('Kind')).toHaveValue('');
    expect(screen.getByLabelText('Kind')).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByLabelText('Red')).toBeChecked();
    expect(screen.queryByLabelText('Blue')).toBeNull();
    expect(screen.getByLabelText('Where')).toHaveValue('Export');
    expect(screen.getByTestId('intake-consent')).toBeChecked();
    expect(screen.getByTestId('intake-title')).toHaveValue('Broken');
    await fireEvent.click(screen.getByTestId('intake-submit'));
    await screen.findByTestId('intake-thanks');
    expect(read).toHaveBeenCalledTimes(2);
    expect(submit.mock.calls[1]?.[0]).toMatchObject({
      values: { tags: ['red'], where: 'Export' },
      consentDigest: OLD_DIGEST,
    });
  });

  it('takes back a consent the form read again shows other words for', async () => {
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce(FORM)
      .mockResolvedValue({
        ...FORM,
        consentText: 'New words.',
        consentDigest: NEW_DIGEST,
        fields: [{ ...KIND, options: [{ id: 'idea', label: 'Idea', color: 'blue' }] }, TAGS, WHERE],
      });
    const stale = new BackendError(400, {
      errors: [{ pointer: '/values/kind', detail: 'no such option', reason: 'unknown_option' }],
    });
    const submit = vi
      .fn<(sent: FormSubmission) => Promise<unknown>>()
      .mockRejectedValueOnce(stale)
      .mockResolvedValue(undefined);
    opened(read, submit);
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText(/The choices of Kind changed/)).toBeInTheDocument();
    expect(screen.getByText('New words.')).toBeInTheDocument();
    // Why the box went unchecked is said first, as when the server refused the words.
    expect(screen.getByTestId('intake-failure')).toHaveTextContent(
      /^The consent text changed while you filled in the form\..* The choices of Kind changed/,
    );
    const consent = screen.getByTestId('intake-consent');
    expect(consent).not.toBeChecked();
    expect(consent).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByText('Agree to send your response.')).toBeInTheDocument();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(screen.getByTestId('intake-failure')).toHaveTextContent('Some answers need attention.');
    expect(submit).toHaveBeenCalledTimes(1);

    await fireEvent.click(consent);
    await fireEvent.click(screen.getByTestId('intake-submit'));
    await screen.findByTestId('intake-thanks');
    expect(submit.mock.calls.map(([sent]) => sent.consentDigest)).toEqual([OLD_DIGEST, NEW_DIGEST]);
  });

  it('names a question whose choice went though the server named none of it', async () => {
    const changed: PublicForm = {
      ...FORM,
      fields: [{ ...KIND, options: [{ id: 'idea', label: 'Idea', color: 'blue' }] }, TAGS, WHERE],
    };
    const read = vi
      .fn<PublicForms['read']>()
      .mockResolvedValueOnce(FORM)
      .mockResolvedValue(changed);
    const unknown = new BackendError(400, {
      errors: [{ pointer: '/values/gone', detail: 'not asked', reason: 'unknown' }],
    });
    opened(read, () => Promise.reject(unknown));
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(await screen.findByText(/The choices of Kind changed/)).toBeInTheDocument();
    expect(screen.getByLabelText('Kind')).toHaveValue('');
    expect(screen.getByLabelText('Red')).toBeChecked();
    expect(screen.getByLabelText('Blue')).toBeChecked();
  });

  it('leaves an answer changed while it is read again as it is', async () => {
    let installNew: (form: PublicForm) => void = () => undefined;
    const slow = new Promise<PublicForm>((resolve) => {
      installNew = resolve;
    });
    const read = vi.fn<PublicForms['read']>().mockResolvedValueOnce(FORM).mockReturnValue(slow);
    const submit = vi
      .fn<(sent: FormSubmission) => Promise<unknown>>()
      .mockRejectedValueOnce(refusedChoices('kind'))
      .mockResolvedValue(undefined);
    opened(read, submit);
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    const kind = screen.getByLabelText('Kind');
    await waitFor(() => {
      expect(kind).toHaveAttribute('aria-invalid', 'true');
    });
    // Another choice, while the form is read again: not the one the server refused.
    await fireEvent.change(kind, { target: { value: 'idea' } });
    const ideaOnly = { ...KIND, options: [{ id: 'idea', label: 'Idea', color: 'blue' as const }] };
    installNew({ ...FORM, fields: [ideaOnly, TAGS, WHERE] });
    await readAgain();
    expect(screen.getByText(/This form changed while you filled it in/)).toBeInTheDocument();
    expect(screen.queryByText(/The choices of/)).toBeNull();
    expect(kind).toHaveValue('idea');
    expect(kind).not.toHaveAttribute('aria-invalid', 'true');
    await fireEvent.click(screen.getByTestId('intake-submit'));
    await screen.findByTestId('intake-thanks');
    expect(submit.mock.calls[1]?.[0]).toMatchObject({ values: { kind: 'idea' } });
  });

  it('names, when it cannot be read again, only the refused choices still as sent', async () => {
    let failToRead: (error: unknown) => void = () => undefined;
    const failing = new Promise<PublicForm>((_resolve, reject) => {
      failToRead = reject;
    });
    const read = vi.fn<PublicForms['read']>().mockResolvedValueOnce(FORM).mockReturnValue(failing);
    opened(read, () => Promise.reject(refusedChoices('kind', 'tags')));
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    const kind = screen.getByLabelText('Kind');
    await waitFor(() => {
      expect(kind).toHaveAttribute('aria-invalid', 'true');
    });
    await fireEvent.change(kind, { target: { value: 'idea' } });
    failToRead(new BackendError(503, {}));
    await readAgain();
    expect(screen.getByText(/The choices of Tags changed/)).toBeInTheDocument();
    expect(screen.queryByText(/The choices of Kind/)).toBeNull();
    expect(kind).not.toHaveAttribute('aria-invalid', 'true');
  });

  it('names, when it cannot be read again, a refused choice as sent though sent again meanwhile', async () => {
    let failToRead: (error: unknown) => void = () => undefined;
    const failing = new Promise<PublicForm>((_resolve, reject) => {
      failToRead = reject;
    });
    const read = vi.fn<PublicForms['read']>().mockResolvedValueOnce(FORM).mockReturnValue(failing);
    const submit = vi
      .fn<(sent: FormSubmission) => Promise<unknown>>()
      .mockRejectedValue(refusedChoices('kind'));
    opened(read, submit);
    await filledIn();
    await fireEvent.click(screen.getByTestId('intake-submit'));
    const kind = screen.getByLabelText('Kind');
    await waitFor(() => {
      expect(kind).toHaveAttribute('aria-invalid', 'true');
    });
    // Sent again without a title while the form is read again: only the title is said wrong.
    await fireEvent.input(screen.getByTestId('intake-title'), { target: { value: '' } });
    await fireEvent.click(screen.getByTestId('intake-submit'));
    expect(kind).not.toHaveAttribute('aria-invalid', 'true');
    failToRead(new BackendError(503, {}));
    await readAgain();
    expect(screen.getByText(/The choices of Kind changed/)).toBeInTheDocument();
    expect(kind).toHaveAttribute('aria-invalid', 'true');
    expect(submit).toHaveBeenCalledTimes(1);
  });
});

/** The server's refusal of the choices of `properties`, which their questions no longer offer. */
function refusedChoices(...properties: string[]): BackendError {
  return new BackendError(400, {
    errors: properties.map((id) => ({
      pointer: `/values/${id}`,
      detail: 'no such option',
      reason: 'unknown_option',
    })),
  });
}

/** Lets the reading of the form again end: consent takes a check once more. */
async function readAgain(): Promise<void> {
  await waitFor(() => {
    expect(screen.getByTestId('intake-consent')).toBeEnabled();
  });
}
