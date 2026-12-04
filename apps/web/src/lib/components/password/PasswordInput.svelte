<!--
  Password input paired with an accessible show/hide toggle button.
  Grows to the 44px touch target (`--spacing-touch`) in roomy density while
  keeping zero horizontal overflow on 390px viewports.

  While Caps Lock is on, a line under the field says so: read from the keys
  pressed in it (`getModifierState`), for a browser tells it no other way, and
  forgotten when the field loses the focus. The line is in the page from the
  start, empty, so that what it says is announced.
-->
<script lang="ts">
  import EyeIcon from '@lucide/svelte/icons/eye';
  import EyeOffIcon from '@lucide/svelte/icons/eye-off';
  import TriangleAlertIcon from '@lucide/svelte/icons/triangle-alert';
  import type { HTMLInputAttributes } from 'svelte/elements';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';

  interface Props {
    id: string;
    value: string;
    ref?: HTMLInputElement | null;
    name?: string | undefined;
    autocomplete?: HTMLInputAttributes['autocomplete'];
    required?: boolean | undefined;
    ariaRequired?: 'true' | undefined;
    disabled?: boolean | undefined;
    ariaInvalid?: 'true' | undefined;
    ariaDescribedby?: string | undefined;
    dataTestid?: string | undefined;
    toggleTestid?: string | undefined;
    oninput?: ((event: Event) => void) | undefined;
    onblur?: ((event: FocusEvent) => void) | undefined;
    class?: string | undefined;
  }

  let {
    id,
    value = $bindable(),
    ref = $bindable(null),
    name,
    autocomplete,
    required,
    ariaRequired,
    disabled,
    ariaInvalid,
    ariaDescribedby,
    dataTestid,
    toggleTestid,
    oninput,
    onblur,
    class: className,
  }: Props = $props();

  let revealed = $state(false);
  const toggleLabel = $derived(revealed ? m.account_password_hide() : m.account_password_show());

  /** Caps Lock was on at the last key pressed in the field. */
  let capsLock = $state(false);
  const capsId = $derived(`${id}-caps-lock`);
  const describedBy = $derived(
    [ariaDescribedby, capsLock ? capsId : undefined].filter(Boolean).join(' ') || undefined,
  );

  /**
   * Read at every key: it may be turned off or on while the field has the
   * focus. A browser's autofill sends a bare `keydown` with no modifiers to
   * read: that says nothing, and the warning goes.
   */
  function readCapsLock(event: Event): void {
    capsLock = event instanceof KeyboardEvent && event.getModifierState('CapsLock');
  }

  export function hide(): void {
    revealed = false;
  }
</script>

<div class="relative flex min-w-0 items-center">
  <Input
    bind:ref
    {id}
    {name}
    type={revealed ? 'text' : 'password'}
    bind:value
    {autocomplete}
    {required}
    aria-required={ariaRequired}
    {disabled}
    spellcheck={false}
    autocapitalize="none"
    autocorrect="off"
    aria-invalid={ariaInvalid}
    aria-describedby={describedBy}
    data-testid={dataTestid}
    {oninput}
    onkeydown={readCapsLock}
    onkeyup={readCapsLock}
    onblur={(event: FocusEvent) => {
      capsLock = false;
      onblur?.(event);
    }}
    class={['pr-9 roomy:h-touch roomy:pr-11 roomy:text-base', className]}
  />
  <Button
    type="button"
    variant="ghost"
    size="icon"
    {disabled}
    aria-label={m.account_password_show()}
    title={toggleLabel}
    aria-pressed={revealed}
    data-testid={toggleTestid ?? `${id}-toggle`}
    class="absolute inset-y-0 right-0 size-8 text-muted-foreground hover:text-foreground roomy:size-touch"
    onclick={() => {
      revealed = !revealed;
    }}
  >
    {#if revealed}
      <EyeOffIcon class="size-4" aria-hidden="true" />
    {:else}
      <EyeIcon class="size-4" aria-hidden="true" />
    {/if}
  </Button>
</div>
<p
  id={capsId}
  class="flex items-center gap-1 text-xs font-medium text-foreground empty:hidden"
  role="status"
  data-testid="{id}-caps-lock"
>
  {#if capsLock}
    <TriangleAlertIcon class="size-3.5 shrink-0" aria-hidden="true" />
    {m.account_caps_lock_on()}
  {/if}
</p>
