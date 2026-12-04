<!--
  The search: a field, the kind to find (all, cards, pages, units, and in the
  reader's own space diary entries; none where bodies are not searched), and
  one list: the places to go to at once (`places`, said by who opens it), then
  what the search of bodies found. In the middle of the page; on a compact
  page it fills the screen.
-->
<script lang="ts">
  import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
  import type { Snippet } from 'svelte';
  import SearchIcon from '@lucide/svelte/icons/search';
  import XIcon from '@lucide/svelte/icons/x';

  import { arrowChoice } from '$lib/components/arrow-choice.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { page } from '$lib/layout/room.svelte.ts';
  import { MAX_SEARCH_CHARS, type SearchHit, type SearchKind } from '$lib/state/content-search.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';

  import { listMove } from './search-keys.ts';
  import {
    activeRow,
    placeSections,
    rowKey,
    searchRows,
    type PlaceSection,
    type SearchPlace,
    type SearchRow,
  } from './search-rows.ts';
  import type { SearchSession, SearchStatus } from './search-session.svelte.ts';
  import SearchHitRow from './SearchHitRow.svelte';
  import SearchPlaceRow from './SearchPlaceRow.svelte';

  interface Props {
    open: boolean;
    session: SearchSession;
    containerOf: (hit: SearchHit) => string;
    hrefOf: (hit: SearchHit) => string;
    onGo: (hit: SearchHit) => void;
    returnTo: () => HTMLElement | undefined;
    withEntries?: boolean;
    locale: string;
    places?: readonly SearchPlace[];
    placesPending?: boolean;
    placeIcon?: Snippet<[SearchPlace]> | undefined;
  }

  let {
    open = $bindable(),
    session,
    containerOf,
    hrefOf,
    onGo,
    returnTo,
    withEntries = false,
    locale,
    places = [],
    placesPending = false,
    placeIcon,
  }: Props = $props();

  const uid = $props.id();
  const listId = `${uid}-list`;
  const optionId = (index: number): string => `${uid}-row-${index}`;

  let field = $state<HTMLInputElement | null>(null);
  let list = $state<HTMLElement | null>(null);
  let chosen = $state<string | undefined>(undefined);
  let went = false;

  const hits = $derived(
    (session.status === 'found' || session.status === 'searching') && session.hits.length > 0
      ? session.hits
      : [],
  );
  const sections = $derived(placeSections(places));
  const rows = $derived(searchRows(places, hits));
  const activeIndex = $derived(activeRow(rows, chosen));
  const listed = $derived(rows.length > 0);
  const compact = $derived(page.stage === 'compact');

  const HEADINGS: Record<PlaceSection, () => string> = {
    favorites: () => m.favorites_search(),
    recent: () => m.favorites_recent(),
    jumps: () => m.search_jumps(),
    more: () => m.search_more_boards(),
  };

  const KINDS = $derived<{ kind: SearchKind | undefined; label: () => string }[]>([
    { kind: undefined, label: () => m.search_kind_all() },
    { kind: 'card', label: () => m.search_kind_cards() },
    { kind: 'page', label: () => m.search_kind_pages() },
    { kind: 'unit', label: () => m.search_kind_units() },
    ...(withEntries ? [{ kind: 'entry' as const, label: () => m.search_kind_entries() }] : []),
  ]);

  const said = $derived.by(() => {
    switch (session.status) {
      case 'searching':
        return m.search_searching();
      case 'found':
      case 'none':
        if (listed) return m.search_found({ count: rows.length });
        // Boards of every workspace still on their way: nothing is found yet, as the list says.
        return placesPending ? m.search_searching() : m.search_none();
      case 'limited':
        return m.search_limited();
      case 'stillLimited':
        return m.search_still_limited();
      case 'unavailable':
        return m.search_unavailable();
      case 'failed':
        return m.search_failed();
      default:
        return '';
    }
  });

  closeOnBack(
    () => open,
    () => {
      open = false;
    },
  );

  function choose(index: number): void {
    const row = rows[index];
    if (!row) return;
    chosen = rowKey(row);
    row.place?.warm?.();
    list?.querySelector(`#${CSS.escape(optionId(index))}`)?.scrollIntoView({ block: 'nearest' });
  }

  /** The pointer is over a row: it is the one chosen. */
  function point(index: number): void {
    const row = rows[index];
    if (!row) return;
    chosen = rowKey(row);
    row.place?.warm?.();
  }

  function go(row: SearchRow): void {
    leaving();
    if (row.place) row.place.go();
    else onGo(row.hit);
  }

  function rowHref(row: SearchRow): string {
    return row.place ? row.place.href : hrefOf(row.hit);
  }

  export function leaving(): void {
    went = true;
  }

  export function focusField(): void {
    field?.focus();
    field?.select();
  }

  const RETRIED: SearchStatus[] = ['unavailable', 'failed', 'stillLimited'];

  /**
   * The places are of the words in the field as they are; the hits shown while
   * newer words are searched for are not: Enter on one of those (or on nothing
   * yet) goes to the first of what the newer words find, once found, and
   * ⌘/Ctrl+Enter opens none of them in a new tab.
   */
  function onkeydown(event: KeyboardEvent): void {
    const move = listMove(event);
    const row = rows[activeIndex];
    const stale = session.status === 'searching' && !row?.place;
    if (move === 'goNewTab' && stale) {
      event.preventDefault();
      return;
    }
    if (move === 'go' && stale) {
      event.preventDefault();
      void session.answered().then((found) => {
        const first = found?.[0];
        if (first && open) go({ hit: first });
      });
      return;
    }
    if (move === undefined || !row) return;
    event.preventDefault();
    if (move === 'next') choose((activeIndex + 1) % rows.length);
    else if (move === 'previous') choose((activeIndex - 1 + rows.length) % rows.length);
    else if (move === 'go') go(row);
    else window.open(rowHref(row), '_blank', 'noopener');
  }
</script>

{#snippet title(text: string)}
  <div class="px-2 pb-0.5 text-xs font-medium text-muted-foreground" aria-hidden="true">
    {text}
  </div>
{/snippet}

<Dialog.Root bind:open>
  <Dialog.Content
    data-testid="search-dialog"
    data-search-dialog
    data-status={session.status}
    data-compact={compact}
    showCloseButton={false}
    class={[
      'flex flex-col gap-3 p-3',
      compact
        ? 'inset-0 h-[calc(100dvh-var(--keyboard))] max-w-none translate-x-0 translate-y-0 rounded-none pt-[calc(var(--safe-top)+0.75rem)] pr-[calc(var(--safe-right)+0.75rem)] pb-(--safe-bottom) pl-[calc(var(--safe-left)+0.75rem)] ring-0 sm:max-w-none'
        : 'top-[12dvh] max-h-[76dvh] translate-y-0 sm:max-w-xl',
    ]}
    onOpenAutoFocus={(event: Event) => {
      event.preventDefault();
      went = false;
      // An opening chooses afresh: not the row chosen when it was last closed.
      chosen = undefined;
      field?.focus();
    }}
    onCloseAutoFocus={(event: Event) => {
      event.preventDefault();
      if (!went) returnTo()?.focus();
    }}
  >
    <Dialog.Title class="sr-only">{m.search_title()}</Dialog.Title>
    {#if compact}
      <Dialog.Close>
        {#snippet child({ props })}
          <Button
            variant="ghost"
            size="icon"
            class="absolute top-[calc(var(--safe-top)+0.75rem)] right-[calc(var(--safe-right)+0.5rem)] z-10 roomy:size-touch"
            {...props}
          >
            <XIcon aria-hidden="true" />
            <span class="sr-only">{m.ui_close()}</span>
          </Button>
        {/snippet}
      </Dialog.Close>
    {/if}
    <Dialog.Description class="sr-only">{m.search_description()}</Dialog.Description>

    <div class={['relative', compact && 'pr-10']}>
      <SearchIcon
        class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
        aria-hidden="true"
      />
      <input
        bind:this={field}
        type="search"
        role="combobox"
        data-testid="search-field"
        aria-label={m.search_field()}
        aria-expanded={listed}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={listed ? optionId(activeIndex) : undefined}
        autocomplete="off"
        spellcheck="false"
        enterkeyhint="go"
        maxlength={MAX_SEARCH_CHARS}
        placeholder={session.searches ? m.search_placeholder() : m.search_placeholder_titles()}
        value={session.query}
        class="h-10 w-full min-w-0 rounded-lg border border-input-border bg-transparent pr-2.5 pl-8.5 text-base outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 roomy:h-touch"
        oninput={(event) => {
          chosen = undefined;
          session.type(event.currentTarget.value);
        }}
        {onkeydown}
      />
    </div>

    {#if session.searches}
      <div
        role="radiogroup"
        aria-label={m.search_kinds()}
        class="flex flex-wrap gap-1"
        data-testid="search-kinds"
        {@attach arrowChoice()}
      >
        {#each KINDS as each (each.kind ?? 'all')}
          <button
            type="button"
            role="radio"
            aria-checked={session.kind === each.kind}
            data-kind={each.kind ?? 'all'}
            class="rounded-full border px-3 py-1 text-xs aria-checked:border-primary aria-checked:bg-primary aria-checked:text-primary-foreground roomy:min-h-touch"
            onclick={() => {
              chosen = undefined;
              session.choose(each.kind);
            }}
          >
            {each.label()}
          </button>
        {/each}
      </div>
    {/if}

    <p class="sr-only" aria-live="polite" data-testid="search-said">{said}</p>

    <div class="min-h-0 flex-1 overflow-y-auto overscroll-contain">
      <div
        bind:this={list}
        id={listId}
        role="listbox"
        aria-label={m.search_results()}
        aria-busy={session.status === 'searching' || placesPending}
        hidden={!listed}
        class="grid gap-2"
      >
        {#each sections as each (each.section)}
          {@const heading = HEADINGS[each.section]()}
          <div
            role="group"
            aria-label={heading}
            class="grid gap-0.5"
            data-testid="search-{each.section}"
          >
            {@render title(heading)}
            {#each each.places as place, at (place.id)}
              {@const index = each.start + at}
              <SearchPlaceRow
                {place}
                id={optionId(index)}
                active={index === activeIndex}
                icon={placeIcon}
                onGo={() => {
                  go({ place });
                }}
                onPoint={() => {
                  point(index);
                }}
              />
            {/each}
          </div>
        {/each}
        {#if hits.length > 0}
          <div
            role="group"
            aria-label={m.search_content()}
            class="grid gap-0.5"
            data-testid="search-hits"
          >
            {#if places.length > 0}{@render title(m.search_content())}{/if}
            {#each hits as hit, at (rowKey({ hit }))}
              {@const index = places.length + at}
              <SearchHitRow
                {hit}
                id={optionId(index)}
                href={hrefOf(hit)}
                container={containerOf(hit)}
                {locale}
                active={index === activeIndex}
                onGo={() => {
                  go({ hit });
                }}
                onPoint={() => {
                  point(index);
                }}
              />
            {/each}
          </div>
        {/if}
      </div>

      {#if session.status === 'empty'}
        <p class="px-2 py-3 text-muted-foreground" data-testid="search-hint">
          {session.searches ? m.search_hint() : m.search_hint_titles()}
        </p>
      {:else if session.status === 'limited'}
        <p class="px-2 py-3 text-muted-foreground" aria-hidden="true">{m.search_limited()}</p>
      {:else if RETRIED.includes(session.status)}
        <div class="grid justify-items-center gap-2 px-2 py-4 text-center">
          <p aria-hidden="true">{said}</p>
          <Button
            variant="outline"
            class="roomy:min-h-touch"
            data-testid="search-retry"
            onclick={() => {
              session.retry();
              field?.focus();
            }}
          >
            <RotateCwIcon aria-hidden="true" />
            {m.app_retry()}
          </Button>
        </div>
      {:else if !listed && (session.status === 'searching' || placesPending)}
        <p class="px-2 py-3 text-muted-foreground" aria-hidden="true">{m.search_searching()}</p>
      {:else if !listed && session.status === 'none'}
        <p class="px-2 py-3 text-muted-foreground" aria-hidden="true">{m.search_none()}</p>
      {/if}
    </div>
  </Dialog.Content>
</Dialog.Root>
