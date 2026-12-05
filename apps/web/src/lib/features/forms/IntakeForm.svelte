<!--
  An intake form, filled in and sent: the card's title, the questions shown by
  the answers so far (a question that waits for an earlier answer appears and
  goes as that answer changes, and what it held is not sent while it is
  hidden), a note, and consent where the form asks for it. What is missing is
  said under each question before anything is sent; what the server refuses is
  said there too. An answer refused under a question not shown here, as one
  the form no longer asks, or as a choice its question no longer offers
  (`unknown_option`), means that the form changed since it was read: that is
  said, and the form is read again once (`onChanged`); a choice no longer
  offered is dropped, every other answer stays, and the questions whose
  choices went are named. A form whose consent text changed since it was read
  (`consent_changed`: the consent sent was to other words, or to none) is read
  again too, with every answer kept and consent unchecked, saying that the
  text changed, and the questions whose choices went named as above. Consent
  is to the words shown when the box was checked, sent as their digest: any
  reading of the form that shows other words unchecks it, one that shows the
  same words keeps it, and the box takes no check while the form is read
  again. Once sent, the form says its thanks and offers to send another.
-->
<script lang="ts">
  import { tick } from 'svelte';

  import SubmitButton from '$lib/components/submit-button/SubmitButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    isBlank,
    keptAnswers,
    pointerMember,
    shownFields,
    submittedValues,
    type Answer,
  } from '$lib/logic/intake-form.ts';
  import type { FormSubmission, PublicForm } from '$lib/state/board-form-types.ts';
  import { isBackendError } from '$lib/state/backend.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import IntakeField from './IntakeField.svelte';

  interface Props {
    form: PublicForm;
    /** Sends the answers; the answer is the thanks to show. */
    send: (submission: FormSubmission) => Promise<{ thankYouMessage: string }>;
    /**
     * Reads the form again: it asks otherwise than it did when it was read.
     * The form read, once it is the one shown; nothing if it was not read.
     */
    onChanged?: () => Promise<PublicForm | undefined>;
  }

  /** What reading the form again changed of what was filled in. */
  interface Reread {
    /** The questions whose chosen options went. */
    dropped: string[];
    /** Whether the consent given went, as the form shows other words. */
    consentWent: boolean;
  }

  /** What was agreed to: the words' digest, where the form told one. */
  interface Agreement {
    digest: string | undefined;
  }

  /**
   * No agreement to `_words`, the words the form shows: what consent starts
   * at, and goes back to whenever the words change.
   */
  const noAgreementTo = (_words: string): Agreement | undefined => undefined;

  let { form, send, onChanged }: Props = $props();
  const uid = $props.id();

  let title = $state('');
  let note = $state('');
  /** The consent words the form shows: their digest, where it tells one, and their text. */
  const shownWords = $derived(`${form.consentDigest ?? ''}\n${form.consentText}`);
  /**
   * The words agreed to, as the form showed them when the box was checked:
   * their digest, where it told one. Unchecking takes it back, and so does a
   * form that shows other words, however it was read; one that shows the same
   * words keeps it.
   */
  let agreedTo = $derived(noAgreementTo(shownWords));
  const consent = $derived(agreedTo !== undefined);
  /** The reading of the form under way, once it changed; a later one replaces it. */
  let rereading = $state.raw<object>();
  let answers = $state<Record<string, Answer>>({});
  /** What is wrong, by the JSON Pointer of the member of the submission. */
  let errors = $state.raw<Record<string, string>>({});
  /** What went wrong with the sending as a whole. */
  let failure = $state('');
  let sending = $state(false);
  /** The thanks, once the form was sent. */
  let thanks = $state<string>();

  const shown = $derived(shownFields(form.fields, answers));

  const pointerOf = (propertyId: string) =>
    `/values/${propertyId.replaceAll('~', '~0').replaceAll('/', '~1')}`;

  /** What is missing, by pointer, before anything is sent. */
  function missing(): Record<string, string> {
    const found: Record<string, string> = {};
    if (title.trim() === '') found['/title'] = m.intake_error_required();
    for (const field of form.fields) {
      if (!field.required || !shown.has(field.propertyId)) continue;
      if (isBlank(field.type, answers[field.propertyId])) {
        found[pointerOf(field.propertyId)] = m.intake_error_required();
      }
    }
    if (form.consentRequired && !consent) found['/consentAccepted'] = m.intake_error_consent();
    return found;
  }

  /** Whether two answers are the same choice, text or choices. */
  const sameAnswer = (one: Answer | undefined, other: Answer | undefined): boolean =>
    typeof one === 'string' || typeof other === 'string' || !one || !other
      ? one === other
      : one.length === other.length && one.every((value, at) => value === other[at]);

  /**
   * The server's refusals, by pointer; what names no member is the failure of the
   * whole. `sent` is what each question held when the refused answers were sent.
   */
  async function refused(error: unknown, sent: Record<string, Answer>): Promise<void> {
    if (!isBackendError(error)) {
      failure = m.intake_send_failed();
      return;
    }
    if (error.status === 429) {
      const minutes = Math.max(1, Math.ceil((error.retryAfter ?? 60) / 60));
      failure = m.intake_rate_limited({ minutes: String(minutes) });
      return;
    }
    if (error.status === 404) {
      failure = m.intake_gone();
      return;
    }
    if (error.status === 409 && error.reason === 'consent_changed') {
      agreedTo = undefined;
      errors = {};
      failure = m.intake_consent_changed();
      const read = await readAgain();
      if (read === undefined) return;
      // Said as missing once the form read again is the one shown, if it asks for consent.
      if (form.consentRequired) errors = { '/consentAccepted': m.intake_error_consent() };
      if (read.dropped.length > 0) choicesWent(read.dropped, failure);
      return;
    }
    const found: Record<string, string> = {};
    for (const entry of error.errors) {
      if (!entry.pointer) continue;
      const required = entry.reason === 'required';
      found[entry.pointer] =
        entry.pointer === '/consentAccepted'
          ? m.intake_error_consent()
          : required
            ? m.intake_error_required()
            : m.intake_error_invalid();
    }
    errors = found;
    const stale: string[] = [];
    const changed = error.errors.some((entry) => {
      const asked = entry.pointer ? pointerMember(entry.pointer, 'values') : undefined;
      if (asked !== undefined && entry.reason === 'unknown_option') stale.push(asked);
      return asked !== undefined && (!shown.has(asked) || entry.reason === 'unknown');
    });
    if (!changed && stale.length === 0) {
      failure = Object.keys(found).length > 0 ? m.intake_errors_summary() : m.intake_send_failed();
      return;
    }
    failure = m.intake_form_changed();
    const read = await readAgain();
    // A consent the form read again took back, as it shows other words, is said first.
    const consentWent = read?.consentWent === true ? m.intake_consent_changed() : undefined;
    if (consentWent !== undefined) failure = `${consentWent} ${failure}`;
    // The choices that went are the answers the form read again dropped. Unread, they
    // are those the server named that still hold what was sent: one changed since is
    // clear, whatever was said meanwhile (a sending again replaces what is said wrong).
    const went = read ? read.dropped : stale.filter((id) => sameAnswer(answers[id], sent[id]));
    if (went.length > 0) choicesWent(went, consentWent);
  }

  /**
   * Reads the form again, once, and keeps what still applies of the answers
   * (`keptAnswers`): what the reading changed of what was filled in, or nothing
   * if the form was not read, or a later reading is the one shown. A consent
   * the form read again took back, as it shows other words, is said as missing.
   */
  async function readAgain(): Promise<Reread | undefined> {
    const mine = {};
    rereading = mine;
    const agreed = agreedTo !== undefined;
    try {
      const fresh = await onChanged?.();
      if (!fresh) return undefined;
      const kept = keptAnswers(fresh.fields, answers);
      answers = kept.answers;
      const consentWent = agreed && agreedTo === undefined && form.consentRequired;
      if (consentWent) errors = { ...errors, '/consentAccepted': m.intake_error_consent() };
      return { dropped: kept.dropped, consentWent };
    } finally {
      if (rereading === mine) rereading = undefined;
    }
  }

  /**
   * Says which questions' choices went since the form was read, each under
   * itself too, after `notice` where there is one.
   */
  function choicesWent(stale: readonly string[], notice?: string): void {
    const labels = form.fields
      .filter((field) => stale.includes(field.propertyId))
      .map((field) => field.label);
    const said = { ...errors };
    for (const id of stale) said[pointerOf(id)] = m.intake_choice_gone();
    errors = said;
    if (labels.length === 0) return;
    const changed = m.intake_choices_changed({ questions: labels.join(', ') });
    failure = notice === undefined ? changed : `${notice} ${changed}`;
  }

  /** Moves to the first answer said wrong, once it is drawn as such. */
  async function focusFirstError(root: HTMLFormElement): Promise<void> {
    await tick();
    root.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }

  async function submit(event: SubmitEvent & { currentTarget: HTMLFormElement }): Promise<void> {
    event.preventDefault();
    const root = event.currentTarget;
    if (sending) return;
    failure = '';
    errors = missing();
    if (Object.keys(errors).length > 0) {
      failure = m.intake_errors_summary();
      await focusFirstError(root);
      return;
    }
    sending = true;
    const sent = $state.snapshot(answers);
    let refusal: { error: unknown } | undefined;
    try {
      const received = await send({
        title: title.trim(),
        note,
        values: submittedValues(form.fields, answers),
        consentAccepted: consent,
        // The words agreed to, as they were when the box was checked: the server
        // takes the consent only to the words it has.
        ...(form.consentRequired && agreedTo?.digest !== undefined
          ? { consentDigest: agreedTo.digest }
          : {}),
      });
      thanks = received.thankYouMessage.trim() || m.intake_thanks();
    } catch (error) {
      refusal = { error };
    } finally {
      // The button takes a press again by the time what is wrong is shown, while
      // a form that changed is read again.
      sending = false;
    }
    if (refusal === undefined) return;
    await refused(refusal.error, sent);
    await focusFirstError(root);
  }

  function another(): void {
    title = '';
    note = '';
    agreedTo = undefined;
    answers = {};
    errors = {};
    failure = '';
    thanks = undefined;
  }

  /** Takes away what was said wrong of the member at `pointer`, once it is changed. */
  function clear(pointer: string): void {
    if (!(pointer in errors)) return;
    errors = Object.fromEntries(Object.entries(errors).filter(([key]) => key !== pointer));
  }

  function answer(propertyId: string, value: Answer): void {
    answers[propertyId] = value;
    clear(pointerOf(propertyId));
  }
</script>

{#if thanks !== undefined}
  <div class="grid gap-4" role="status" data-testid="intake-thanks">
    <p class="text-base whitespace-pre-line">{thanks}</p>
    <Button
      variant="outline"
      class="min-h-touch justify-self-start"
      data-testid="intake-another"
      onclick={another}
    >
      {m.intake_another()}
    </Button>
  </div>
{:else}
  <form class="grid gap-5" novalidate onsubmit={submit} data-testid="intake-form">
    <div class="grid gap-1.5">
      <label for={`${uid}-title`} class="text-sm font-medium">
        {form.titleFieldLabel || m.intake_title_default()}
        <span class="font-normal text-muted-foreground">· {m.intake_required()}</span>
      </label>
      <Input
        id={`${uid}-title`}
        class="h-auto min-h-touch text-base"
        bind:value={title}
        oninput={() => {
          clear('/title');
        }}
        maxlength={16383}
        required
        aria-invalid={errors['/title'] ? 'true' : undefined}
        aria-describedby={errors['/title'] ? `${uid}-title-error` : undefined}
        data-testid="intake-title"
      />
      {#if errors['/title']}
        <p id={`${uid}-title-error`} class="text-sm text-destructive">{errors['/title']}</p>
      {/if}
    </div>

    {#each form.fields as field, index (field.propertyId)}
      {#if shown.has(field.propertyId)}
        <IntakeField
          {field}
          id={`${uid}-f${index}`}
          value={answers[field.propertyId]}
          error={errors[pointerOf(field.propertyId)]}
          onChange={(value: Answer) => {
            answer(field.propertyId, value);
          }}
        />
      {/if}
    {/each}

    <div class="grid gap-1.5">
      <label for={`${uid}-note`} class="text-sm font-medium">{m.intake_note_label()}</label>
      <Textarea
        id={`${uid}-note`}
        class="min-h-24 text-base"
        bind:value={note}
        oninput={() => {
          clear('/note');
        }}
        maxlength={10000}
        aria-invalid={errors['/note'] ? 'true' : undefined}
        aria-describedby={errors['/note'] ? `${uid}-note-error` : undefined}
        data-testid="intake-note"
      />
      {#if errors['/note']}
        <p id={`${uid}-note-error`} class="text-sm text-destructive">{errors['/note']}</p>
      {/if}
    </div>

    {#if form.consentRequired}
      <div class="grid gap-1.5">
        <label class="flex min-h-touch items-center gap-3 text-base">
          <input
            type="checkbox"
            class="size-5 shrink-0 accent-primary"
            bind:checked={
              () => consent,
              (checked) => {
                agreedTo = checked ? { digest: form.consentDigest } : undefined;
              }
            }
            disabled={rereading !== undefined}
            required
            aria-invalid={errors['/consentAccepted'] ? 'true' : undefined}
            aria-describedby={errors['/consentAccepted'] ? `${uid}-consent-error` : undefined}
            onchange={() => {
              clear('/consentAccepted');
            }}
            data-testid="intake-consent"
          />
          <span class="min-w-0 break-words whitespace-pre-line">
            {form.consentText || m.intake_consent_default()}
          </span>
        </label>
        {#if errors['/consentAccepted']}
          <p id={`${uid}-consent-error`} class="text-sm text-destructive">
            {errors['/consentAccepted']}
          </p>
        {/if}
      </div>
    {/if}

    <p class="text-sm text-destructive empty:hidden" role="alert" data-testid="intake-failure">
      {failure}
    </p>
    <SubmitButton working={sending} class="min-h-touch w-full sm:w-auto" testId="intake-submit">
      {form.submitLabel || m.intake_submit()}
    </SubmitButton>
  </form>
{/if}
