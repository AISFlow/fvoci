<!--
  Before leaving: what to do (with the usual tasks of a trip abroad in one
  press: a passport valid six months, ESTA or a visa, an international
  driving permit, an eSIM, travel insurance, medicines), what to pack, shared
  or one's own, by kind with how much is packed, and whom to call, each a
  press away (`tel:`), with a one-page sheet for the car.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { telUrl } from '$lib/logic/trip-links.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripContact, TripPackingScope } from '$lib/state/trip-types.ts';
  import { Input } from '$lib/ui/input/index.js';

  import ContactDrawer from './ContactDrawer.svelte';
  import type { TripShown } from './trip-format.ts';

  interface Props {
    trip: TripShown;
    edit?: TripStore | undefined;
  }

  let { trip, edit }: Props = $props();

  const PRESETS: readonly (() => string)[] = [
    m.trip_preset_passport,
    m.trip_preset_visa,
    m.trip_preset_permit,
    m.trip_preset_esim,
    m.trip_preset_insurance,
    m.trip_preset_medicine,
  ];

  let scope = $state<TripPackingScope>('shared');
  let category = $state<string>();
  let newTask = $state('');
  let newItem = $state('');
  let newCategory = $state('');
  let contactDrawer = $state<{ open: boolean; contact: TripContact | undefined; key: number }>({
    open: false,
    contact: undefined,
    key: 0,
  });
  let opener: HTMLElement | null = null;

  const canEdit = $derived(edit?.canEdit ?? false);
  const scoped = $derived(trip.packingItems.filter((item) => item.scope === scope));
  const categories = $derived(
    [...new Set(scoped.map((item) => item.category).filter(Boolean))].sort(),
  );
  const items = $derived(category ? scoped.filter((item) => item.category === category) : scoped);
  const packed = $derived(scoped.filter((item) => item.packed).length);
  const missingPresets = $derived(
    PRESETS.map((title) => title()).filter(
      (title) => !trip.tasks.some((task) => task.title === title),
    ),
  );
  const nameOf = (id: string | null | undefined): string | undefined =>
    trip.travelers.find((one) => one.id === id)?.name;

  function addPresets(): void {
    if (!edit) return;
    const store = edit;
    void (async () => {
      for (const title of missingPresets) await store.add('tasks', { title, category: 'preset' });
    })().catch(() => undefined);
  }

  function addTask(event: SubmitEvent): void {
    event.preventDefault();
    const title = newTask.trim();
    if (!edit || !title) return;
    newTask = '';
    // Refused, what was typed comes back (unless something else is typed meanwhile).
    void edit.add('tasks', { title }).catch(() => {
      newTask ||= title;
    });
  }

  function addItem(event: SubmitEvent): void {
    event.preventDefault();
    const title = newItem.trim();
    if (!edit || !title) return;
    newItem = '';
    void edit
      .add('packing', { title, scope, category: newCategory.trim() || (category ?? '') })
      .catch(() => {
        newItem ||= title;
      });
  }

  function openContact(contact: TripContact | undefined, from: HTMLElement): void {
    opener = from;
    contactDrawer = { open: true, contact, key: contactDrawer.key + 1 };
  }
</script>

<div class="prep" data-testid="trip-prep">
  <section class="block" aria-labelledby="tasks-title">
    <div class="block-head">
      <h2 id="tasks-title" class="block-title">{m.trip_tasks()}</h2>
      {#if canEdit && missingPresets.length > 0}
        <button type="button" class="pill" data-testid="trip-presets" onclick={addPresets}>
          + {m.trip_add_presets()}
        </button>
      {/if}
    </div>
    <ul class="checks">
      {#each trip.tasks as task (task.id)}
        <li>
          <label class="check" data-testid="trip-task">
            <input
              type="checkbox"
              checked={task.done}
              disabled={!canEdit}
              onchange={(event) =>
                void edit
                  ?.patch('tasks', task.id, { done: event.currentTarget.checked })
                  .catch(() => undefined)}
            />
            <span class={['check-title', task.done && 'check-done']}>{task.title}</span>
            {#if task.dueDate}<span class="muted">~{task.dueDate}</span>{/if}
          </label>
        </li>
      {/each}
    </ul>
    {#if canEdit}
      <form class="add" onsubmit={addTask}>
        <Input
          bind:value={newTask}
          placeholder={m.trip_new_task()}
          aria-label={m.trip_new_task()}
          data-testid="trip-new-task"
        />
      </form>
    {/if}
  </section>

  <section class="block" aria-labelledby="packing-title">
    <h2 id="packing-title" class="block-title">{m.trip_packing()}</h2>
    <div class="chips" role="toolbar" aria-label={m.trip_packing_scope()}>
      {#each [['shared', m.trip_packing_shared()], ['personal', m.trip_packing_personal()]] as const as [id, label] (id)}
        <button
          type="button"
          class="pill"
          aria-pressed={scope === id}
          data-testid={`trip-packing-${id}`}
          onclick={() => {
            scope = id;
            category = undefined;
          }}
        >
          {label}
        </button>
      {/each}
    </div>
    {#if categories.length > 0}
      <div class="chips" role="toolbar" aria-label={m.trip_category()}>
        <button
          type="button"
          class="pill pill-small"
          aria-pressed={category === undefined}
          onclick={() => (category = undefined)}
        >
          {m.trip_filter_all()}
        </button>
        {#each categories as one (one)}
          <button
            type="button"
            class="pill pill-small"
            aria-pressed={category === one}
            onclick={() => (category = one)}
          >
            {one}
          </button>
        {/each}
      </div>
    {/if}
    <div class="progress" data-testid="trip-packing-progress">
      <span class="bar" aria-hidden="true">
        <span style:width={`${String(scoped.length ? (packed / scoped.length) * 100 : 0)}%`}></span>
      </span>
      <span class="muted">{m.trip_packed_of({ packed, total: scoped.length })}</span>
    </div>
    <ul class="checks">
      {#each items as item (item.id)}
        <li>
          <label class="check" data-testid="trip-packing-item">
            <input
              type="checkbox"
              checked={item.packed}
              disabled={!canEdit}
              onchange={(event) =>
                void edit
                  ?.patch('packing', item.id, { packed: event.currentTarget.checked })
                  .catch(() => undefined)}
            />
            <span class={['check-title', item.packed && 'check-done']}>
              {item.title}{item.quantity > 1 ? ` ×${String(item.quantity)}` : ''}
            </span>
            {#if item.category}<span class="muted">{item.category}</span>{/if}
            {#if nameOf(item.assigneeTravelerId)}<span class="muted">
                · {nameOf(item.assigneeTravelerId)}
              </span>{/if}
          </label>
        </li>
      {/each}
    </ul>
    {#if canEdit}
      <form class="add add-two" onsubmit={addItem}>
        <Input
          bind:value={newItem}
          placeholder={m.trip_new_item()}
          aria-label={m.trip_new_item()}
          data-testid="trip-new-item"
        />
        <Input
          bind:value={newCategory}
          placeholder={m.trip_category()}
          aria-label={m.trip_category()}
        />
        <button type="submit" class="pill">{m.trip_add()}</button>
      </form>
    {/if}
  </section>

  <section class="block" aria-labelledby="contacts-title">
    <div class="block-head">
      <h2 id="contacts-title" class="block-title">{m.trip_contacts()}</h2>
      <button
        type="button"
        class="pill"
        data-testid="trip-print"
        onclick={() => {
          window.print();
        }}
      >
        🖨 {m.trip_print_car()}
      </button>
    </div>
    <ul class="contacts">
      {#each trip.contacts as contact (contact.id)}
        <li class="contact" data-testid="trip-contact">
          <div class="contact-who">
            <strong>{contact.name}</strong>
            {#if contact.roleOrLabel}<span class="muted">{contact.roleOrLabel}</span>{/if}
            {#if contact.needsInput || !contact.phone}<span
                class="badge"
                data-testid="trip-needs-input"
              >
                {m.trip_needs_input()}
              </span>{/if}
          </div>
          {#if contact.phone}
            {@const tel = telUrl(contact.phone)}
            {#if tel}
              <a class="call" href={tel} data-testid="trip-call">📞 {contact.phone}</a>
            {:else}
              <!-- No number to dial in what was written: shown as it is, not a link. -->
              <span class="phone" data-testid="trip-phone">{contact.phone}</span>
            {/if}
          {/if}
          {#if canEdit}
            <button
              type="button"
              class="pill pill-small"
              onclick={(event) => {
                openContact(contact, event.currentTarget);
              }}
            >
              {m.trip_edit()}
            </button>
          {/if}
        </li>
      {/each}
    </ul>
    {#if canEdit}
      <button
        type="button"
        class="pill"
        data-testid="trip-add-contact"
        onclick={(event) => {
          openContact(undefined, event.currentTarget);
        }}
      >
        + {m.trip_add_contact()}
      </button>
    {/if}
  </section>
</div>

{#if edit && contactDrawer.open}
  {#key contactDrawer.key}
    <ContactDrawer
      bind:open={contactDrawer.open}
      contact={contactDrawer.contact}
      {edit}
      returnFocus={() => opener}
    />
  {/key}
{/if}

<style>
  .prep {
    display: grid;
    gap: 1.5rem;
    max-width: 48rem;
    padding: 1rem;
  }
  .block {
    display: grid;
    gap: 0.5rem;
  }
  .block-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    justify-content: space-between;
  }
  .block-title {
    font-weight: 600;
  }
  .muted {
    color: var(--muted-foreground);
    font-size: var(--text-sm);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
  }
  .pill {
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: var(--text-sm);
    background: var(--background);
  }
  .pill-small {
    min-height: 2.25rem;
  }
  /* Roomy as the `roomy:` variant is: the density chosen, or a finger where none is. */
  :global([data-density='comfortable']) .pill-small {
    min-height: 2.75rem;
  }
  @media (pointer: coarse) {
    :global(html:not([data-density])) .pill-small {
      min-height: 2.75rem;
    }
  }
  .pill[aria-pressed='true'] {
    background: var(--primary);
    border-color: var(--primary);
    color: var(--primary-foreground);
  }
  .pill:focus-visible,
  .call:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .checks {
    display: grid;
  }
  .check {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    min-height: 2.75rem;
    border-bottom: 1px solid var(--border);
  }
  .check input {
    width: 1.25rem;
    height: 1.25rem;
  }
  .check-title {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .check-done {
    color: var(--muted-foreground);
    text-decoration: line-through;
  }
  .add {
    display: flex;
    gap: 0.5rem;
  }
  .add > :global(input) {
    flex: 1 1 0;
  }
  /*
   * An item and its category share a line as long as each keeps room to be
   * read (on a phone, 8rem for the category); the button goes under them,
   * at the end, when the line is too short for all three.
   */
  .add-two {
    flex-wrap: wrap;
  }
  .add-two > :global(input) {
    flex: 1 1 8rem;
    min-width: 0;
  }
  .add-two > :global(:first-child) {
    flex: 2 1 12rem;
  }
  .add-two > button {
    margin-inline-start: auto;
  }
  .progress {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    font-variant-numeric: tabular-nums;
  }
  .bar {
    flex: 1;
    height: 0.5rem;
    overflow: hidden;
    border-radius: 999px;
    background: var(--muted);
  }
  .bar > span {
    display: block;
    height: 100%;
    background: var(--primary);
  }
  .contacts {
    display: grid;
    gap: 0.5rem;
  }
  .contact {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    padding: 0.625rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }
  .contact-who {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    gap: 0.375rem;
    align-items: baseline;
    min-width: 0;
  }
  .badge {
    padding: 0 0.5rem;
    border-radius: 999px;
    background: color-mix(in oklab, var(--destructive) 14%, transparent);
    color: var(--destructive);
    font-size: var(--text-xs);
  }
  .call {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border-radius: 999px;
    background: var(--primary);
    color: var(--primary-foreground);
    font-variant-numeric: tabular-nums;
    text-decoration: none;
  }
  .phone {
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
</style>
