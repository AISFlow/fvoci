<!--
  The address of the sign-in page that offers the people of an organization its
  single sign-on (`/login?org=…`), to be given to them, and a button that copies it.
  What copying came to is told beside it.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  interface Props {
    /** The whole address, with its origin. */
    address: string;
    /** Ties the label to the field. */
    id: string;
  }

  let { address, id }: Props = $props();

  /** What the last copy came to: said once, until the next. */
  let outcome = $state<'copied' | 'failed' | undefined>(undefined);

  async function copy(): Promise<void> {
    try {
      await navigator.clipboard.writeText(address);
      outcome = 'copied';
    } catch {
      outcome = 'failed';
    }
  }
</script>

<div class="grid min-w-0 gap-1.5" data-testid="sso-login-address">
  <Label for={id}>{m.org_sso_login_address()}</Label>
  <Input {id} readonly value={address} data-testid="sso-login-url" />
  <Button
    class="justify-self-start"
    size="sm"
    variant="outline"
    onclick={() => void copy()}
    data-testid="sso-login-copy"
  >
    {m.org_sso_login_copy()}
  </Button>
  <p class="text-xs text-muted-foreground">{m.org_sso_login_hint()}</p>
  <!-- In the page from the start: a live region that appears with its words is often not read. -->
  <p
    role="status"
    class="text-xs empty:hidden {outcome === 'failed'
      ? 'text-destructive'
      : 'text-muted-foreground'}"
  >
    {outcome === 'copied'
      ? m.org_sso_login_copied()
      : outcome === 'failed'
        ? m.org_sso_login_copy_failed()
        : ''}
  </p>
</div>
