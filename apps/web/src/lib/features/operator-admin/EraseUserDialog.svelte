<!--
  Irreversible immediate-erasure confirmation dialog requiring exact username re-entry.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { provideDialogFocus } from '$lib/layout/dialog-focus.svelte.ts';
  import type { OperatorUserSummary } from '$lib/state/backend.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  interface Props {
    open: boolean;
    user: OperatorUserSummary;
    reason: string;
    working: boolean;
    problem?: string;
    onConfirm: () => Promise<void>;
  }

  let { open = $bindable(), user, reason, working, problem = '', onConfirm }: Props = $props();

  const uid = $props.id();
  const emptyFor = (_key: string): string => '';
  const resetKey = $derived(`${open ? '1' : '0'}\u0000${user.id}`);
  let typed = $derived(emptyFor(resetKey));
  let content = $state<HTMLElement | null>(null);

  const matches = $derived(typed.trim() === user.username);

  function closeDialog(): void {
    if (working) return;
    typed = '';
    open = false;
  }

  closeOnBack(() => open, closeDialog);
  const dialogFocus = provideDialogFocus(() => open);
  $effect(() => {
    dialogFocus.bindSurface(content);
  });

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!matches || working) return;
    await onConfirm();
  }
</script>

<Dialog.Root
  bind:open
  onOpenChange={(now: boolean) => {
    if (!now) typed = '';
  }}
>
  <Dialog.Content
    bind:ref={content}
    data-testid="operator-erase-dialog"
    class="w-[min(28rem,calc(100%-2rem))] max-w-none sm:max-w-none"
    onCloseAutoFocus={(event: Event) => {
      dialogFocus.restore(event, content);
    }}
  >
    <Dialog.Header>
      <Dialog.Title>{m.operator_erase_title({ username: user.username })}</Dialog.Title>
      <Dialog.Description>{m.operator_erase_description()}</Dialog.Description>
    </Dialog.Header>

    <div class="grid gap-1 rounded-md border border-destructive/40 bg-destructive/5 p-3 text-xs">
      <p class="font-medium text-foreground">
        {user.displayName} (@{user.username}) · {user.email}
      </p>
      <p class="text-muted-foreground">{m.operator_erase_reason_preview({ reason })}</p>
    </div>

    <form class="grid gap-3" onsubmit={(event) => void submit(event)}>
      <div class="grid gap-1.5">
        <Label for="{uid}-username">
          {m.operator_erase_type_username({ username: user.username })}
        </Label>
        <Input
          id="{uid}-username"
          bind:value={typed}
          autocomplete="off"
          autocapitalize="none"
          spellcheck={false}
          required
          aria-invalid={problem ? 'true' : undefined}
          aria-describedby={problem ? `${uid}-problem` : undefined}
          data-testid="operator-erase-username-input"
          class="roomy:h-touch roomy:text-base"
        />
      </div>
      {#if problem}
        <p
          id="{uid}-problem"
          class="text-sm text-destructive"
          role="alert"
          data-testid="operator-erase-problem"
        >
          {problem}
        </p>
      {/if}
      <Dialog.Footer>
        <Button
          type="button"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={working}
          data-testid="operator-erase-cancel"
          onclick={closeDialog}
        >
          {m.operator_cancel()}
        </Button>
        <Button
          type="submit"
          variant="destructive"
          class="roomy:min-h-touch"
          disabled={!matches || working}
          data-testid="operator-erase-confirm"
        >
          {working ? m.operator_working() : m.operator_erase_confirm()}
        </Button>
      </Dialog.Footer>
    </form>
  </Dialog.Content>
</Dialog.Root>
