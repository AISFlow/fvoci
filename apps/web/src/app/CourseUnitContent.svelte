<!--
  The content column of an open course unit: its collaborative body (with `[[`
  references and ⌘S manual versions), backlinks ("What links to this unit"),
  and comments (read-only for unjoined readers of an open course).
-->
<script lang="ts">
  import PlusIcon from '@lucide/svelte/icons/plus';
  import type { Editor as TiptapEditor } from '@tiptap/core';
  import type { Attachment } from 'svelte/attachments';

  import { bodyReferences } from '$lib/features/card/body-references.ts';
  import { keepVersion, unitVersions } from '$lib/features/card/body-versions.svelte.ts';
  import CardBacklinks from '$lib/features/card/CardBacklinks.svelte';
  import CardBody from '$lib/features/card/CardBody.svelte';
  import CardComments from '$lib/features/card/CardComments.svelte';
  import CommentReactions from '$lib/features/card/CommentReactions.svelte';
  import CommentComposer from '$lib/features/card/CommentComposer.svelte';
  import UnitLessonFooter from '$lib/features/course/UnitLessonFooter.svelte';
  import UnitNotesPanel from '$lib/features/course/UnitNotesPanel.svelte';
  import UnitReviewsPanel from '$lib/features/course/UnitReviewsPanel.svelte';
  import type { UnitOpenings } from '$lib/features/course/unit-openings.svelte.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { CourseStore } from '$lib/state/course.svelte.ts';
  import { embeddedBoards } from '$lib/state/embedded-board.svelte.ts';
  import { courseReviews } from '$lib/state/unit-reviews.svelte.ts';
  import type { UnitStore } from '$lib/state/unit.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    workspace: Workspace;
    store: CourseStore;
    unit: UnitStore;
    /** What the unit's menu opens below its head: a review planned here. */
    openings: UnitOpenings;
    outlined: Attachment<HTMLElement>;
    /** The room's body editor once created (used to append AI suggestions). */
    onEditor?: ((editor: TiptapEditor) => void) | undefined;
    /** Builds href for stepping to previous/next unit in outline order. */
    unitHref?: ((unitId: string) => string) | undefined;
    /** Navigates to previous/next unit in outline order. */
    onOpenUnit?: ((unitId: string) => void) | undefined;
  }

  let { workspace, store, unit, openings, outlined, onEditor, unitHref, onOpenUnit }: Props =
    $props();

  let startedNoteFor = $state<string | undefined>(undefined);
  const reviewStore = $derived(courseReviews(store));
  const unitNotes = $derived(reviewStore.notesUnitId === unit.unitId ? reviewStore.notes : []);
  const notesExpanded = $derived(
    unitNotes.length > 0 || startedNoteFor === unit.unitId || reviewStore.notesStatus === 'failed',
  );
</script>

<div {@attach outlined}>
  <CardBody
    container={store}
    card={unit}
    of="unit"
    testId="unit-body"
    references={bodyReferences(store, unit.unitId)}
    boardViews={embeddedBoards(workspace).host}
    keep={() => keepVersion(unitVersions(unit))}
    {onEditor}
  />
</div>
{#if unit.status === 'ready'}
  <div
    class="flex flex-wrap items-center gap-2 empty:hidden"
    data-testid="unit-footer-actions"
    data-print-hide
  >
    <CommentReactions
      reactions={unit.comments}
      blockId={unit.unitId}
    />{#if store.canTrackProgress && !notesExpanded}<Button
        variant="ghost"
        size="sm"
        class="text-muted-foreground roomy:min-h-touch"
        data-testid="unit-notes-add"
        onclick={() => {
          startedNoteFor = unit.unitId;
        }}
      >
        <PlusIcon class="size-3.5" aria-hidden="true" />{m.unit_notes_submit()}
      </Button>{/if}
  </div>
  <UnitReviewsPanel course={store} unitId={unit.unitId} {openings} />
  <UnitNotesPanel
    course={store}
    unitId={unit.unitId}
    bind:startedFor={startedNoteFor}
    hideCollapsedTrigger
  />
{/if}
<CardBacklinks {workspace} blockId={unit.unitId} of="unit" heading="h2" />
{#if unit.status === 'ready' && unit.comments.status === 'ready'}
  <CardComments
    board={unit.comments}
    card={unit.comments}
    reactions={unit.comments}
    readVersions={(commentId: string) => unit.comments.commentVersions(commentId)}
    heading="h2"
  />
  {#if unit.comments.canComment}
    <CommentComposer
      board={unit.comments}
      card={unit.comments}
      draftKey={unit.unitId}
      placement="inline"
    />
  {/if}
{:else if unit.comments.status === 'failed'}
  <div class="flex flex-wrap items-center gap-2 border-t pt-5" role="alert" data-print-hide>
    <p class="text-muted-foreground">{m.app_problem_load()}</p>
    <Button variant="outline" onclick={() => void unit.comments.reread()}>
      {m.app_retry()}
    </Button>
  </div>
{/if}
{#if unit.status === 'ready'}
  <UnitLessonFooter course={store} unitId={unit.unitId} {unitHref} {onOpenUnit} />
{/if}
