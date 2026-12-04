<!--
  Making or changing an intake form of a board, in a sheet over the share
  dialog: its title and description, the words of its title question, button
  and thanks, its questions (`FormQuestionsEditor`), what every card gets
  unasked and what is drawn for it (`FormCardValuesEditor`), and the consent
  it asks for. It opens and saves without what names a property or an option
  the board no longer has (`prunedSettings`, `sentSettings`), so that what the
  admin did not touch never stops a save; what the admin typed is sent as it
  is. Nothing is sent until "Save"; what the server refuses is said above the
  buttons, by where it is, and the sheet stays open. A save answered once the
  sheet was made anew for another form leaves that one open.
  The sheet is the whole width of a phone, clear of its notch, home bar and
  keyboard, and scrolls inside while its title and buttons stay.
-->
<script lang="ts">
  import XIcon from '@lucide/svelte/icons/x';
  import { onDestroy, untrack } from 'svelte';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import SubmitButton from '$lib/components/submit-button/SubmitButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { pointerMember } from '$lib/logic/intake-form.ts';
  import type { Container } from '$lib/logic/wire.ts';
  import type { BoardForm, BoardFormSettings } from '$lib/state/board-form-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import * as Sheet from '$lib/ui/sheet/index.js';
  import { Switch } from '$lib/ui/switch/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import FormCardValuesEditor from './FormCardValuesEditor.svelte';
  import { formProblem } from './form-problems.ts';
  import FormQuestionsEditor from './FormQuestionsEditor.svelte';
  import { prunedSettings, sentSettings } from './form-settings.ts';

  interface Props {
    open: boolean;
    board: Container;
    /** The form changed; none for a new one. */
    form: BoardForm | undefined;
    /** Sends the settings; the sheet closes once they are taken. */
    onSave: (settings: BoardFormSettings) => Promise<void>;
  }

  let { open = $bindable(), board, form, onSave }: Props = $props();
  const uid = $props.id();

  function settingsOf(of: BoardForm | undefined): BoardFormSettings {
    return {
      title: of?.title ?? '',
      description: of?.description ?? '',
      enabled: of?.enabled ?? true,
      submitLabel: of?.submitLabel ?? '',
      thankYouMessage: of?.thankYouMessage ?? '',
      titleFieldLabel: of?.titleFieldLabel ?? '',
      fields: of?.fields.map((field) => ({ ...field })) ?? [],
      defaultProperties: { ...of?.defaultProperties },
      consentRequired: of?.consentRequired ?? false,
      consentText: of?.consentText ?? '',
      randomAssignment: of?.randomAssignment
        ? { ...of.randomAssignment, optionIds: [...of.randomAssignment.optionIds] }
        : undefined,
    };
  }

  // The sheet is made anew for each form it opens on: what it was given, less what the
  // board no longer has, is where it starts.
  let draft = $state(untrack(() => prunedSettings(settingsOf(form), board.cardProperties)));
  /** What the form sets unasked or draws, which no question may ask for. */
  const reserved = $derived(
    new Set([
      ...Object.keys(draft.defaultProperties),
      ...(draft.randomAssignment ? [draft.randomAssignment.propertyId] : []),
    ]),
  );
  let saving = $state(false);
  let failure = $state('');
  /** Whether this sheet is still there: `open` is the editor's, whichever sheet is in it. */
  let alive = true;
  onDestroy(() => {
    alive = false;
  });
  /** Consent is asked for and nothing says what is agreed to. */
  const consentMissing = $derived(draft.consentRequired && draft.consentText.trim() === '');

  /** Asks for consent, with the words a respondent would be shown where none are written. */
  function askConsent(on: boolean): void {
    draft.consentRequired = on;
    if (on && draft.consentText.trim() === '') draft.consentText = m.intake_consent_default();
  }

  /** What a member of the settings the server refused is called in the sheet. */
  function placeOf(pointer: string): string {
    const index = pointerMember(pointer, 'fields');
    if (index !== undefined) {
      const field = draft.fields[Number(index)];
      const property = board.cardProperties.find((one) => one.id === field?.propertyId);
      return field?.label || property?.name || m.boardform_questions();
    }
    const unasked = pointerMember(pointer, 'defaultProperties');
    if (unasked !== undefined) {
      return board.cardProperties.find((one) => one.id === unasked)?.name ?? m.boardform_defaults();
    }
    const named: Record<string, () => string> = {
      title: m.boardform_form_title,
      description: m.boardform_form_description,
      titleFieldLabel: m.boardform_title_label,
      submitLabel: m.boardform_submit_label,
      thankYouMessage: m.boardform_thanks,
      consentText: m.boardform_consent_text,
      randomAssignment: m.boardform_assign,
    };
    return named[pointer.split('/')[1] ?? '']?.() ?? '';
  }

  closeOnBack(
    () => open,
    () => {
      open = false;
    },
  );

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving || draft.title.trim() === '' || consentMissing) return;
    saving = true;
    failure = '';
    try {
      // What went from the board while the sheet was open goes too.
      const settings = sentSettings($state.snapshot(draft), board.cardProperties);
      await onSave({ ...settings, title: draft.title.trim() });
      if (alive) open = false;
    } catch (error) {
      failure = formProblem(error, placeOf);
    } finally {
      saving = false;
    }
  }
</script>

<Sheet.Root bind:open>
  <!-- Inline, so that its sizing adds nothing to the stylesheet every page loads. -->
  <Sheet.Content
    side="right"
    class="w-full gap-0 p-0 data-[side=right]:w-full data-[side=right]:sm:max-w-lg"
    style="height: calc(100dvh - var(--keyboard)); padding: var(--safe-top) var(--safe-right) max(0px, calc(var(--safe-bottom) - var(--keyboard))) var(--safe-left)"
    showCloseButton={false}
    data-testid="form-editor"
  >
    <Sheet.Header class="shrink-0 flex-row items-center gap-2 border-b py-2 pr-2 pl-4">
      <Sheet.Title class="min-w-0 flex-1 text-base font-semibold">
        {form ? m.boardform_editor_edit() : m.boardform_editor_new()}
      </Sheet.Title>
      <Sheet.Close>
        {#snippet child({ props }: { props: Record<string, unknown> })}
          <IconButton {...props} label={m.ui_close()}>
            <XIcon />
          </IconButton>
        {/snippet}
      </Sheet.Close>
    </Sheet.Header>
    <form id={`${uid}-form`} class="flex min-h-0 flex-1 flex-col" onsubmit={save}>
      <div class="grid min-h-0 flex-1 content-start gap-5 overflow-y-auto px-4 py-4">
        <label class="grid gap-1 text-sm">
          {m.boardform_form_title()}
          <Input
            class="roomy:min-h-touch"
            bind:value={draft.title}
            required
            maxlength={200}
            data-testid="form-editor-title"
          />
        </label>
        <label class="grid gap-1 text-sm">
          {m.boardform_form_description()}
          <Textarea bind:value={draft.description} maxlength={4000} class="min-h-16" />
        </label>
        <label class="grid gap-1 text-sm">
          {m.boardform_title_label()}
          <Input
            class="roomy:min-h-touch"
            bind:value={draft.titleFieldLabel}
            placeholder={m.intake_title_default()}
            maxlength={200}
          />
        </label>

        <FormQuestionsEditor
          bind:fields={draft.fields}
          properties={board.cardProperties}
          {reserved}
        />

        <FormCardValuesEditor
          bind:defaults={draft.defaultProperties}
          bind:assignment={draft.randomAssignment}
          properties={board.cardProperties}
          asked={new Set(draft.fields.map((field) => field.propertyId))}
        />

        <section class="grid gap-2">
          <label class="flex min-h-touch items-center justify-between gap-3 text-sm font-semibold">
            {m.boardform_consent()}
            <Switch
              bind:checked={() => draft.consentRequired, askConsent}
              data-testid="form-editor-consent"
            />
          </label>
          {#if draft.consentRequired}
            <label class="grid gap-1 text-sm">
              {m.boardform_consent_text()}
              <Textarea
                bind:value={draft.consentText}
                maxlength={4000}
                class="min-h-16"
                aria-invalid={consentMissing ? 'true' : undefined}
                aria-describedby={consentMissing ? `${uid}-consent-missing` : undefined}
                data-testid="form-editor-consent-text"
              />
            </label>
            {#if consentMissing}
              <p id={`${uid}-consent-missing`} class="text-sm text-destructive">
                {m.boardform_consent_text_needed()}
              </p>
            {/if}
          {/if}
        </section>

        <label class="grid gap-1 text-sm">
          {m.boardform_submit_label()}
          <Input
            class="roomy:min-h-touch"
            bind:value={draft.submitLabel}
            placeholder={m.intake_submit()}
            maxlength={200}
          />
        </label>
        <label class="grid gap-1 text-sm">
          {m.boardform_thanks()}
          <Textarea
            bind:value={draft.thankYouMessage}
            maxlength={4000}
            placeholder={m.intake_thanks()}
            class="min-h-16"
          />
        </label>
      </div>
      <div class="grid gap-2 border-t px-4 py-3">
        <p class="text-sm text-destructive empty:hidden" role="alert">{failure}</p>
        <div class="flex justify-end gap-2">
          <Button variant="outline" class="roomy:min-h-touch" onclick={() => (open = false)}>
            {m.boardform_cancel()}
          </Button>
          <SubmitButton
            working={saving}
            disabled={draft.title.trim() === '' || consentMissing}
            testId="form-editor-save"
          >
            {m.boardform_save()}
          </SubmitButton>
        </div>
      </div>
    </form>
  </Sheet.Content>
</Sheet.Root>
