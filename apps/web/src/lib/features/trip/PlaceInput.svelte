<!--
  Where a stop is: a Google Maps or Apple Maps link or coordinates pasted in
  are read here, in the browser (`parseLocationText`, the server's reading),
  and nothing is sent anywhere. Where the trip lets the map service of the
  organization be asked (`search`), a name can be looked up too.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { parseLocationText } from '$lib/logic/trip-location.ts';
  import type { TripPlaceCandidate } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';

  import type { FoundPlace } from './trip-format.ts';

  interface Props {
    id: string;
    /** Where the place is now, if it is placed. */
    at: { lat?: number | null | undefined; lng?: number | null | undefined };
    onPlace: (place: FoundPlace) => void;
    /** Looks a name up with the map service; none where the trip keeps its places to itself. */
    search?: ((query: string) => Promise<TripPlaceCandidate[]>) | undefined;
  }

  let { id, at, onPlace, search }: Props = $props();

  let text = $state('');
  let found = $state<string>();
  let candidates = $state.raw<TripPlaceCandidate[]>([]);
  let searching = $state(false);
  let searchFailed = $state(false);
  let turn = 0;

  function read(value: string): void {
    // A new text: a search still on its way was for another, and what it found is gone.
    turn += 1;
    searching = false;
    searchFailed = false;
    candidates = [];
    const parsed = parseLocationText(value);
    if (!parsed) {
      found = undefined;
      return;
    }
    const isLink = /^https?:\/\//i.test(value.trim());
    const at = `${parsed.lat.toFixed(5)}, ${parsed.lng.toFixed(5)}`;
    found = parsed.label ? `${parsed.label} · ${at}` : at;
    onPlace({
      lat: parsed.lat,
      lng: parsed.lng,
      label: parsed.label ?? undefined,
      mapsUrl: isLink ? value.trim() : undefined,
    });
  }

  async function lookUp(): Promise<void> {
    const query = text.trim();
    if (!search || !query || found) return;
    turn += 1;
    const mine = turn;
    searching = true;
    searchFailed = false;
    try {
      const read = await search(query);
      if (mine === turn) candidates = read;
    } catch {
      if (mine === turn) searchFailed = true;
    } finally {
      if (mine === turn) searching = false;
    }
  }

  function pick(candidate: TripPlaceCandidate): void {
    candidates = [];
    found = candidate.title;
    onPlace({
      lat: candidate.lat,
      lng: candidate.lng,
      label: candidate.title,
      googlePlaceId: candidate.googlePlaceId,
      formattedAddress: candidate.formattedAddress,
      countryCode: candidate.countryCode,
      ianaTz: candidate.ianaTz,
      openHours: candidate.openHours,
    });
  }
</script>

<div class="place">
  <div class="place-row">
    <Input
      {id}
      bind:value={text}
      placeholder={search ? m.trip_place_placeholder_search() : m.trip_place_placeholder()}
      autocomplete="off"
      data-testid="trip-place-input"
      oninput={() => {
        read(text);
      }}
      onkeydown={(event: KeyboardEvent) => {
        if (event.key === 'Enter' && !event.isComposing) {
          event.preventDefault();
          void lookUp();
        }
      }}
    />
    {#if search}
      <Button
        type="button"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={searching || !text.trim() || found !== undefined}
        data-testid="trip-place-search"
        onclick={() => void lookUp()}
      >
        {m.trip_place_search()}
      </Button>
    {/if}
  </div>
  <p class="place-note" aria-live="polite" data-testid="trip-place-found">
    {#if found}
      {m.trip_place_found({ place: found })}
    {:else if searchFailed}
      {m.trip_place_search_failed()}
    {:else if typeof at.lat === 'number' && typeof at.lng === 'number'}
      {m.trip_place_now({ place: `${at.lat.toFixed(5)}, ${at.lng.toFixed(5)}` })}
    {:else if !search}
      {m.trip_place_private_hint()}
    {/if}
  </p>
  {#if candidates.length > 0}
    <ul class="place-candidates" aria-label={m.trip_place_candidates()}>
      {#each candidates as candidate (candidate.googlePlaceId)}
        <li>
          <button
            type="button"
            class="place-candidate"
            data-testid="trip-place-candidate"
            onclick={() => {
              pick(candidate);
            }}
          >
            <strong>{candidate.title}</strong>
            <span>{candidate.formattedAddress}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .place {
    display: grid;
    gap: 0.375rem;
  }
  .place-row {
    display: flex;
    gap: 0.5rem;
  }
  .place-note {
    min-height: 1.25rem;
    font-size: var(--text-xs);
    color: var(--muted-foreground);
    font-variant-numeric: tabular-nums;
  }
  .place-candidates {
    display: grid;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .place-candidate {
    display: grid;
    width: 100%;
    min-height: 2.75rem;
    padding: 0.375rem 0.75rem;
    text-align: start;
    font-size: var(--text-sm);
  }
  .place-candidate span {
    color: var(--muted-foreground);
    font-size: var(--text-xs);
  }
  .place-candidate:hover,
  .place-candidate:focus-visible {
    background: var(--accent);
    outline: none;
  }
</style>
