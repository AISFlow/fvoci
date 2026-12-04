<!--
  Warm getting-started card shown on `/today` when an account has zero due
  cards, units, reviews, meetings, and zero diaries yet. Offers one-click CTAs
  to start the private 3-year diary or open the active workspace.
-->
<script lang="ts">
  import FolderKanbanIcon from '@lucide/svelte/icons/folder-kanban';
  import NotebookPenIcon from '@lucide/svelte/icons/notebook-pen';
  import SunIcon from '@lucide/svelte/icons/sun';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    canStartDiary: boolean;
    startingDiary: boolean;
    hasWorkspace: boolean;
    onStartDiary: () => void;
    onOpenWorkspace: () => void;
  }

  let { canStartDiary, startingDiary, hasWorkspace, onStartDiary, onOpenWorkspace }: Props =
    $props();
</script>

<div
  class="flex flex-col items-center gap-3 rounded-xl border border-dashed bg-muted/20 px-5 py-10 text-center"
  data-testid="today-hub-empty"
  data-welcome=""
>
  <SunIcon class="size-8 text-muted-foreground" aria-hidden="true" />
  <p class="text-base font-semibold text-foreground">{m.today_hub_welcome_title()}</p>
  <p class="max-w-md text-sm text-muted-foreground">{m.today_hub_welcome_body()}</p>
  <div class="mt-1 flex flex-wrap items-center justify-center gap-2" data-print-hide>
    {#if canStartDiary}
      <Button
        size="sm"
        disabled={startingDiary}
        class="gap-1.5 roomy:min-h-touch"
        data-testid="today-hub-start-diary"
        onclick={onStartDiary}
      >
        <NotebookPenIcon class="size-4" aria-hidden="true" />
        {m.today_hub_welcome_start_diary()}
      </Button>
    {/if}
    {#if hasWorkspace}
      <Button
        variant="outline"
        size="sm"
        class="gap-1.5 roomy:min-h-touch"
        data-testid="today-hub-open-workspace"
        onclick={onOpenWorkspace}
      >
        <FolderKanbanIcon class="size-4" aria-hidden="true" />
        {m.today_hub_welcome_open_workspace()}
      </Button>
    {/if}
  </div>
</div>
