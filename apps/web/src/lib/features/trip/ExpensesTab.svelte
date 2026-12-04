<!--
  Expenses and settling up: who is on the trip and on which days, the
  expenses by day in the currencies they were paid in (with receipts), and the
  settlement in the home currency. A trip shared by its link without its
  expenses (`share_hide_expenses`) says so instead.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { formatMoney, shortDate } from '$lib/logic/trip-timeline.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripExpense, TripTraveler } from '$lib/state/trip-types.ts';

  import ExpenseDrawer from './ExpenseDrawer.svelte';
  import SettlementPanel from './SettlementPanel.svelte';
  import TravelerDrawer from './TravelerDrawer.svelte';
  import type { TripFiles } from './trip-files.ts';
  import { categoryName, type TripShown } from './trip-format.ts';
  import Vouchers from './Vouchers.svelte';

  interface Props {
    trip: TripShown;
    edit?: TripStore | undefined;
    files: TripFiles;
    locale: string;
  }

  let { trip, edit, files, locale }: Props = $props();

  let expenseDrawer = $state<{ open: boolean; expense: TripExpense | undefined; key: number }>({
    open: false,
    expense: undefined,
    key: 0,
  });
  let travelerDrawer = $state<{ open: boolean; traveler: TripTraveler | undefined; key: number }>({
    open: false,
    traveler: undefined,
    key: 0,
  });
  let opener: HTMLElement | null = null;

  const canEdit = $derived(edit?.canEdit ?? false);
  const nameOf = (id: string | null | undefined): string =>
    trip.travelers.find((one) => one.id === id)?.name ?? m.trip_nobody_yet();
  /** The expenses by their day, the days in order. */
  const byDay = $derived.by(() => {
    const days: [day: string, expenses: TripExpense[]][] = [];
    const sorted = [...trip.expenses].sort(
      (a, b) => a.expenseDate.localeCompare(b.expenseDate) || a.createdAt - b.createdAt,
    );
    for (const expense of sorted) {
      const last = days.at(-1);
      if (last?.[0] === expense.expenseDate) last[1].push(expense);
      else days.push([expense.expenseDate, [expense]]);
    }
    return days;
  });
  const range = (traveler: TripTraveler): string =>
    traveler.activeFrom || traveler.activeUntil
      ? `${traveler.activeFrom ? shortDate(traveler.activeFrom) : '…'}~${traveler.activeUntil ? shortDate(traveler.activeUntil) : '…'}`
      : m.trip_whole_trip();
  const firstDay = $derived(trip.settings.startDate ?? trip.days[0]?.dayDate ?? '');

  function openExpense(expense: TripExpense | undefined, from: HTMLElement): void {
    opener = from;
    expenseDrawer = { open: true, expense, key: expenseDrawer.key + 1 };
  }
  function openTraveler(traveler: TripTraveler | undefined, from: HTMLElement): void {
    opener = from;
    travelerDrawer = { open: true, traveler, key: travelerDrawer.key + 1 };
  }
</script>

<div class="expenses" data-testid="trip-expenses">
  <section class="block" aria-labelledby="travelers-title">
    <h2 id="travelers-title" class="block-title">{m.trip_travelers()}</h2>
    <ul class="travelers">
      {#each trip.travelers as traveler (traveler.id)}
        <li>
          <button
            type="button"
            class="traveler"
            disabled={!canEdit}
            data-testid="trip-traveler"
            onclick={(event) => {
              openTraveler(traveler, event.currentTarget);
            }}
          >
            <strong>{traveler.name}</strong>
            <span class="muted">{range(traveler)}</span>
          </button>
        </li>
      {/each}
      {#if canEdit}
        <li>
          <button
            type="button"
            class="traveler traveler-add"
            data-testid="trip-add-traveler"
            onclick={(event) => {
              openTraveler(undefined, event.currentTarget);
            }}
          >
            + {m.trip_add_traveler()}
          </button>
        </li>
      {/if}
    </ul>
  </section>

  {#if trip.settlement}
    <SettlementPanel
      settlement={trip.settlement}
      rates={trip.settings.exchangeRates}
      {edit}
      {locale}
    />
  {:else}
    <p class="muted">{m.trip_expenses_hidden()}</p>
  {/if}

  <section class="block" aria-labelledby="expenses-title">
    <div class="block-head">
      <h2 id="expenses-title" class="block-title">{m.trip_expense_list()}</h2>
      {#if canEdit}
        <button
          type="button"
          class="add"
          data-testid="trip-add-expense"
          onclick={(event) => {
            openExpense(undefined, event.currentTarget);
          }}
        >
          + {m.trip_add_expense()}
        </button>
      {/if}
    </div>
    {#each byDay as [day, expenses] (day)}
      <h3 class="day">{shortDate(day)}</h3>
      <ul class="rows">
        {#each expenses as expense (expense.id)}
          <li class="row" data-testid="trip-expense">
            <button
              type="button"
              class="row-main"
              disabled={!canEdit}
              onclick={(event) => {
                openExpense(expense, event.currentTarget);
              }}
            >
              <span class="row-title">{expense.title}</span>
              <span class="muted">
                {categoryName(expense.category)} · {m.trip_paid_by_name({
                  name: nameOf(expense.paidByTravelerId),
                })}
              </span>
            </button>
            <span class="row-amount">
              {formatMoney(expense.amountMinor, expense.currency, locale)}
            </span>
            {#if expense.fileIds.length > 0}
              <Vouchers fileIds={expense.fileIds} {files} label={m.trip_receipt()} />
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted">{m.trip_expenses_empty()}</p>
    {/each}
  </section>
</div>

{#if edit && expenseDrawer.open}
  {#key expenseDrawer.key}
    <ExpenseDrawer
      bind:open={expenseDrawer.open}
      expense={expenseDrawer.expense}
      travelers={trip.travelers}
      day={firstDay}
      currency={trip.settings.defaultTripCurrency}
      {edit}
      {files}
      returnFocus={() => opener}
    />
  {/key}
{/if}
{#if edit && travelerDrawer.open}
  {#key travelerDrawer.key}
    <TravelerDrawer
      bind:open={travelerDrawer.open}
      traveler={travelerDrawer.traveler}
      {edit}
      returnFocus={() => opener}
    />
  {/key}
{/if}

<style>
  .expenses {
    display: grid;
    gap: 1rem;
    max-width: 48rem;
    padding: 1rem;
  }
  .block {
    display: grid;
    gap: 0.5rem;
  }
  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .block-title {
    font-weight: 600;
  }
  .muted {
    color: var(--muted-foreground);
    font-size: var(--text-sm);
  }
  .travelers {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
  }
  .traveler {
    display: inline-flex;
    gap: 0.5rem;
    align-items: baseline;
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-variant-numeric: tabular-nums;
  }
  .traveler-add,
  .add {
    border-style: dashed;
    color: var(--muted-foreground);
  }
  .add {
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border: 1px dashed var(--border);
    border-radius: 999px;
    font-size: var(--text-sm);
  }
  .traveler:focus-visible,
  .add:focus-visible,
  .row-main:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .day {
    margin-top: 0.5rem;
    font-size: var(--text-sm);
    color: var(--muted-foreground);
    font-variant-numeric: tabular-nums;
  }
  .rows {
    display: grid;
    gap: 0.25rem;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    align-items: center;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }
  .row-main {
    display: grid;
    flex: 1;
    min-width: 0;
    min-height: 2.75rem;
    text-align: start;
  }
  .row-title {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .row-amount {
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
</style>
