<!--
  What the reader's own space shows to a session made through a provider once
  the account has a password: that it opens to the password, and the password
  asked for here, under the account's handle (`OwnSpacePasswordForm`). Given
  (`onConfirm`), the own space opens where it is: the reader stays signed in as
  they were, and what their single sign-on opens stays open.

  Shown in place of the space, it names the window. A dialog that asks for the
  password holds the form alone, under its own title, and leaves the window's
  name as it is.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';

  import OwnSpacePasswordForm from './OwnSpacePasswordForm.svelte';

  interface Props {
    /** The handle of the account, whose password is asked for. */
    username: string;
    /** Gives the password, and opens the own space; a refusal rejects. */
    onConfirm: (password: string) => Promise<void>;
  }

  let { username, onConfirm }: Props = $props();
  nameWindow(() => [m.own_space_locked_title()]);
</script>

<div class="grid h-full place-items-center p-6" data-testid="own-space-locked">
  <OwnSpacePasswordForm {username} {onConfirm} />
</div>
