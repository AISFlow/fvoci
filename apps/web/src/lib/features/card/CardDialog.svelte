<!--
  The card that is open over a board.

  One dialog in three frames: the whole screen on a compact page, a panel at
  the right on a medium one, a dialog in the middle on an expanded one
  (`cardFrame`, lib/layout/presentation.ts). Only the classes of the dialog
  differ (frame.ts). Nothing inside is put together again when the window
  crosses a stage, so the text being typed, the caret, the focus and the
  scroll position stay; and when the address names another card the dialog
  stays too and only what it shows is replaced.

  The card is an address: closing it is the router's business (`onClose`),
  and so is the back button. This component keeps the board store's open
  card in step with the address, and sends what was written to a card before
  letting go of it.
-->
<script lang="ts">
  import type { Editor as TiptapEditor } from '@tiptap/core';
  import { tick, untrack, type Snippet } from 'svelte';

  import { display } from '$lib/display.svelte.ts';
  import { holdSaveKey } from '$lib/editor/save-key.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { cardFrame } from '$lib/layout/presentation.ts';
  import {
    CARD_DIALOG_WIDTH,
    CARD_PANEL_WIDTH,
    clampWidth,
    maxCardDialogWidth,
    maxCardPanelWidth,
    paneWidths,
  } from '$lib/layout/pane-widths.svelte.ts';
  import PaneResizer from '$lib/layout/PaneResizer.svelte';
  import { page } from '$lib/layout/room.svelte.ts';
  import type { BoardView } from '$lib/logic/wire.ts';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import type { CardStore } from '$lib/state/card.svelte.ts';
  import { whileHere } from '$lib/state/here.ts';
  import * as Dialog from '$lib/ui/dialog/index.js';

  import CardContent from './CardContent.svelte';
  import { FRAME_CLASS } from './frame.ts';

  interface Props {
    board: BoardStore;
    /** The view the card was opened from. */
    view: BoardView | undefined;
    /** The card to show. Undefined: no card is open. */
    cardId: string | undefined;
    /** The address of a card of the board: its link to copy. */
    cardHref: (cardId: string) => string;
    onClose: () => void;
    /** Opens another card of the board from this dialog (sub-card, parent, relation, or copy). */
    onOpenCard?: (cardId: string, options?: { replace?: boolean }) => void;
    /** Extra actions in the card header (e.g. personal timer), supplied by the app shell. */
    headerActions?: Snippet<[CardStore]> | undefined;
    /** The editor of the open card's body was made (for each document). */
    onBodyEditor?: ((cardId: string, editor: TiptapEditor) => void) | undefined;
    /** Opens the academic studio for the open card's body editor. */
    academic?: ((editor: TiptapEditor) => void) | undefined;
    /** Opens the filing comparison studio for the open card's body editor. */
    filing?: ((editor: TiptapEditor) => void) | undefined;
  }

  let {
    board,
    view,
    cardId,
    cardHref,
    onClose,
    onOpenCard,
    headerActions,
    onBodyEditor,
    academic,
    filing,
  }: Props = $props();

  // The store's open card follows the address. A card that is left sends
  // what was written in its body as it leaves the body's room.
  $effect(() => {
    const store = board;
    const id = cardId;
    untrack(() => {
      if (id) void store.showCard(id);
      else store.closeCard();
    });
  });

  // The tab is closed or put away with something not sent: send it while there is time.
  function settleOnLeave(): void {
    void board.openCard?.settleBody();
  }

  function settleWhenHidden(): void {
    if (document.visibilityState === 'hidden') settleOnLeave();
  }

  const card = $derived(board.openCard?.cardId === cardId ? board.openCard : undefined);
  const frame = $derived(
    cardFrame(page.stage, display.resolved.cardOpen, paneWidths.cardPreferredFrame),
  );
  const viewportWidth = $derived(
    page.width || (typeof window === 'undefined' ? 1280 : window.innerWidth),
  );
  const dialogMax = $derived(maxCardDialogWidth(viewportWidth));
  const panelMax = $derived(maxCardPanelWidth(viewportWidth));
  const dialogWidth = $derived(
    clampWidth(paneWidths.cardDialogWidth, CARD_DIALOG_WIDTH.min, dialogMax),
  );
  const panelWidth = $derived(
    clampWidth(paneWidths.cardPanelWidth, CARD_PANEL_WIDTH.min, panelMax),
  );
  const frameStyle = $derived(
    frame === 'dialog'
      ? `--card-dialog-width: ${dialogWidth}px`
      : page.stage === 'expanded' && frame === 'panel'
        ? `--card-panel-width: ${panelWidth}px`
        : undefined,
  );
  const title = $derived(card?.summary?.title || m['KanbanCard.untitled']());
  const hasVisibleTitle = $derived(
    card !== undefined && !card.missing && card.summary !== undefined && !board.canEdit,
  );

  let content = $state<HTMLElement | null>(null);
  /** The card that was shown last, and the card this dialog visit started on, for focus on close. */
  let shown: string | undefined;
  let openedFrom: string | undefined;
  let wasOpen = false;
  $effect(() => {
    if (cardId !== undefined) {
      if (!wasOpen) openedFrom = cardId;
      wasOpen = true;
      shown = cardId;
    } else {
      wasOpen = false;
    }
  });

  // When switching cards inside an already-open dialog (sub-card jump or Back/Forward),
  // `{#key card}` unmounts the previous control; recover focus onto the dialog if it fell to body.
  $effect(() => {
    const current = card;
    if (!current) return;
    void tick().then(() => {
      if (card !== current || !content) return;
      const active = document.activeElement;
      if (active === null || active === document.body) {
        content.focus({ preventScroll: true });
      }
    });
  });

  /** The card whose closing was held back once because what was written in its body had not gone. */
  let held: unknown;

  /**
   * Whether the card may be left, for another card or for the board. What
   * the reader wrote in the body is sent first. When it does not reach the
   * server (no connection, not in the room), or a file is still going up
   * for the body (shown in its place), the card stays open once, so that
   * nothing is lost by a careless tap. Leaving again leaves.
   */
  function canLeaveNow(): boolean {
    const open = card;
    if (!open || held === open) return true;
    return !(open.bodyPending || open.filesGoingUp);
  }

  async function mayLeave(): Promise<boolean> {
    const open = card;
    // Asked before and after the sending: a function, so that the second answer is not taken for the first.
    const unsaved = (): boolean => (open?.bodyPending ?? false) || (open?.filesGoingUp ?? false);
    if (open && unsaved() && held !== open) {
      await open.settleBody();
      if (unsaved() && board.openCard === open) {
        held = open;
        return false;
      }
    }
    return true;
  }

  function close(): void {
    if (canLeaveNow()) {
      onClose();
      return;
    }
    void mayLeave().then((ok) => {
      if (ok) onClose();
    });
  }

  /** Opens another card of this board from the dialog, when this one may be left. */
  async function openOther(otherId: string, options?: { replace?: boolean }): Promise<void> {
    if (await whileHere(board, mayLeave)) onOpenCard?.(otherId, options);
  }

  /**
   * The dialog itself takes the focus, not its first field: a focused field
   * brings up the on-screen keyboard before the card has been read. A card
   * that starts without a title asks for the title itself (CardTitle).
   */
  function focusOnOpen(event: Event): void {
    event.preventDefault();
    if (content && !content.contains(document.activeElement)) content.focus();
  }

  /** The notice of a next card is pressed over the card it was made from: the card stays open. */
  function keepOverNotice(event: Event): void {
    if (event.target instanceof Element && event.target.closest('[data-next-card-toast]')) {
      event.preventDefault();
    }
  }

  function focusBoardCard(id: string | undefined, event: Event): boolean {
    if (id === undefined) return false;
    const viaTitle = document.querySelector<HTMLElement>(`[data-card-return="${CSS.escape(id)}"]`);
    if (viaTitle) {
      event.preventDefault();
      viaTitle.focus({ preventScroll: true });
      return true;
    }
    const onBoard = document.querySelector<HTMLElement>(`[data-card="${CSS.escape(id)}"]`);
    if (!onBoard || onBoard.tabIndex < 0) return false;
    event.preventDefault();
    onBoard.focus();
    return true;
  }

  /** Back to the card on the board: the one shown last, falling back to the one this visit opened from. */
  function focusOnClose(event: Event): void {
    if (focusBoardCard(shown, event)) return;
    if (openedFrom !== shown) focusBoardCard(openedFrom, event);
  }
</script>

<!-- Open, the keys that keep a version of the body save no page anywhere in it. -->
<svelte:window
  onpagehide={settleOnLeave}
  onkeydown={(event: KeyboardEvent) => {
    if (cardId !== undefined) holdSaveKey(event);
  }}
/>
<svelte:document onvisibilitychange={settleWhenHidden} />

<Dialog.Root
  bind:open={
    () => cardId !== undefined,
    (open) => {
      if (!open) close();
    }
  }
>
  <Dialog.Content
    bind:ref={content}
    showCloseButton={false}
    data-testid="card-dialog"
    data-card-dialog
    data-frame={frame}
    style={frameStyle}
    class={['@container/card flex flex-col gap-0 p-0 transition-none', FRAME_CLASS[frame]]}
    onOpenAutoFocus={focusOnOpen}
    onCloseAutoFocus={focusOnClose}
    onInteractOutside={keepOverNotice}
  >
    {#if !hasVisibleTitle}
      <Dialog.Title class="sr-only">{title}</Dialog.Title>
    {/if}
    <Dialog.Description class="sr-only">
      {m.card_location({ board: board.board?.title ?? '', view: view?.title ?? '' })}
    </Dialog.Description>
    <!-- The corners of the frame clip what is in it; the dialog's handles lie outside its edges, clear of the scrollbar. -->
    <div
      data-card-clip
      class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-[inherit] print:overflow-visible"
    >
      {#if card}
        {#key card}
          <CardContent
            {board}
            {view}
            {card}
            {frame}
            {cardHref}
            onClose={close}
            onOpenCard={(otherId: string, options?: { replace?: boolean }) =>
              void openOther(otherId, options)}
            {headerActions}
            {onBodyEditor}
            {academic}
            {filing}
          />
        {/key}
      {/if}
    </div>
    {#if page.stage === 'expanded' && frame === 'dialog'}
      <PaneResizer
        testId="card-resizer-left"
        placement="overlay"
        lineAlign="end"
        class="inset-y-0 right-full z-20"
        label={m.card_resize_left()}
        value={dialogWidth}
        min={CARD_DIALOG_WIDTH.min}
        max={dialogMax}
        dragFactor={-2}
        onChange={(px: number) => {
          paneWidths.setCardDialogWidth(px, viewportWidth);
        }}
        onReset={() => {
          paneWidths.resetCardDialogWidth();
        }}
      />
      <PaneResizer
        testId="card-resizer-right"
        placement="overlay"
        lineAlign="start"
        class="inset-y-0 left-full z-20"
        label={m.card_resize_right()}
        value={dialogWidth}
        min={CARD_DIALOG_WIDTH.min}
        max={dialogMax}
        dragFactor={2}
        onChange={(px: number) => {
          paneWidths.setCardDialogWidth(px, viewportWidth);
        }}
        onReset={() => {
          paneWidths.resetCardDialogWidth();
        }}
      />
    {:else if page.stage === 'expanded' && frame === 'panel'}
      <PaneResizer
        testId="card-panel-resizer"
        placement="overlay"
        lineAlign="start"
        class="inset-y-0 left-0 z-20"
        label={m.card_resize_frame()}
        value={panelWidth}
        min={CARD_PANEL_WIDTH.min}
        max={panelMax}
        dragFactor={-1}
        onChange={(px: number) => {
          paneWidths.setCardPanelWidth(px, viewportWidth);
        }}
        onReset={() => {
          paneWidths.resetCardPanelWidth();
        }}
      />
    {/if}
  </Dialog.Content>
</Dialog.Root>
