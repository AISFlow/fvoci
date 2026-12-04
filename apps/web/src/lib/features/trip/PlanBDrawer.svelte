<!--
  Plan B: places kept in reserve (a restaurant, a sight, somewhere indoors
  for rain). Each can be put into a day of the plan (`Day N에 추가`), where
  it becomes a stop; a stop can come back here from its own drawer. One who
  may change the trip adds places here as well.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { dayNumbering, shortDate } from '$lib/logic/trip-timeline.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripWishlistCategory, TripWishlistItem } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';

  import MapLinks from './MapLinks.svelte';
  import PlaceInput from './PlaceInput.svelte';
  import TripDrawer from './TripDrawer.svelte';
  import type { FoundPlace, TripShown } from './trip-format.ts';

  interface Props {
    open: boolean;
    trip: TripShown;
    edit: TripStore | undefined;
    days: readonly string[];
    /** The day shown, where a place goes by default. */
    day: string | undefined;
    returnFocus: () => HTMLElement | null | undefined;
  }

  let { open = $bindable(), trip, edit, days, day, returnFocus }: Props = $props();

  const uid = $props.id();
  let target = $state('');
  const into = $derived(target || day || days[0] || '');
  let title = $state('');
  let category = $state<TripWishlistCategory>('restaurant');
  let place = $state<FoundPlace | undefined>();
  let busy = $state(false);
  let added = $state(0);
  let failed = $state(false);

  const CATEGORIES: readonly { id: TripWishlistCategory; label: () => string }[] = [
    { id: 'restaurant', label: m.trip_wish_restaurant },
    { id: 'attraction', label: m.trip_wish_attraction },
    { id: 'indoor_backup', label: m.trip_wish_indoor },
    { id: 'cafe', label: m.trip_wish_cafe },
    { id: 'other', label: m.trip_wish_other },
  ];
  const nameOf = (id: TripWishlistCategory): string =>
    CATEGORIES.find((one) => one.id === id)?.label() ?? '';

  async function run(work: () => Promise<unknown>): Promise<boolean> {
    busy = true;
    failed = false;
    try {
      await work();
      return true;
    } catch {
      failed = true;
      return false;
    } finally {
      busy = false;
    }
  }

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!edit || !title.trim() || busy) return;
    const store = edit;
    const made = await run(() =>
      store.add('wishlist', {
        title: title.trim(),
        category,
        ...(place
          ? {
              lat: place.lat,
              lng: place.lng,
              googlePlaceId: place.googlePlaceId ?? null,
              mapsUrl: place.mapsUrl ?? '',
            }
          : {}),
      }),
    );
    if (made) {
      title = '';
      place = undefined;
      // The place field starts again empty too, not showing the place just added.
      added += 1;
    }
  }

  function promote(item: TripWishlistItem): void {
    if (!edit || !into) return;
    const store = edit;
    void run(() => store.promote(item.id, { dayDate: into }));
  }

  const dayNumber = $derived(dayNumbering(trip.settings, trip.stops, trip.bookings));
</script>

<TripDrawer
  bind:open
  title={m.trip_plan_b()}
  description={m.trip_plan_b_hint()}
  {returnFocus}
  testId="trip-planb-drawer"
>
  <div class="planb">
    {#if edit && days.length > 0}
      <label class="field">
        <span>{m.trip_plan_b_into()}</span>
        <select class="select" bind:value={target} data-testid="trip-planb-day">
          <option value="">
            {into ? m.trip_day_label({ number: dayNumber(into), date: shortDate(into) }) : ''}
          </option>
          {#each days as one (one)}
            <option value={one}>
              {m.trip_day_label({ number: dayNumber(one), date: shortDate(one) })}
            </option>
          {/each}
        </select>
      </label>
    {/if}
    <ul class="items">
      {#each trip.wishlist as item (item.id)}
        <li class="item" data-testid="trip-planb-item">
          <div class="item-head">
            <span aria-hidden="true">★</span>
            <strong>{item.title}</strong>
            <span class="item-kind">{nameOf(item.category)}</span>
          </div>
          {#if item.notes}<p class="item-note">{item.notes}</p>{/if}
          <div class="item-tools">
            <MapLinks
              place={{
                lat: item.lat,
                lng: item.lng,
                label: item.title,
                googlePlaceId: item.googlePlaceId ?? undefined,
              }}
              countryCode={item.countryCode}
            />
            {#if edit && into}
              <Button
                size="sm"
                class="roomy:min-h-touch"
                disabled={busy}
                data-testid="trip-planb-promote"
                onclick={() => {
                  promote(item);
                }}
              >
                {m.trip_plan_b_add_to({ number: dayNumber(into) })}
              </Button>
            {/if}
          </div>
        </li>
      {:else}
        <li class="empty">{m.trip_plan_b_empty()}</li>
      {/each}
    </ul>
    {#if edit}
      <form class="add" onsubmit={(event) => void add(event)}>
        <label class="field">
          <span>{m.trip_plan_b_new()}</span>
          <Input bind:value={title} required data-testid="trip-planb-title" />
        </label>
        <label class="field">
          <span>{m.trip_category()}</span>
          <select class="select" bind:value={category}>
            {#each CATEGORIES as one (one.id)}<option value={one.id}>{one.label()}</option>{/each}
          </select>
        </label>
        <div class="field">
          <label for={`${uid}-place`}>{m.trip_place()}</label>
          {#key added}
            <PlaceInput
              id={`${uid}-place`}
              at={place ?? {}}
              onPlace={(found: FoundPlace) => (place = found)}
            />
          {/key}
        </div>
        <Button
          type="submit"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={busy}
          data-testid="trip-planb-add"
        >
          {m.trip_add()}
        </Button>
      </form>
    {/if}
    {#if failed}<p role="alert" class="failed">{m.trip_save_failed()}</p>{/if}
  </div>
</TripDrawer>

<style>
  .planb,
  .add,
  .items {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
  }
  .field {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
    font-size: var(--text-sm);
    color: var(--muted-foreground);
  }
  .item {
    display: grid;
    gap: 0.375rem;
    min-width: 0;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }
  .item-head {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
  }
  .item-kind,
  .item-note,
  .empty {
    font-size: var(--text-xs);
    color: var(--muted-foreground);
  }
  .item-tools {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    align-items: center;
    min-width: 0;
  }
  .add {
    padding-top: 0.75rem;
    border-top: 1px solid var(--border);
  }
  .failed {
    color: var(--destructive);
    font-size: var(--text-sm);
  }
</style>
