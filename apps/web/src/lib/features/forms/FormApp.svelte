<!--
  The page of an intake form's address (`/forms/<token>`), for whoever holds
  it, signed in or not: the form's title and description over the form
  (`IntakeForm`). An address that takes no cards (never was, turned off, given
  a new token, or of an organization whose public links are off) says only
  that it is not there: the server answers all of them alike. A form that could
  not be read for another reason offers to try again: in place of the form, or,
  when the form was shown and is read again (it changed), above it, with what
  was typed into it kept. A reading asked for again stops the one before it:
  only the last one's answer is shown. The page is narrow and scrolls as a
  whole; nothing in it is wider than a phone.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';
  import type { FormSubmission, PublicForm, PublicForms } from '$lib/state/board-form-types.ts';
  import { isBackendError } from '$lib/state/backend.ts';
  import { Button } from '$lib/ui/button/index.js';

  import IntakeForm from './IntakeForm.svelte';

  interface Props {
    /** The calls of a form's address, fetched with the page. */
    forms: Promise<PublicForms>;
    token: string;
  }

  let { forms, token }: Props = $props();

  /** The form, once read. */
  let form = $state.raw<PublicForm>();
  /** Why it was not: the address takes no cards, or the reading failed. */
  let failed = $state<'missing' | 'failed'>();
  nameWindow(() => [form?.title || m.app_name()]);

  /** The reading under way; a later one stops it. */
  let reading: AbortController | undefined;

  /** Reads the form; the form read, once it is the one shown, else nothing. */
  async function read(): Promise<PublicForm | undefined> {
    reading?.abort();
    const mine = new AbortController();
    reading = mine;
    failed = undefined;
    try {
      const read = await (await forms).read(token, mine.signal);
      if (reading !== mine) return undefined;
      form = read;
      return read;
    } catch (error) {
      if (reading !== mine) return undefined;
      const missing = isBackendError(error) && error.status === 404;
      // A form that is gone is not shown; one that could not be read again stays.
      if (missing) form = undefined;
      failed = missing ? 'missing' : 'failed';
      return undefined;
    }
  }
  void read();
</script>

{#snippet retry()}
  <Button variant="outline" class="min-h-touch justify-self-start" onclick={() => void read()}>
    {m.intake_retry()}
  </Button>
{/snippet}

<main class="min-h-dvh overflow-x-hidden px-4 py-8 sm:py-12">
  <div class="mx-auto grid w-full max-w-xl gap-6" data-testid="intake-page">
    {#if form}
      {@const shown = form}
      <header class="grid gap-2">
        <h1 class="text-2xl font-semibold tracking-tight break-words">{shown.title}</h1>
        {#if shown.description}
          <p class="text-base break-words whitespace-pre-line text-muted-foreground">
            {shown.description}
          </p>
        {/if}
      </header>
      {#if failed === 'failed'}
        <div class="grid gap-2 rounded-lg border p-3" data-testid="intake-reread-failed">
          <p class="text-sm text-destructive" role="alert">{m.intake_reload_failed()}</p>
          {@render retry()}
        </div>
      {/if}
      <IntakeForm
        form={shown}
        send={async (submission: FormSubmission) => (await forms).submit(token, submission)}
        onChanged={read}
      />
    {:else if failed === 'missing'}
      <div class="grid gap-2" data-testid="intake-missing">
        <h1 class="text-xl font-semibold">{m.intake_missing_title()}</h1>
        <p class="text-muted-foreground">{m.intake_missing()}</p>
      </div>
    {:else if failed === 'failed'}
      <div class="grid gap-3">
        <p role="alert">{m.intake_load_failed()}</p>
        {@render retry()}
      </div>
    {:else}
      <p class="text-muted-foreground" role="status">{m.intake_loading()}</p>
    {/if}
    <p class="text-center text-xs text-muted-foreground" translate="no">{m.app_name()}</p>
  </div>
</main>
