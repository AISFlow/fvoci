<!--
  One touch to a map app for a place: Google Maps and Apple Maps, and Naver
  and Kakao for a place in Korea. Links only: nothing is fetched from them.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    appleMapsUrl,
    googleDirectionsUrl,
    googlePlaceUrl,
    isKorea,
    kakaoMapUrl,
    naverMapUrl,
    type LinkPlace,
  } from '$lib/logic/trip-links.ts';
  import type { TripTransitMode } from '$lib/state/trip-types.ts';

  interface Props {
    place: LinkPlace;
    countryCode?: string | null | undefined;
    /** Offers directions to the place by this means as well. */
    directions?: TripTransitMode | undefined;
  }

  let { place, countryCode, directions }: Props = $props();

  const links = $derived(
    [
      directions
        ? {
            id: 'directions',
            label: m.trip_directions(),
            href: googleDirectionsUrl(place, directions),
          }
        : undefined,
      { id: 'google', label: m.trip_google_maps(), href: googlePlaceUrl(place) },
      { id: 'apple', label: m.trip_apple_maps(), href: appleMapsUrl(place) },
      ...(isKorea(countryCode)
        ? [
            { id: 'naver', label: m.trip_naver_map(), href: naverMapUrl(place) },
            { id: 'kakao', label: m.trip_kakao_map(), href: kakaoMapUrl(place) },
          ]
        : []),
    ].filter((link) => link?.href !== undefined),
  );
</script>

{#if links.length > 0}
  <span class="map-links">
    {#each links as link (link?.id)}
      {#if link}
        <a
          class="map-link"
          href={link.href}
          target="_blank"
          rel="noopener noreferrer"
          data-testid={`trip-link-${link.id}`}
        >
          {link.label}
        </a>
      {/if}
    {/each}
  </span>
{/if}

<style>
  .map-links {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 0.25rem;
  }
  .map-link {
    display: inline-flex;
    align-items: center;
    min-height: 2rem;
    padding: 0 0.625rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: var(--text-xs);
    color: var(--foreground);
    text-decoration: none;
  }
  .map-link:hover {
    background: var(--accent);
  }
  .map-link:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  /* Roomy as the `roomy:` variant is: the density chosen, or a finger where none is. */
  @media (pointer: coarse) {
    :global(html:not([data-density])) .map-link {
      min-height: 2.75rem;
    }
  }
  :global([data-density='comfortable']) .map-link {
    min-height: 2.75rem;
  }
</style>
