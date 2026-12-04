<!--
  An intake form, filled in and sent: the card's title, the questions shown by
  the answers so far (a question that waits for an earlier answer appears and
  goes as that answer changes, and what it held is not sent while it is
  hidden), a note, and consent where the form asks for it. What is missing is
  said under each question before anything is sent; what the server refuses is
  said there too. An answer refused under a question not shown here, or as one
  the form no longer asks, and consent refused where the form as read asked for
  none, mean that the form changed since it was read: that is said, and the
  form is read again (`onChanged`). Once sent, the form says its thanks and
  offers to send another.
-->
<script lang="ts">
  import { tick } from 'svelte';

  import SubmitButton from '$lib/components/submit-button/SubmitButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    isBlank,
    pointerMember,
    shownFields,
    submittedValues,
    type Answer,
  } from '$lib/logic/intake-form.ts';
  import type { PublicForm } from '$lib/state/board-form-types.ts';
  import { isBackendError } from '$lib/state/index.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import IntakeField from './IntakeField.svelte';

  interface Props {
    form: PublicForm;
    /** Sends the answers; the answer is the thanks to show. */
    send: (submission: {
      title: string;
      note: string;
      values: Record<string, unknown>;
      consentAccepted: boolean;
    }) => Promise<{ thankYouMessage: string }>;
    /** Reads the form again: it asks otherwise than it did when it was read. */
    onChanged?: () => void;
  }

  let { form, send, onChanged }: Props = $props();
  const uid = $props.id();

  let title = $state('');
  let note = $state('');
  let consent = $state(false);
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

  /** The server's refusals, by pointer; what names no member is the failure of the whole. */
  function refused(error: unknown): void {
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
    const changed = error.errors.some((entry) => {
      // Consent is asked for now: the form read again shows it, said as missing.
      if (entry.pointer === '/consentAccepted') return !form.consentRequired;
      const asked = entry.pointer ? pointerMember(entry.pointer, 'values') : undefined;
      return asked !== undefined && (!shown.has(asked) || entry.reason === 'unknown');
    });
    if (changed) {
      failure = m.intake_form_changed();
      onChanged?.();
      return;
    }
    failure = Object.keys(found).length > 0 ? m.intake_errors_summary() : m.intake_send_failed();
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
    try {
      const sent = await send({
        title: title.trim(),
        note,
        values: submittedValues(form.fields, answers),
        consentAccepted: consent,
      });
      thanks = sent.thankYouMessage.trim() || m.intake_thanks();
    } catch (error) {
      refused(error);
    } finally {
      sending = false;
    }
    // The button takes a press again by the time what is wrong is shown.
    if (thanks === undefined) await focusFirstError(root);
  }

  function another(): void {
    title = '';
    note = '';
    consent = false;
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
            bind:checked={consent}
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
