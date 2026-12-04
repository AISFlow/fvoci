<!--
  Settling up, in the home currency: the whole spent, by currency and by
  kind; who paid and who owes what (a table); and the fewest transfers that
  settle it, `A → B: 금액`. Then the rates to the home currency: those saved
  and those missing (named, as their expenses are left out of the sums), each
  in a field for one who may change the trip, so a mistyped rate is put right;
  a rate that is not one, or that could not be saved, is told.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { formatMoney } from '$lib/logic/trip-timeline.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripSettlementSummary } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';

  import { categoryName } from './trip-format.ts';

  interface Props {
    settlement: TripSettlementSummary;
    rates: Readonly<Record<string, number>>;
    edit?: TripStore | undefined;
    locale: string;
  }

  let { settlement, rates, edit, locale }: Props = $props();

  const uid = $props.id();
  const home = $derived(settlement.homeCurrency);
  const money = (minor: number): string => formatMoney(minor, home, locale);
  /** Every currency with a rate or wanting one, but the home currency. */
  const codes = $derived(
    [...new Set([...Object.keys(rates), ...settlement.unmappedCurrencies])]
      .filter((code) => code !== home)
      .sort(),
  );
  /** What is typed for a rate, until it is saved. */
  let rateDrafts = $state<Record<string, string | undefined>>({});
  /** The rate refused (not a number above 0) or not saved, and why. */
  let rateProblem = $state<{ code: string; message: () => string }>();
  const savedRate = (code: string): string => (code in rates ? String(rates[code]) : '');

  async function saveRate(code: string): Promise<void> {
    if (!edit) return;
    const rate = Number((rateDrafts[code] ?? savedRate(code)).replace(/,/g, '').trim());
    if (!Number.isFinite(rate) || rate <= 0) {
      rateProblem = { code, message: m.trip_rate_invalid };
      return;
    }
    rateProblem = undefined;
    try {
      await edit.setRate(code, rate);
      rateDrafts[code] = undefined;
    } catch {
      rateProblem = { code, message: m.trip_save_failed };
    }
  }
</script>

<section class="settle" aria-labelledby={`${uid}-title`} data-testid="trip-settlement">
  <h2 id={`${uid}-title`} class="settle-title">{m.trip_settle_title()}</h2>
  <p class="settle-total" data-testid="trip-settle-total">
    {m.trip_settle_total({ amount: money(settlement.totalHomeMinor) })}
  </p>
  {#if settlement.totalsByCurrency.length > 1 || settlement.totalsByCategory.length > 0}
    <div class="settle-split">
      <ul class="settle-list" aria-label={m.trip_by_currency()}>
        {#each settlement.totalsByCurrency as total (total.currency)}
          <li>
            <span>{formatMoney(total.amountMinor, total.currency, locale)}</span>
            {#if total.currency !== home}<span class="muted">≈ {money(total.homeMinor)}</span>{/if}
          </li>
        {/each}
      </ul>
      <ul class="settle-list" aria-label={m.trip_by_category()}>
        {#each settlement.totalsByCategory as total (total.category)}
          <li>
            <span>{categoryName(total.category)}</span><span class="muted">
              {money(total.homeMinor)}
            </span>
          </li>
        {/each}
      </ul>
    </div>
  {/if}
  {#if settlement.travelerBalances.length > 0}
    <!-- Focusable, so that the keys scroll it sideways where it is wider than the panel (Safari). -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="table-scroll" role="region" aria-label={m.trip_settle_title()} tabindex="0">
      <table class="settle-table" data-testid="trip-balances">
        <thead>
          <tr>
            <th scope="col">{m.trip_traveler_name()}</th>
            <th scope="col">{m.trip_paid()}</th>
            <th scope="col">{m.trip_owed()}</th>
            <th scope="col">{m.trip_net()}</th>
          </tr>
        </thead>
        <tbody>
          {#each settlement.travelerBalances as balance (balance.travelerId)}
            <tr>
              <th scope="row">{balance.travelerName}</th>
              <td>{money(balance.paidHomeMinor)}</td>
              <td>{money(balance.owedHomeMinor)}</td>
              <td data-sign={Math.sign(balance.netHomeMinor)}>{money(balance.netHomeMinor)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
  <h3 class="settle-sub">{m.trip_transfers()}</h3>
  <ul class="settle-transfers" data-testid="trip-transfers">
    {#each settlement.transfers as transfer (`${transfer.fromTravelerId}-${transfer.toTravelerId}`)}
      <li data-testid="trip-transfer">
        <strong>{transfer.fromTravelerName}</strong> → <strong>{transfer.toTravelerName}</strong>:
        <span class="amount">{money(transfer.amountHomeMinor)}</span>
      </li>
    {:else}
      <li class="muted">{m.trip_transfers_none()}</li>
    {/each}
  </ul>
  {#if codes.length > 0}
    <h3 class="settle-sub">{m.trip_rates()}</h3>
    <ul class="settle-rates" data-testid="trip-rates">
      {#each codes as code (code)}
        <li class="settle-rate" data-testid="trip-rate" data-currency={code}>
          {#if !(code in rates)}
            <span role="status" data-testid="trip-rate-missing">
              {m.trip_rate_missing({ currency: code, home })}
            </span>
          {/if}
          {#if edit?.canEdit}
            <form
              class="settle-rate-form"
              onsubmit={(event) => {
                event.preventDefault();
                void saveRate(code);
              }}
            >
              <label class="settle-rate-label" for={`${uid}-rate-${code}`}>
                {m.trip_rate_label({ currency: code, home })}
              </label>
              <Input
                id={`${uid}-rate-${code}`}
                inputmode="decimal"
                bind:value={
                  () => rateDrafts[code] ?? savedRate(code),
                  (text: string) => (rateDrafts[code] = text)
                }
                placeholder={`1 ${code} = ? ${home}`}
                aria-invalid={rateProblem?.code === code || undefined}
                data-testid="trip-rate-input"
              />
              <Button
                type="submit"
                variant="outline"
                size="sm"
                class="roomy:min-h-touch"
                data-testid="trip-rate-save"
              >
                {m.trip_save()}
              </Button>
            </form>
            {#if rateProblem?.code === code}
              <p role="alert" class="settle-failed" data-testid="trip-rate-problem">
                {rateProblem.message()}
              </p>
            {/if}
          {:else if code in rates}
            <span>{m.trip_rate_line({ currency: code, rate: savedRate(code), home })}</span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if settlement.unassignedExpenseIds.length > 0}
    <p class="muted">
      {m.trip_unassigned({
        count: settlement.unassignedExpenseIds.length,
        amount: money(settlement.unassignedHomeMinor),
      })}
    </p>
  {/if}
</section>

<style>
  .settle {
    display: grid;
    gap: 0.75rem;
    padding: 1rem;
    border: 1px solid var(--border);
    border-radius: calc(var(--radius) * 1.4);
    font-variant-numeric: tabular-nums;
  }
  .settle-title {
    font-weight: 600;
  }
  .settle-total {
    font-size: var(--text-xl);
    font-weight: 600;
  }
  .settle-split {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr));
    gap: 0.75rem;
  }
  .settle-list {
    display: grid;
    gap: 0.25rem;
    font-size: var(--text-sm);
  }
  .settle-list li {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .muted {
    color: var(--muted-foreground);
    font-size: var(--text-sm);
  }
  .settle-rate {
    display: grid;
    gap: 0.375rem;
    padding: 0.5rem 0.75rem;
    border-radius: var(--radius-md);
    background: var(--muted);
    font-size: var(--text-sm);
  }
  .settle-rates {
    display: grid;
    gap: 0.5rem;
  }
  .settle-rate-form {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0.25rem 0.5rem;
    align-items: center;
  }
  .settle-rate-label {
    grid-column: 1 / -1;
    color: var(--muted-foreground);
  }
  .settle-failed {
    color: var(--destructive);
  }
  /* Four columns of sums scroll sideways inside the panel before they are squeezed. */
  .table-scroll {
    max-width: 100%;
    overflow-x: auto;
    -webkit-overflow-scrolling: touch;
  }
  .settle-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--text-sm);
  }
  /* A sum is one line: one broken over two is misread. */
  .settle-table td {
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .settle-table th,
  .settle-table td {
    padding: 0.375rem 0.25rem;
    border-bottom: 1px solid var(--border);
    text-align: end;
  }
  .settle-table th:first-child {
    text-align: start;
  }
  .settle-table thead th {
    font-weight: 500;
    color: var(--muted-foreground);
  }
  .settle-table td[data-sign='-1'] {
    color: var(--destructive);
  }
  .settle-sub {
    font-size: var(--text-sm);
    font-weight: 600;
  }
  .settle-transfers {
    display: grid;
    gap: 0.25rem;
  }
  .amount {
    font-weight: 600;
  }
</style>
