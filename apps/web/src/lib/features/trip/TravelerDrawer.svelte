<!--
  Adding someone to the trip or changing them: a name, a role, and the days
  they are on it (`active_from`–`active_until`, both kept: the whole trip),
  which decide whom the shared expenses of a day are split among.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripTraveler } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';

  import TripDrawer from './TripDrawer.svelte';
  import { changedFields } from './trip-format.ts';

  interface Props {
    open: boolean;
    traveler: TripTraveler | undefined;
    edit: TripStore;
    returnFocus: () => HTMLElement | null | undefined;
  }

  let { open = $bindable(), traveler, edit, returnFocus }: Props = $props();

  const uid = $props.id();
  const start = untrack(() => traveler);
  let name = $state(start?.name ?? '');
  let role = $state(start?.role ?? '');
  let activeFrom = $state(start?.activeFrom ?? '');
  let activeUntil = $state(start?.activeUntil ?? '');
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
      role: role.trim(),
      activeFrom: activeFrom || null,
      activeUntil: activeUntil || null,
    };
    void run(() =>
      traveler
        ? edit.patch('travelers', traveler.id, changedFields(draft, start))
        : edit.add('travelers', draft),
    );
  }
</script>

<TripDrawer
  bind:open
  title={traveler ? m.trip_edit_traveler() : m.trip_add_traveler()}
  {returnFocus}
  testId="trip-traveler-drawer"
>
  <form id={`${uid}-form`} class="form" onsubmit={save}>
    <label class="field">
      <span>{m.trip_traveler_name()}</span><Input
        bind:value={name}
        required
        data-testid="trip-traveler-name"
      />
    </label>
    <label class="field"><span>{m.trip_traveler_role()}</span><Input bind:value={role} /></label>
    <div class="pair">
      <label class="field">
        <span>{m.trip_active_from()}</span>
        <Input type="date" bind:value={activeFrom} data-testid="trip-traveler-from" />
      </label>
      <label class="field">
        <span>{m.trip_active_until()}</span>
        <Input type="date" bind:value={activeUntil} data-testid="trip-traveler-until" />
      </label>
    </div>
    <p class="hint">{m.trip_active_hint()}</p>
    {#if failed}<p role="alert" class="failed">{m.trip_save_failed()}</p>{/if}
  </form>
  {#snippet footer()}
    {#if traveler}
      <Button
        variant="destructive"
        class="drawer-foot-start roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-traveler-delete"
        onclick={() => void run(() => edit.remove('travelers', traveler.id))}
      >
        {m.trip_delete()}
      </Button>
    {:else}
      <Button
        variant="outline"
        class="roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-traveler-cancel"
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
      data-testid="trip-traveler-save"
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
  .field > span,
  .hint {
    color: var(--muted-foreground);
  }
  .hint {
    font-size: var(--text-xs);
  }
  /* Two fields of a row share it, however wide the value of either (iOS's dates). */
  .pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 0.75rem;
    min-width: 0;
  }
  .failed {
    color: var(--destructive);
    font-size: var(--text-sm);
  }
</style>
