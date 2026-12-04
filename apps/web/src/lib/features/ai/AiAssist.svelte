<!--
  The AI assistant of a card, a wiki page, or a course unit ("AI 도우미"): a
  button that opens a panel, shown only where the workspace's organization
  turned it on and has a key (`Assistant.available`). Never put by a diary's
  entry: what it is asked about is a card, a page, or a unit (`AiTarget`), and
  the server sends nothing of a diary.

  The reader picks what to do with the text; one who may only read summarizes,
  one who may edit also has it improved or made a checklist of. The answer
  is shown as it is written, and can be stopped. A suggestion changes nothing:
  it is copied, or, by one who may edit, put at the end of the body
  (`insert`), as their own change. An answer cut short at its length limit
  says so; a rewrite cut short is copied, never put in the body. The panel
  says what is sent, and to whom.
-->
<script lang="ts">
  import CopyIcon from '@lucide/svelte/icons/copy';
  import ListPlusIcon from '@lucide/svelte/icons/list-plus';
  import SparklesIcon from '@lucide/svelte/icons/sparkles';
  import SquareIcon from '@lucide/svelte/icons/square';
  import { onDestroy } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    AI_MAX_PROMPT_CHARS,
    type AiAction,
    type AiAvailability,
    type AiSuggestion,
    type AiTarget,
    type Assistant,
  } from '$lib/state/assistant.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Popover from '$lib/ui/popover/index.js';
  import { Switch } from '$lib/ui/switch/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import { assistProblem } from './ai-problem.ts';
  import { normalizeQuizMarkdown } from './quiz-markdown.ts';

  interface Props {
    assistant: Assistant;
    workspaceId: string;
    target: AiTarget;
    /** The reader may edit the card or the page: every action, and `insert`. */
    canEdit: boolean;
    /** Puts the suggestion at the end of the body; false where the body takes no change now. */
    insert?: ((markdown: string) => Promise<boolean>) | undefined;
  }

  let { assistant, workspaceId, target, canEdit, insert }: Props = $props();

  const uid = $props.id();
  const actions = $derived<AiAction[]>(
    target.kind === 'unit'
      ? canEdit
        ? ['summarize', 'improve', 'checklist', 'quiz']
        : ['summarize', 'quiz']
      : canEdit
        ? ['summarize', 'improve', 'checklist']
        : ['summarize'],
  );
  const LABELS: Record<AiAction, () => string> = {
    summarize: m.ai_assist_summarize,
    improve: m.ai_assist_improve,
    checklist: m.ai_assist_checklist,
    quiz: m.ai_assist_quiz,
  };

  class AvailabilityView {
    state = $state<'checking' | 'retrying' | AiAvailability>('checking');
    open = $state(false);
  }

  let checkingFailed = false;
  let openAfterRetry = false;
  let checkSeq = 0;
  let disposed = false;

  function runAvailabilityCheck(
    view: AvailabilityView,
    client: Assistant,
    wsId: string,
    retrying: boolean,
  ): void {
    const seq = ++checkSeq;
    if (retrying) view.state = 'retrying';
    const query = client.availability
      ? client.availability(wsId)
      : client
          .available(wsId)
          .then((ok): AiAvailability => (ok ? 'available' : 'unavailable'))
          .catch((): AiAvailability => 'failed');
    void query.then((state) => {
      if (
        disposed ||
        seq !== checkSeq ||
        availability !== view ||
        client !== assistant ||
        wsId !== workspaceId
      ) {
        return;
      }
      checkingFailed = state === 'failed';
      view.state = state;
      if (state === 'available' && openAfterRetry) {
        openAfterRetry = false;
        view.open = true;
      } else {
        openAfterRetry = false;
      }
    });
  }

  const availability = $derived.by(() => {
    const client = assistant;
    const wsId = workspaceId;
    checkingFailed = false;
    openAfterRetry = false;
    const view = new AvailabilityView();
    runAvailabilityCheck(view, client, wsId, false);
    return view;
  });

  function retryAvailability(andOpen = false): void {
    if (!checkingFailed) return;
    checkingFailed = false;
    openAfterRetry = andOpen;
    runAvailabilityCheck(availability, assistant, workspaceId, true);
  }

  let prompt = $state('');
  let includeAttachments = $state(true);
  /** What has come of the answer so far. */
  let text = $state('');
  let suggestion = $state.raw<AiSuggestion>();
  /** What the answer being shown was asked for. */
  let answered = $state<AiAction>();
  let problem = $state('');
  let notice = $state('');
  /** The request being answered; aborted by "Stop", by closing the panel, and by going away. */
  let asking = $state.raw<AbortController>();
  let askGeneration = 0;

  function stop(): void {
    asking?.abort();
    asking = undefined;
  }

  // Going away stops what is being written. Another card or page is another of these (`{#key}`).
  onDestroy(() => {
    disposed = true;
    stop();
  });

  /** A rewrite cut short would put half a body after the whole one. */
  const cutRewrite = $derived(suggestion?.truncated === true && answered === 'improve');
  const insertable = $derived(canEdit && insert !== undefined && !cutRewrite);

  async function ask(action: AiAction): Promise<void> {
    stop();
    askGeneration += 1;
    const control = new AbortController();
    asking = control;
    answered = action;
    text = '';
    suggestion = undefined;
    problem = '';
    notice = '';
    try {
      const answer = await assistant.suggest(
        workspaceId,
        { target, action, prompt, includeAttachments },
        (piece: string) => {
          if (asking === control) text += piece;
        },
        control.signal,
      );
      if (asking !== control) return;
      suggestion = answer;
      text = answer.result;
    } catch (error) {
      if (control.signal.aborted) return;
      // What came before a failure is no suggestion: nothing of it is offered.
      text = '';
      problem = assistProblem(error);
    } finally {
      if (asking === control) asking = undefined;
    }
  }

  function suggestionMarkdown(answer: AiSuggestion): string {
    return answered === 'quiz' ? normalizeQuizMarkdown(answer.result) : answer.result;
  }

  async function copy(): Promise<void> {
    if (!suggestion) return;
    const generation = askGeneration;
    try {
      await navigator.clipboard.writeText(suggestionMarkdown(suggestion));
      if (generation === askGeneration) notice = m.ai_assist_copied();
    } catch {
      if (generation === askGeneration) problem = m.ai_refused_failed();
    }
  }

  async function put(): Promise<void> {
    if (!suggestion || !insert) return;
    const generation = askGeneration;
    notice = '';
    problem = '';
    try {
      const inserted = await insert(suggestionMarkdown(suggestion));
      if (generation !== askGeneration) return;
      if (inserted) notice = m.ai_assist_inserted();
      else problem = m.ai_assist_insert_failed();
    } catch {
      // The editor's code did not load, or the editor went away meanwhile.
      if (generation === askGeneration) problem = m.ai_assist_insert_failed();
    }
  }
</script>

<svelte:window
  onfocus={() => {
    retryAvailability(false);
  }}
  ononline={() => {
    retryAvailability(false);
  }}
/>
<svelte:document
  onvisibilitychange={() => {
    if (document.visibilityState === 'visible') retryAvailability(false);
  }}
/>

{#if availability.state === 'available'}
  <Popover.Root
    bind:open={
      () => availability.open,
      (next: boolean) => {
        availability.open = next;
        if (!next) stop();
      }
    }
  >
    <Popover.Trigger>
      {#snippet child({ props }: { props: Record<string, unknown> })}
        <Button
          {...props}
          variant="outline"
          size="sm"
          class="h-8 gap-1.5 px-2 text-xs sm:px-2.5 roomy:min-h-touch"
          data-testid="ai-assist"
        >
          <SparklesIcon class="size-3.5" aria-hidden="true" />
          <span class="hidden sm:inline">{m.ai_assist()}</span>
          <span class="sr-only sm:hidden">{m.ai_assist()}</span>
        </Button>
      {/snippet}
    </Popover.Trigger>
    <Popover.Content
      align="end"
      role="dialog"
      aria-labelledby="{uid}-title"
      data-testid="ai-assist-panel"
      class="flex max-h-[min(36rem,calc(100dvh-4rem))] w-[min(28rem,calc(100vw-1rem-var(--safe-left)-var(--safe-right)))] flex-col gap-3 overflow-y-auto"
    >
      <div>
        <h2 id="{uid}-title" class="font-semibold">{m.ai_assist()}</h2>
        <p class="text-xs text-muted-foreground">{m.ai_assist_note()}</p>
      </div>
      <label class="grid gap-1 text-sm">
        {m.ai_assist_prompt()}
        <Textarea
          bind:value={prompt}
          rows={2}
          maxlength={AI_MAX_PROMPT_CHARS}
          disabled={asking !== undefined}
          class="min-h-12"
          data-testid="ai-assist-prompt"
        />
      </label>
      <label class="flex min-h-8 items-center gap-3 text-sm roomy:min-h-touch">
        <span class="min-w-0 flex-1">{m.ai_assist_include_attachments()}</span>
        <Switch
          checked={includeAttachments}
          disabled={asking !== undefined}
          aria-label={m.ai_assist_include_attachments()}
          data-testid="ai-assist-include-attachments"
          onCheckedChange={(on: boolean) => {
            includeAttachments = on;
          }}
        />
      </label>
      <div class="flex flex-wrap gap-2">
        {#each actions as action (action)}
          <Button
            variant="secondary"
            size="sm"
            class="roomy:min-h-touch"
            disabled={asking !== undefined}
            data-testid="ai-assist-{action}"
            onclick={() => void ask(action)}
          >
            {LABELS[action]()}
          </Button>
        {/each}
      </div>
      {#if asking !== undefined || text !== ''}
        <div
          class="max-h-64 overflow-y-auto rounded-md border bg-muted/40 px-3 py-2 text-sm whitespace-pre-wrap"
          aria-live="polite"
          aria-busy={asking !== undefined}
          data-testid="ai-assist-result"
        >
          {text === '' ? m.ai_assist_working() : text}
        </div>
      {/if}
      {#if asking}
        <Button variant="outline" size="sm" class="self-start roomy:min-h-touch" onclick={stop}>
          <SquareIcon class="size-3 fill-current" aria-hidden="true" />
          {m.ai_assist_stop()}
        </Button>
      {:else if suggestion}
        <div class="flex flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            class="roomy:min-h-touch"
            data-testid="ai-assist-copy"
            onclick={() => void copy()}
          >
            <CopyIcon class="size-3.5" aria-hidden="true" />
            {m.ai_assist_copy()}
          </Button>
          {#if insertable}
            <Button
              variant="outline"
              size="sm"
              class="roomy:min-h-touch"
              data-testid="ai-assist-insert"
              onclick={() => void put()}
            >
              <ListPlusIcon class="size-3.5" aria-hidden="true" />
              {m.ai_assist_insert()}
            </Button>
          {/if}
          {#if suggestion.model}
            <span class="text-xs text-muted-foreground">
              {m.ai_assist_model({ model: suggestion.model })}
            </span>
          {/if}
        </div>
        {#if suggestion.truncated}
          <p class="text-xs text-muted-foreground" data-testid="ai-assist-truncated">
            {m.ai_assist_truncated()}
            {#if cutRewrite && canEdit}{m.ai_assist_truncated_rewrite()}{/if}
          </p>
        {/if}
      {/if}
      {#if problem}
        <p class="text-sm text-destructive" role="alert" data-testid="ai-assist-problem">
          {problem}
        </p>
      {:else if notice}
        <p class="text-sm text-muted-foreground" role="status">{notice}</p>
      {/if}
    </Popover.Content>
  </Popover.Root>
{:else if availability.state === 'failed' || availability.state === 'retrying'}
  {@const retrying = availability.state === 'retrying'}
  <Button
    variant="outline"
    size="sm"
    class={[
      'h-8 gap-1.5 px-2 text-xs sm:px-2.5 roomy:min-h-touch',
      retrying && 'pointer-events-none opacity-60',
    ]}
    data-testid="ai-assist-retry"
    aria-label="{m.ai_assist()} — {retrying ? m.app_loading() : m.app_retry()}"
    aria-busy={retrying ? true : undefined}
    aria-disabled={retrying ? true : undefined}
    onclick={() => {
      retryAvailability(true);
    }}
  >
    <SparklesIcon class="size-3.5" aria-hidden="true" />
    <span class="hidden sm:inline">{retrying ? m.app_loading() : m.app_retry()}</span>
  </Button>
  <span class="sr-only" role="status">{retrying ? m.app_loading() : ''}</span>
{/if}
