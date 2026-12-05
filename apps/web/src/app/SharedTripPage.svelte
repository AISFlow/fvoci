<!--
  A trip read by its public link, without signing in (a companion's phone):
  the same four tabs, map, map links, `tel:` and references to copy, and the
  vouchers in the file viewer; nothing to change. The server does not tell a
  reader by the link of changes, so the trip is read again when the page
  comes back into view and every minute while it is shown.
  Fetched as its own chunk the first time a shared trip is opened.
-->
<script lang="ts">
  import { tripFiles } from '$lib/features/trip/trip-files.ts';
  import { shownOf, type TripShown, type TripTabName } from '$lib/features/trip/trip-format.ts';
  import TripScreen from '$lib/features/trip/TripScreen.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { isBackendError, type Backend } from '$lib/state/backend.ts';
  import { Button } from '$lib/ui/button/index.js';

  import NotFound from './NotFound.svelte';
  import type { Router } from './router.svelte.ts';

  interface Props {
    backend: Backend;
    containerId: string;
    locale: string;
    router: Router;
  }

  let { backend, containerId, locale, router }: Props = $props();

  let trip = $state.raw<TripShown | undefined>(undefined);
  let status = $state<'loading' | 'ready' | 'missing' | 'failed'>('loading');
  let tab = $state<TripTabName>('plan');
  const files = $derived(tripFiles(backend, containerId, m.trip_voucher()));
  let reading: AbortController | undefined;

  async function load(): Promise<void> {
    if (!backend.sharedTrip) {
      status = 'missing';
      return;
    }
    reading?.abort();
    const mine = new AbortController();
    reading = mine;
    try {
      const read = await backend.sharedTrip(mine.signal);
      if (mine.signal.aborted) return;
      trip = shownOf(read);
      status = 'ready';
    } catch (error) {
      if (mine.signal.aborted) return;
      if (isBackendError(error) && (error.status === 404 || error.status === 403))
        status = 'missing';
      else if (!trip) status = 'failed';
    }
  }

  $effect(() => {
    void load();
    const again = (): void => {
      if (document.visibilityState === 'visible') void load();
    };
    const timer = setInterval(again, 60_000);
    document.addEventListener('visibilitychange', again);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', again);
      reading?.abort();
    };
  });
</script>

{#if status === 'missing'}
  <NotFound {router} />
{:else if status === 'failed'}
  <div class="grid h-full place-items-center p-6 text-center">
    <div>
      <p class="text-muted-foreground" role="alert">{m.app_problem_load()}</p>
      <Button class="mt-4 roomy:min-h-touch" onclick={() => void load()}>{m.app_retry()}</Button>
    </div>
  </div>
{:else if !trip}
  <div class="grid h-full place-items-center p-6">
    <p class="text-muted-foreground" role="status">{m.app_loading()}</p>
  </div>
{:else}
  <div class="h-full min-h-0" data-testid="shared-trip">
    <TripScreen {trip} {files} {locale} {tab} onTab={(next: TripTabName) => (tab = next)} />
  </div>
{/if}
