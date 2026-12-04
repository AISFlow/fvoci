<!--
  The organization's map service for trips (Google Maps, always through the
  server: a browser never talks to Google), for its administrators: whether
  trips may use it to look places up, measure routes and draw a map picture,
  and an API key of its own, used before the server operator's. A key is
  typed to be stored and never shown again: what is shown of a stored one is
  its last characters (`…abcd`). Removing takes the organization's key and
  its choice away, back to what the server offers.

  What is sent: the places and routes of trips in the organization's shared
  workspaces; of a trip in someone's own space only when its owner turned
  that on for the trip; a diary never.
-->
<script lang="ts">
  import { onMount } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { isBackendError } from '$lib/state/backend.ts';
  import type { OrgGeoChange, OrgGeoSettings } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Switch } from '$lib/ui/switch/index.js';

  interface Props {
    read: () => Promise<OrgGeoSettings>;
    save: (change: OrgGeoChange) => Promise<OrgGeoSettings>;
    remove: () => Promise<OrgGeoSettings>;
  }

  let { read, save, remove }: Props = $props();

  const uid = $props.id();
  let settings = $state.raw<OrgGeoSettings>();
  let enabled = $state(false);
  let apiKey = $state('');
  let busy = $state(false);
  let problem = $state('');
  let notice = $state('');

  function accept(value: OrgGeoSettings): void {
    settings = value;
    enabled = value.enabled;
    apiKey = '';
  }

  function problemOf(error: unknown): string {
    if (!isBackendError(error)) return m.org_geo_failed();
    if (error.reason === 'secret_key_required') return m.org_ai_refused_secret_key();
    if (error.status === 400) return m.org_geo_refused_invalid();
    if (error.status === 404) return m.org_missing();
    return m.org_geo_failed();
  }

  async function run(
    work: () => Promise<void>,
    said: (error: unknown) => string = problemOf,
  ): Promise<void> {
    if (busy) return;
    busy = true;
    problem = '';
    notice = '';
    try {
      await work();
    } catch (error) {
      problem = said(error);
    } finally {
      busy = false;
    }
  }

  /** Reads the settings: at first, and again by `Try again` after a read that failed. */
  function load(): void {
    void run(
      async () => {
        accept(await read());
      },
      (error) =>
        isBackendError(error) && error.status === 404 ? m.org_missing() : m.app_problem_load(),
    );
  }

  onMount(load);

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const key = apiKey.trim();
    void run(async () => {
      accept(await save({ enabled, ...(key ? { apiKey: key } : {}) }));
      notice = m.org_geo_saved();
    });
  }

  function forget(): void {
    void run(async () => {
      accept(await remove());
      notice = m.org_geo_removed();
    });
  }

  const source = $derived(
    settings &&
      {
        org: m.org_geo_source_org,
        operator: m.org_geo_source_operator,
        none: m.org_geo_source_none,
      }[settings.effectiveSource](),
  );
</script>

<section class="flex flex-col gap-3" aria-labelledby="{uid}-heading" data-testid="org-geo">
  <h2 id="{uid}-heading" class="text-base font-semibold">{m.org_geo()}</h2>
  <p class="text-xs text-muted-foreground">{m.org_geo_hint()}</p>
  {#if settings}
    <form class="flex flex-col gap-3 rounded-md border px-3 py-2" onsubmit={submit}>
      <label class="flex items-center gap-3">
        <span class="min-w-0 flex-1">{m.org_geo_enabled()}</span>
        <Switch bind:checked={enabled} disabled={busy} data-testid="org-geo-enabled" />
      </label>
      <div class="grid gap-1">
        <label for="{uid}-key" class="text-sm">{m.org_geo_key()}</label>
        <p class="text-xs text-muted-foreground" data-testid="org-geo-key-state">
          {settings.hasOrgApiKey
            ? m.org_ai_key_stored({ hint: settings.keyHint })
            : m.org_ai_key_none()}
        </p>
        <Input
          id="{uid}-key"
          type="password"
          bind:value={apiKey}
          maxlength={512}
          autocomplete="off"
          spellcheck={false}
          placeholder={m.org_ai_key_new()}
          disabled={busy}
          class="text-base md:text-sm roomy:h-touch"
          data-testid="org-geo-key"
        />
      </div>
      <p class="text-sm" data-testid="org-geo-source">{source}</p>
      <div class="flex flex-wrap gap-2">
        <Button type="submit" class="roomy:min-h-touch" disabled={busy} data-testid="org-geo-save">
          {m.org_ai_save()}
        </Button>
        {#if settings.hasOrgApiKey || settings.updatedAt > 0}
          <Button
            type="button"
            variant="outline"
            class="roomy:min-h-touch"
            disabled={busy}
            data-testid="org-geo-remove"
            onclick={forget}
          >
            {m.org_geo_remove()}
          </Button>
        {/if}
      </div>
    </form>
  {/if}
  {#if problem}
    <p class="text-sm text-destructive" role="alert" data-testid="org-geo-problem">{problem}</p>
    {#if !settings}
      <Button
        variant="outline"
        class="self-start roomy:min-h-touch"
        disabled={busy}
        data-testid="org-geo-retry"
        onclick={load}
      >
        {m.app_retry()}
      </Button>
    {/if}
  {:else if notice}
    <p class="text-sm text-muted-foreground" role="status" data-testid="org-geo-notice">
      {notice}
    </p>
  {/if}
</section>
