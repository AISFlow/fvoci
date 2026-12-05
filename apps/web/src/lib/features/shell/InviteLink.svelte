<!--
  The link of an invitation that was just made, to be copied and sent: the one
  time it is shown, as the server keeps no token it could show again. Until it
  is copied or mailed, the dialog it is in asks before it closes
  (`holdClose`). What is said under it (for whom, and until when) stays when
  it is copied.
-->
<script lang="ts">
  import InviteEmail from './InviteEmail.svelte';
  import type { InvitationMail } from '$lib/state/people-types.ts';

  import { holdClose } from '$lib/components/close-guard/close-guard.svelte.ts';
  import CopyButton from '$lib/components/copy-button/CopyButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Input } from '$lib/ui/input/index.js';

  interface Props {
    /** The whole address of the link. */
    link: string;
    /** What the link is, for whoever cannot see the field. */
    label: string;
    /** What is said under the field: for whom the link is, and for how long. */
    note: string;
    testId: string;
    delivery?: {
      mail: InvitationMail;
      workspaceId: string;
      token: string;
      language: string;
      hint: string;
    };
  }

  let { link, label, note, testId, delivery }: Props = $props();

  /** It was copied or mailed once: it is not lost with the dialog. */
  let delivered = false;
  holdClose(() => (delivered ? undefined : 'secret'));
</script>

<div class="grid gap-1.5">
  <div class="flex items-center gap-2">
    <Input
      readonly
      value={link}
      aria-label={label}
      class="min-w-0 flex-1 roomy:h-touch"
      data-testid={testId}
      onfocus={(event: FocusEvent) => {
        (event.currentTarget as HTMLInputElement).select();
      }}
    />
    <!-- Where nothing may write the clipboard, the field can still be selected. -->
    <CopyButton
      iconOnly
      variant="ghost"
      text={link}
      label={m['ShareBoard.copyLink']()}
      testId="{testId}-copy"
      onCopied={() => {
        delivered = true;
      }}
    />
  </div>
  <p class="text-xs text-muted-foreground">{note}</p>
</div>

{#if delivery}
  <InviteEmail
    {...delivery}
    onSent={() => {
      delivered = true;
    }}
  />
{/if}
