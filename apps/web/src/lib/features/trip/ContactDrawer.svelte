<!--
  Adding someone to call in an emergency, or changing them: a name, who they
  are (the lodging, the rental office, the embassy), a phone number, and
  whether their details still have to be found (`입력 필요`).
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripContact } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';

  import TripDrawer from './TripDrawer.svelte';
  import { changedFields } from './trip-format.ts';

  interface Props {
    open: boolean;
    contact: TripContact | undefined;
    edit: TripStore;
    returnFocus: () => HTMLElement | null | undefined;
  }

  let { open = $bindable(), contact, edit, returnFocus }: Props = $props();

  const uid = $props.id();
  const start = untrack(() => contact);
  let name = $state(start?.name ?? '');
  let roleOrLabel = $state(start?.roleOrLabel ?? '');
  let phone = $state(start?.phone ?? '');
  let email = $state(start?.email ?? '');
  let address = $state(start?.address ?? '');
  let notes = $state(start?.notes ?? '');
  let needsInput = $state(start?.needsInput ?? false);
  let saving = $state(false);
  let failed = $state(false);

  async function run(work: () => Promise<unknown>): Promise<void> {
    saving = true;
    failed = false;
    try {
      await work();
      open = false;
    } catch {
      failed = true;
    } finally {
      saving = false;
    }
  }

  function save(event: SubmitEvent): void {
    event.preventDefault();
    if (!name.trim()) return;
    const draft = {
      name: name.trim(),
      roleOrLabel,
      phone: phone.trim(),
      email,
      address,
      notes,
      needsInput,
    };
    void run(() =>
      contact
        ? edit.patch('contacts', contact.id, changedFields(draft, start))
        : edit.add('contacts', draft),
    );
  }
</script>

<TripDrawer
  bind:open
  title={contact ? m.trip_edit_contact() : m.trip_add_contact()}
  {returnFocus}
  testId="trip-contact-drawer"
>
  <form id={`${uid}-form`} class="form" onsubmit={save}>
    <label class="field">
      <span>{m.trip_traveler_name()}</span><Input
        bind:value={name}
        required
        data-testid="trip-contact-name"
      />
    </label>
    <label class="field">
      <span>{m.trip_contact_role()}</span><Input bind:value={roleOrLabel} />
    </label>
    <label class="field">
      <span>{m.trip_phone()}</span>
      <Input type="tel" inputmode="tel" bind:value={phone} data-testid="trip-contact-phone" />
    </label>
    <label class="field">
      <span>{m.trip_email()}</span><Input type="email" bind:value={email} />
    </label>
    <label class="field"><span>{m.trip_address()}</span><Input bind:value={address} /></label>
    <label class="field"><span>{m.trip_note()}</span><Input bind:value={notes} /></label>
    <label class="check">
      <input type="checkbox" bind:checked={needsInput} />{m.trip_needs_input()}
    </label>
    {#if failed}<p role="alert" class="failed">{m.trip_save_failed()}</p>{/if}
  </form>
  {#snippet footer()}
    {#if contact}
      <Button
        variant="destructive"
        class="drawer-foot-start roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-contact-delete"
        onclick={() => void run(() => edit.remove('contacts', contact.id))}
      >
        {m.trip_delete()}
      </Button>
    {:else}
      <Button
        variant="outline"
        class="roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-contact-cancel"
        onclick={() => (open = false)}
      >
        {m.shared_cancel()}
      </Button>
    {/if}
    <Button
      type="submit"
      form={`${uid}-form`}
      class="min-w-20 roomy:min-h-touch"
      disabled={saving}
      data-testid="trip-contact-save"
    >
      {m.trip_save()}
    </Button>
  {/snippet}
</TripDrawer>

<style>
  .form {
    display: grid;
    gap: 0.875rem;
    min-width: 0;
  }
  .field {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
    font-size: var(--text-sm);
  }
  .field > span {
    color: var(--muted-foreground);
  }
  .check {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    min-height: 2.75rem;
    font-size: var(--text-sm);
  }
  .failed {
    color: var(--destructive);
    font-size: var(--text-sm);
  }
</style>
