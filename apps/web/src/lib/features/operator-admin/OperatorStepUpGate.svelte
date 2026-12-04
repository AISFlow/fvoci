<!--
  Step-up password confirmation gate for `/admin` (`403 password_confirmation_required`).
  Supports an inline gate on initial load and a modal dialog if the 15-minute step-up
  window expires mid-session.
-->
<script lang="ts">
  import LockKeyholeIcon from '@lucide/svelte/icons/lock-keyhole';
  import { tick } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { provideDialogFocus } from '$lib/layout/dialog-focus.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import { operatorErrorMessage } from './operator-export.ts';

  interface Props {
    mode: 'inline' | 'modal';
    open?: boolean;
    username: string;
    hasPassword?: boolean | undefined;
    onConfirm: (password: string) => Promise<void>;
  }

  let { mode, open = $bindable(false), username, hasPassword, onConfirm }: Props = $props();

  const uid = $props.id();
  let confirming = $state(false);
  let field = $state<HTMLInputElement | null>(null);
  let content = $state<HTMLElement | null>(null);

  const emptyFor = (_key: boolean): string => '';
  const modalOpen = $derived(mode === 'modal' && open);
  const resetKey = $derived(mode === 'modal' ? modalOpen : true);
  let password = $derived(emptyFor(resetKey));
  let problem = $derived(emptyFor(resetKey));
  const shownProblem = $derived(
    problem || (hasPassword === false ? m.operator_err_password_not_set() : ''),
  );

  function clearFields(): void {
    password = '';
    problem = '';
  }

  closeOnBack(
    () => modalOpen,
    () => {
      clearFields();
      open = false;
    },
  );
  const dialogFocus = provideDialogFocus(() => modalOpen);
  $effect(() => {
    dialogFocus.bindSurface(content);
  });

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (confirming) return;
    confirming = true;
    problem = '';
    const entered = password;
    try {
      await onConfirm(entered);
      clearFields();
    } catch (error) {
      if (mode === 'inline' || modalOpen) {
        problem = operatorErrorMessage(error, { confirmingPassword: true, hasPassword });
        await tick();
        if (mode === 'inline' || modalOpen) field?.focus();
      }
    } finally {
      confirming = false;
    }
  }

  function focusField(node: HTMLElement): void {
    queueMicrotask(() => {
      const active = document.activeElement;
      if (active === null || active === document.body) node.focus();
    });
  }
</script>

{#snippet formBody()}
  <form
    class="grid gap-3"
    aria-labelledby="{uid}-title"
    data-testid="operator-step-up-form"
    onsubmit={(event) => void submit(event)}
  >
    <p class="text-sm text-muted-foreground" data-testid="operator-step-up-user">
      {m.operator_step_up_as({ username })}
    </p>
    <div class="grid gap-1.5">
      <Label for="{uid}-password">{m.operator_step_up_password()}</Label>
      <Input
        bind:ref={field}
        {@attach focusField}
        id="{uid}-password"
        type="password"
        bind:value={password}
        autocomplete="current-password"
        required
        aria-invalid={shownProblem ? 'true' : undefined}
        aria-describedby="{uid}-problem"
        data-testid="operator-step-up-password"
        class="roomy:h-touch roomy:text-base"
      />
    </div>
    <p
      id="{uid}-problem"
      class="text-sm text-destructive empty:hidden"
      role="alert"
      data-testid="operator-step-up-problem"
    >
      {shownProblem}
    </p>
    <Button
      type="submit"
      class="roomy:min-h-touch"
      disabled={confirming}
      data-testid="operator-step-up-submit"
    >
      {confirming ? m.operator_working() : m.operator_step_up_submit()}
    </Button>
  </form>
{/snippet}

{#if mode === 'inline'}
  <section
    class="mx-auto grid w-full max-w-sm gap-4 rounded-lg border bg-card p-6"
    data-testid="operator-step-up-inline"
  >
    <div class="grid justify-items-center gap-2 text-center">
      <LockKeyholeIcon class="size-7 text-muted-foreground" aria-hidden="true" />
      <h2 id="{uid}-title" class="text-lg font-semibold">{m.operator_step_up_title()}</h2>
      <p class="text-sm text-muted-foreground">{m.operator_step_up_description()}</p>
    </div>
    {@render formBody()}
  </section>
{:else}
  <Dialog.Root
    bind:open
    onOpenChange={(now: boolean) => {
      if (!now) clearFields();
    }}
  >
    <Dialog.Content
      bind:ref={content}
      data-testid="operator-step-up-dialog"
      class="w-[min(26rem,calc(100%-2rem))] max-w-none sm:max-w-none"
      onCloseAutoFocus={(event: Event) => {
        dialogFocus.restore(event, content);
      }}
    >
      <Dialog.Header>
        <Dialog.Title id="{uid}-title">{m.operator_step_up_title()}</Dialog.Title>
        <Dialog.Description>{m.operator_step_up_description()}</Dialog.Description>
      </Dialog.Header>
      {@render formBody()}
    </Dialog.Content>
  </Dialog.Root>
{/if}
