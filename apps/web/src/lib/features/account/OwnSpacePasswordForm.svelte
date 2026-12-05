<!--
  The password that opens the reader's own space, asked for under the account's
  handle: what `OwnSpaceLocked` shows in place of the space, and what a dialog
  asking for it holds (the hub of today, a session wall). A dialog names it with
  its own title (`title`), so it has one heading and keeps the window's name.

  The field takes the focus when nothing else has it: shown in place of the
  space, often right after the password was set from the notice, whose form is
  gone with it.
-->
<script lang="ts">
  import LockKeyholeIcon from '@lucide/svelte/icons/lock-keyhole';
  import { tick, type Snippet } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import { isBackendError } from '$lib/state/backend.ts';

  import { problemOf } from './problems.ts';

  interface Props {
    /** The handle of the account, whose password is asked for. */
    username: string;
    /** Gives the password, and opens the own space; a refusal rejects. */
    onConfirm: (password: string) => Promise<void>;
    /** The heading, drawn with the `id` the form is named by: a dialog's own title. */
    title?: Snippet<[string]> | undefined;
  }

  let { username, onConfirm, title }: Props = $props();

  const uid = $props.id();
  let password = $state('');
  let working = $state(false);
  let problem = $state('');
  let field = $state<HTMLInputElement | null>(null);

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (working) return;
    working = true;
    problem = '';
    try {
      // Given, the page opens the own space: the form stays as it is meanwhile.
      await onConfirm(password);
    } catch (error) {
      // Nobody signs in here: there is no name to have got wrong.
      const wrong = isBackendError(error) && error.reason === 'invalid_credentials';
      problem = wrong ? m.account_password_wrong() : problemOf(error);
      // The button was out of use, and the focus with it: back to the field, to try again.
      working = false;
      await tick();
      field?.focus();
    }
  }

  /** Takes the focus when the form comes in place of what had it. */
  function focusIfLost(field: HTMLElement): void {
    queueMicrotask(() => {
      const active = document.activeElement;
      if (active === null || active === document.body) field.focus();
    });
  }
</script>

<form
  class="grid w-full max-w-sm gap-3"
  aria-labelledby="{uid}-title"
  onsubmit={(event) => void submit(event)}
>
  <div class="grid justify-items-center gap-2 text-center">
    <LockKeyholeIcon class="size-8 text-muted-foreground" aria-hidden="true" />
    {#if title}
      {@render title(`${uid}-title`)}
    {:else}
      <h2 id="{uid}-title" class="text-lg font-medium">{m.own_space_locked_title()}</h2>
    {/if}
    <p class="text-sm text-muted-foreground">{m.own_space_locked_text()}</p>
  </div>
  <p class="text-sm" data-testid="own-space-locked-user">
    {m.own_space_locked_as({ username })}
  </p>
  <Label for="{uid}-password">{m.account_password()}</Label>
  <Input
    bind:ref={field}
    {@attach focusIfLost}
    id="{uid}-password"
    type="password"
    bind:value={password}
    autocomplete="current-password"
    required
    aria-invalid={problem ? 'true' : undefined}
    aria-describedby="{uid}-problem"
    data-testid="own-space-locked-password"
    class="roomy:h-touch roomy:text-base"
  />
  <!-- In the page from the start: a live region that appears with its words is often not read. -->
  <p
    id="{uid}-problem"
    class="text-sm text-destructive empty:hidden"
    role="alert"
    data-testid="own-space-locked-problem"
  >
    {problem}
  </p>
  <Button type="submit" class="roomy:min-h-touch" disabled={working}>
    {working ? m.account_working() : m.own_space_locked_open()}
  </Button>
</form>
