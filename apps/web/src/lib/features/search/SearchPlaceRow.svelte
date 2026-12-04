<!--
  A place to go to at once, as an option of the list of the search (a star,
  what was opened last, a board, a wiki, a course, a trip or a diary whose
  title holds what was typed): its mark (`icon`, drawn by who opens the
  search), its title, and the workspace it is in or that it is hidden.

  A link, as a hit is (`SearchHitRow`): a middle click or ⌘/Ctrl and a click
  open it in a new tab; a plain click goes there in this one. The focus stays
  in the field: the row is chosen by `active`.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import type { SearchPlace } from './search-rows.ts';

  interface Props {
    place: SearchPlace;
    id: string;
    active: boolean;
    icon: Snippet<[SearchPlace]> | undefined;
    onGo: () => void;
    onPoint: () => void;
  }

  let { place, id, active, icon, onGo, onPoint }: Props = $props();

  function onclick(event: MouseEvent): void {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
      return;
    }
    event.preventDefault();
    onGo();
  }
</script>

<a
  {id}
  href={place.href}
  role="option"
  tabindex="-1"
  aria-selected={active}
  aria-label={place.label}
  data-search-place={place.id}
  data-section={place.section}
  class={[
    'flex min-h-9 items-center gap-2.5 rounded-md px-2 text-sm outline-none roomy:min-h-touch',
    active && 'bg-accent text-accent-foreground',
  ]}
  {onclick}
  onmousedown={(event: MouseEvent) => {
    event.preventDefault();
  }}
  onpointermove={onPoint}
>
  {@render icon?.(place)}
  <span class="min-w-0 truncate" data-place-title>{place.title}</span>
  {#if place.note}
    <span class="min-w-0 shrink-[2] truncate text-xs text-muted-foreground" data-place-note>
      {place.note}
    </span>
  {/if}
</a>
