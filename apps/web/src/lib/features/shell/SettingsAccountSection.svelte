<!--
  Account group inside the settings dialog (`SettingsDialog.svelte`):
  profile name fields, password change, app-provided account settings snippet
  (linked sign-ins, API tokens, privacy export, deletion), administrator link
  (`/admin`, gated on `me.isAdmin === true`), and sign-out.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { userDisplayName } from '$lib/logic/users.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  import NameFields from './NameFields.svelte';
  import PasswordChange from './PasswordChange.svelte';

  interface Props {
    workspace: Workspace;
    onChangePassword?: ((oldPassword: string, newPassword: string) => Promise<void>) | undefined;
    account?: Snippet | undefined;
    adminHref?: string | undefined;
    onOpenOperatorAdmin?: (() => void) | undefined;
    onSignOut?: (() => void) | undefined;
    onClose: () => void;
  }

  let {
    workspace,
    onChangePassword,
    account,
    adminHref,
    onOpenOperatorAdmin,
    onSignOut,
    onClose,
  }: Props = $props();

  const uid = $props.id();
</script>

<section class="grid gap-5 border-t pt-4" aria-labelledby="{uid}-account">
  <h3
    id="{uid}-account"
    class="text-xs font-semibold tracking-wide text-muted-foreground uppercase"
  >
    {m.shell_settings_group_account()}
  </h3>
  {#if workspace.me}
    <div class="border-t pt-4">
      <NameFields {workspace} />
    </div>
  {/if}

  {#if onChangePassword}
    <PasswordChange
      onChange={onChangePassword}
      username={workspace.me?.username}
      email={workspace.me?.email}
    />
  {/if}

  {@render account?.()}

  {#if workspace.me?.isAdmin === true && adminHref}
    <div class="flex min-h-8 items-center gap-3 border-t pt-4 roomy:min-h-touch">
      <a
        href={adminHref}
        data-testid="settings-operator-admin"
        class="font-medium underline underline-offset-4 hover:text-foreground roomy:py-2"
        onclick={(event: MouseEvent) => {
          if (
            !onOpenOperatorAdmin ||
            event.button !== 0 ||
            event.metaKey ||
            event.ctrlKey ||
            event.shiftKey ||
            event.altKey
          ) {
            return;
          }
          event.preventDefault();
          onOpenOperatorAdmin();
          onClose();
        }}
      >
        {m.shell_operator_admin()}
      </a>
    </div>
  {/if}

  {#if onSignOut}
    <div class="flex min-h-8 items-center gap-3 border-t pt-4 roomy:min-h-touch">
      <span class="min-w-0 flex-1 truncate text-muted-foreground" data-testid="signed-in-as">
        {m.account_signed_in_as({
          // The reader is not always among the people read of where they
          // are (somebody new there, before they are on a board).
          name: workspace.me ? userDisplayName(workspace.me) : '',
        })}
      </span>
      <Button variant="outline" class="roomy:min-h-touch" onclick={onSignOut}>
        {m.account_sign_out()}
      </Button>
    </div>
  {/if}
</section>
