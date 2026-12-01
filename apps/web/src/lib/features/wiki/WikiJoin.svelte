<!--
  The bar above an open wiki, open board, or open course the reader is no member
  of: they read it as it is, and join (or enroll in) it here, with the role the
  container gives whoever joins it (`minimumRole`).
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { MemberRole } from '$lib/logic/wire.ts';
  import { Button } from '$lib/ui/button/index.js';

  type JoinKind = 'wiki' | 'board' | 'course';

  interface Props {
    joining: boolean;
    /** The role joining gives: the container's `minimumRole`. */
    role?: MemberRole | undefined;
    kind?: JoinKind;
    /** Joins; the container is then read again, for the role joined with. */
    onJoin: () => void;
  }

  let { joining, role, kind = 'wiki', onJoin }: Props = $props();

  function assertNeverJoinKind(value: never): never {
    throw new Error(`unexpected join kind: ${String(value)}`);
  }

  const uid = $props.id();
  const ROLE_LABELS = {
    commenter: () => m['BoardMember.roleCommenter'](),
    viewer: () => m['BoardMember.roleViewer'](),
  };
  const copy = $derived.by(() => {
    switch (kind) {
      case 'wiki':
        return {
          testId: 'wiki-join',
          buttonLabel: m.wiki_join(),
          hint:
            role === 'commenter' || role === 'viewer'
              ? m.wiki_join_hint_as({ role: ROLE_LABELS[role]() })
              : m.wiki_join_hint(),
        };
      case 'board':
        return {
          testId: 'board-join',
          buttonLabel: m.board_join(),
          hint:
            role === 'commenter' || role === 'viewer'
              ? m.board_join_hint_as({ role: ROLE_LABELS[role]() })
              : m.board_join_hint(),
        };
      case 'course':
        return {
          testId: 'course-join',
          buttonLabel: m.course_join(),
          hint: m.course_join_hint(),
        };
      default:
        return assertNeverJoinKind(kind);
    }
  });
</script>

<div
  class="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b bg-muted px-3 py-2"
  data-testid={copy.testId}
>
  <p id="{uid}-hint" class="min-w-0 flex-1 text-sm text-muted-foreground">{copy.hint}</p>
  <Button
    size="sm"
    class="roomy:min-h-touch"
    aria-describedby="{uid}-hint"
    aria-disabled={joining}
    aria-busy={joining}
    onclick={() => {
      if (!joining) onJoin();
    }}
  >
    {copy.buttonLabel}
  </Button>
</div>
