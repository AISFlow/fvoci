<!--
  The address of the sign-in page that offers the people of an organization its
  single sign-on (`/login?org=…`), to be given to them, and a button that copies it
  (`CopyButton`, which says it was copied); a copy the browser refused is told
  under it.
-->
<script lang="ts">
  import CopyButton from '$lib/components/copy-button/CopyButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  interface Props {
    /** The whole address, with its origin. */
    address: string;
    /** Ties the label to the field. */
    id: string;
  }

  let { address, id }: Props = $props();

  /** The last copy was refused by the browser: said until the next goes through. */
  let failed = $state(false);
</script>

<div class="grid min-w-0 gap-1.5" data-testid="sso-login-address">
  <Label for={id}>{m.org_sso_login_address()}</Label>
  <Input {id} readonly value={address} data-testid="sso-login-url" />
  <CopyButton
    class="justify-self-start"
    size="sm"
    text={address}
    label={m.org_sso_login_copy()}
    testId="sso-login-copy"
    onCopied={() => {
      failed = false;
    }}
    onFailed={() => {
      failed = true;
    }}
  />
  <p class="text-xs text-muted-foreground">{m.org_sso_login_hint()}</p>
  <!-- In the page from the start: a live region that appears with its words is often not read. -->
  <p role="alert" class="text-xs text-destructive empty:hidden">
    {failed ? m.org_sso_login_copy_failed() : ''}
  </p>
</div>
