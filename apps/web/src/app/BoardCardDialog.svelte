<!--
  The open card dialog over `BoardPage.svelte`, with its header actions: the
  personal timer, and the AI assistant where the organization has it (never
  on a shared link). The timer is fetched on first card open and kept mounted
  while the board stays open. A suggestion of the assistant is put at the end
  of the card's body through the body's editor, as the reader's own change.
-->
<script lang="ts">
  import type { Editor as TiptapEditor } from '@tiptap/core';

  import AiAssist from '$lib/features/ai/AiAssist.svelte';
  import CardDialog from '$lib/features/card/CardDialog.svelte';
  import type { BoardView } from '$lib/logic/wire.ts';
  import { offersAssistant } from '$lib/state/assistant.ts';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import type { CardStore } from '$lib/state/card.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import { BodyStudios } from './body-studios.ts';
  import BodyStudiosHost from './BodyStudiosHost.svelte';
  import { isSharedRoute, type Router } from './router.svelte.ts';
  import TimeTargetControl from './TimeTargetControl.svelte';

  interface Props {
    workspace: Workspace;
    board: BoardStore;
    view: BoardView;
    router: Router;
    cardId: string | undefined;
    cardHref: (cardId: string) => string;
    onOpenCard: (cardId: string, options?: { replace?: boolean }) => void;
  }

  let { workspace, board, view, router, cardId, cardHref, onOpenCard }: Props = $props();

  /** The editor of the open card's body, once its room's editor is made: not reactive on purpose. */
  let bodyEditor: { cardId: string; editor: TiptapEditor } | undefined;

  /** The studios the card body's `/` opens. */
  const studios = new BodyStudios();

  async function insertInto(cardId: string, markdown: string): Promise<boolean> {
    const held = bodyEditor;
    if (held?.cardId !== cardId) return false;
    // With the editor's code, not with the board's: only who takes a suggestion needs it.
    const { appendMarkdown } = await import('$lib/editor/append-markdown.ts');
    return appendMarkdown(held.editor, markdown);
  }
</script>

<CardDialog
  {board}
  {view}
  {cardHref}
  {cardId}
  {onOpenCard}
  onClose={() => {
    router.closeCard();
  }}
  onBodyEditor={(id: string, editor: TiptapEditor) => {
    bodyEditor = { cardId: id, editor };
    studios.adopt(id, editor);
  }}
  {...studios.slash}
>
  {#snippet headerActions(card: CardStore)}
    {#if !isSharedRoute(router.route) && workspace.backend.time && workspace.me?.id && !board.board?.isTemplate && card.summary && !card.summary.fields.isTemplate && !card.missing}
      <TimeTargetControl
        {workspace}
        workspaceId={board.board?.workspaceId}
        containerId={board.boardId}
        blockId={card.cardId}
        defaultKind="work"
      />
    {/if}
    {@const assistant = workspace.backend.assistant}
    {@const workspaceId = board.board?.workspaceId}
    {#if assistant && workspaceId && offersAssistant(workspace.info) && !isSharedRoute(router.route) && workspace.me?.id && card.summary && !card.missing}
      {#key card.cardId}
        <AiAssist
          {assistant}
          {workspaceId}
          target={{ kind: 'card', boardId: board.boardId, cardId: card.cardId }}
          canEdit={board.canEdit}
          insert={(markdown: string) => insertInto(card.cardId, markdown)}
        />
      {/key}
    {/if}
  {/snippet}
</CardDialog>

<BodyStudiosHost {studios} />
