<!--
  Adding an expense or changing one: what it was, the day, the amount in the
  currency paid, its kind, who paid, and how it is shared: among everyone on
  the trip that day (by their dates on it), equally among some, or in set
  amounts. An expense already there also has its receipts.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { currencyExponent } from '$lib/logic/trip-settle.ts';
  import { parseMoney } from '$lib/logic/trip-timeline.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type {
    NewTripExpense,
    TripExpense,
    TripExpenseCategory,
    TripExpenseSplitMode,
    TripTraveler,
  } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';

  import TripDrawer from './TripDrawer.svelte';
  import type { TripFiles } from './trip-files.ts';
  import { categoryName, changedFields, EXPENSE_CATEGORIES } from './trip-format.ts';
  import Vouchers from './Vouchers.svelte';

  interface Props {
    open: boolean;
    expense: TripExpense | undefined;
    travelers: readonly TripTraveler[];
    day: string;
    currency: string;
    edit: TripStore;
    files: TripFiles;
    returnFocus: () => HTMLElement | null | undefined;
  }

  let {
    open = $bindable(),
    expense,
    travelers,
    day,
    currency,
    edit,
    files,
    returnFocus,
  }: Props = $props();

  const uid = $props.id();
  const start = untrack(() => expense);
  const asText = (minor: number, code: string): string =>
    String(minor / 10 ** currencyExponent(code));
  let title = $state(start?.title ?? '');
  let expenseDate = $state(start?.expenseDate ?? untrack(() => day));
  let code = $state(start?.currency ?? untrack(() => currency));
  let amount = $state(start ? asText(start.amountMinor, start.currency) : '');
  let category = $state<TripExpenseCategory>(start?.category ?? 'food');
  let paidBy = $state(start?.paidByTravelerId ?? '');
  let splitMode = $state<TripExpenseSplitMode>(start?.splitMode ?? 'all_active_on_date');
  let chosen = $state<string[]>(start?.splits.map((split) => split.travelerId) ?? []);
  let shares = $state<Record<string, string>>(
    Object.fromEntries(
      start?.splits.map((split) => [split.travelerId, asText(split.shareMinor, start.currency)]) ??
        [],
    ),
  );
  let notes = $state(start?.notes ?? '');
  let saving = $state(false);
  let failed = $state(false);
  /** The amount or a share does not read as an amount: nothing is saved. */
  let invalid = $state(false);

  const current = $derived(
    expense ? edit.snapshot?.expenses.find((one) => one.id === expense.id) : undefined,
  );

  /** A set share as minor units: empty is 0, anything else must read as an amount. */
  const shareOf = (text: string | undefined, upper: string): number | undefined =>
    text?.trim() ? parseMoney(text, upper) : 0;

  /** The expense as written, or undefined while its amount or a share is not an amount. */
  function fields(): NewTripExpense | undefined {
    const upper = code.trim().toUpperCase();
    const minor = parseMoney(amount, upper);
    if (minor === undefined || !title.trim() || !expenseDate) return undefined;
    const exact = travelers.map((one) => ({
      travelerId: one.id,
      shareMinor: shareOf(shares[one.id], upper),
    }));
    if (splitMode === 'exact_amounts' && exact.some((split) => split.shareMinor === undefined)) {
      return undefined;
    }
    const splits =
      splitMode === 'equal_selected'
        ? chosen.map((travelerId) => ({ travelerId }))
        : splitMode === 'exact_amounts'
          ? exact.map((split) => ({ ...split, shareMinor: split.shareMinor ?? 0 }))
          : [];
    return {
      title: title.trim(),
      expenseDate,
      amountMinor: minor,
      currency: upper,
      category,
      paidByTravelerId: paidBy || null,
      splitMode,
      splits,
      notes,
    };
  }

  /**
   * What saving at once would send. A change sends only what differs from it, so
   * that what another changed meanwhile (the payer, the shares) is not put back.
   */
  const opened = untrack(() => (start ? fields() : undefined));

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
    const draft = fields();
    invalid = draft === undefined;
    if (!draft) return;
    void run(() =>
      expense
        ? edit.patch('expenses', expense.id, changedFields(draft, opened))
        : edit.add('expenses', draft),
    );
  }
</script>

<TripDrawer
  bind:open
  title={expense ? m.trip_edit_expense() : m.trip_add_expense()}
  {returnFocus}
  testId="trip-expense-drawer"
>
  <form id={`${uid}-form`} class="form" onsubmit={save}>
    <label class="field">
      <span>{m.trip_expense_title()}</span><Input
        bind:value={title}
        required
        data-testid="trip-expense-title"
      />
    </label>
    <div class="pair">
      <label class="field">
        <span>{m.trip_expense_day()}</span><Input
          type="date"
          bind:value={expenseDate}
          required
          data-testid="trip-expense-day"
        />
      </label>
      <label class="field">
        <span>{m.trip_category()}</span>
        <select class="select" bind:value={category}>
          {#each EXPENSE_CATEGORIES as one (one)}<option value={one}>
              {categoryName(one)}
            </option>{/each}
        </select>
      </label>
    </div>
    <div class="pair pair-amount">
      <label class="field">
        <span>{m.trip_amount()}</span><Input
          inputmode="decimal"
          bind:value={amount}
          required
          data-testid="trip-expense-amount"
        />
      </label>
      <label class="field">
        <span>{m.trip_currency()}</span><Input
          bind:value={code}
          maxlength={3}
          data-testid="trip-expense-currency"
        />
      </label>
    </div>
    <label class="field">
      <span>{m.trip_paid_by()}</span>
      <select class="select" bind:value={paidBy} data-testid="trip-expense-payer">
        <option value="">{m.trip_nobody_yet()}</option>
        {#each travelers as one (one.id)}<option value={one.id}>{one.name}</option>{/each}
      </select>
    </label>
    <fieldset class="field">
      <legend>{m.trip_split()}</legend>
      <label class="radio">
        <input
          type="radio"
          bind:group={splitMode}
          value="all_active_on_date"
          data-testid="trip-split-active"
        />
        {m.trip_split_active()}
      </label>
      <label class="radio">
        <input
          type="radio"
          bind:group={splitMode}
          value="equal_selected"
          data-testid="trip-split-selected"
        />
        {m.trip_split_selected()}
      </label>
      <label class="radio">
        <input
          type="radio"
          bind:group={splitMode}
          value="exact_amounts"
          data-testid="trip-split-exact"
        />
        {m.trip_split_exact()}
      </label>
      {#if splitMode === 'equal_selected'}
        <div class="who">
          {#each travelers as one (one.id)}
            <label class="radio">
              <input type="checkbox" bind:group={chosen} value={one.id} /><span class="name">
                {one.name}
              </span>
            </label>
          {/each}
        </div>
      {:else if splitMode === 'exact_amounts'}
        <div class="who">
          {#each travelers as one (one.id)}
            <label class="share">
              <span class="name">{one.name}</span><Input
                inputmode="decimal"
                bind:value={shares[one.id]}
              />
            </label>
          {/each}
        </div>
      {/if}
    </fieldset>
    <label class="field"><span>{m.trip_note()}</span><Input bind:value={notes} /></label>
    {#if current}
      <div class="field">
        <span>{m.trip_receipt()}</span>
        <Vouchers
          fileIds={current.fileIds}
          {files}
          label={m.trip_receipt()}
          onChange={(fileIds: string[]) => edit.patch('expenses', current.id, { fileIds })}
        />
      </div>
    {/if}
    {#if invalid}
      <p role="alert" class="failed" data-testid="trip-expense-invalid">
        {m.trip_amount_invalid()}
      </p>
    {:else if failed}<p role="alert" class="failed">{m.trip_save_failed()}</p>{/if}
  </form>
  {#snippet footer()}
    {#if expense}
      <Button
        variant="destructive"
        class="drawer-foot-start roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-expense-delete"
        onclick={() => void run(() => edit.remove('expenses', expense.id))}
      >
        {m.trip_delete()}
      </Button>
    {:else}
      <Button
        variant="outline"
        class="roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-expense-cancel"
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
      data-testid="trip-expense-save"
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
  .field > legend {
    color: var(--muted-foreground);
  }
  /* Two fields of a row share it, however wide the value of either (iOS's dates). */
  .pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 0.75rem;
    min-width: 0;
  }
  /* A sum has the room; its currency is three letters. */
  .pair-amount {
    grid-template-columns: minmax(0, 2fr) minmax(5.5rem, 1fr);
  }
  .radio {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    min-width: 0;
    min-height: 2.75rem;
  }
  /* A name of up to 200 letters without a space wraps rather than widening the drawer. */
  .name {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .who {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
    padding-inline-start: 1.5rem;
  }
  .share {
    display: grid;
    grid-template-columns: minmax(0, 6rem) minmax(0, 1fr);
    min-width: 0;
    gap: 0.5rem;
    align-items: center;
  }
  .failed {
    color: var(--destructive);
    font-size: var(--text-sm);
  }
</style>
