<!--
  The cards of the part of a chart that was pressed, listed under it: each
  opens its card on the board. An editor of the board can narrow the view
  to them where a filter can say which they are (an option, a person, a
  checkbox); the change is the view's, for everyone, and one undo takes it
  back. The list is announced by its heading, and closes from its own button.
-->
<script lang="ts">
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    title: string;
    cards: { id: string; title: string }[];
    /** Narrows the view to these cards; none where it cannot, or the reader may not. */
    onFilter?: (() => void) | undefined;
    onOpen: (cardId: string) => void;
    onClose: () => void;
  }

  let { title, cards, onFilter, onOpen, onClose }: Props = $props();

  const uid = $props.id();
</script>

<div class="drill" role="region" aria-labelledby="{uid}-title" data-testid="insights-drill">
  <div class="head">
    <h4 id="{uid}-title" class="text-sm font-semibold">{title}</h4>
    <IconButton
      label={m.insights_drill_close()}
      onclick={onClose}
      data-testid="insights-drill-close"
    >
      <XIcon />
    </IconButton>
  </div>
  {#if cards.length === 0}
    <p class="text-sm text-muted-foreground">{m.insights_drill_empty()}</p>
  {:else}
    <ul class="cards">
      {#each cards as card (card.id)}
        <li>
          <button
            type="button"
            class="card"
            data-testid="insights-drill-card"
            onclick={() => {
              onOpen(card.id);
            }}
          >
            {card.title || m['KanbanCard.untitled']()}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if onFilter && cards.length > 0}
    <Button
      variant="outline"
      class="justify-self-start roomy:min-h-touch"
      data-testid="insights-drill-filter"
      onclick={onFilter}
    >
      {m.insights_drill_filter()}
    </Button>
  {/if}
</div>

<style>
  .drill {
    display: grid;
    gap: 0.5rem;
    min-width: 0;
    padding: 0.5rem 0.75rem 0.75rem;
    border-radius: 0.625rem;
    background: var(--muted);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .cards {
    display: grid;
    max-height: 16rem;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .card {
    display: block;
    width: 100%;
    min-height: 2.75rem;
    padding: 0.5rem;
    border-radius: 0.5rem;
    text-align: start;
    overflow-wrap: anywhere;
    color: var(--foreground);
  }
  .card:hover {
    background: var(--accent);
  }
  .card:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
</style>
