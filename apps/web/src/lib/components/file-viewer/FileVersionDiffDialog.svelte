<!--
  Lazy-loaded modal dialog comparing plain-text changes between any two kept
  versions of a document attachment (.hwp, .hwpx, .docx, .doc).

  Uses an AbortController plus monotonic generation token so switching
  versions or closing the dialog always ignores late/stale responses.
  Styling uses theme tokens exclusively (--diff-*, --code-*) and wraps long
  lines so 390px mobile viewports never overflow horizontally.
-->
<script lang="ts">
  import ArrowLeftRightIcon from '@lucide/svelte/icons/arrow-left-right';
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import type {
    FileVersion,
    FileVersionDiff,
    FileVersionDiffLineKind,
  } from '$lib/file-viewer/versions.svelte.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { page } from '$lib/layout/room.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';

  interface Props {
    open: boolean;
    versions: readonly FileVersion[];
    fileName?: string | undefined;
    fromVersion: number;
    toVersion: number;
    loadDiff: (
      fromVersion: number,
      toVersion: number,
      signal?: AbortSignal,
    ) => Promise<FileVersionDiff>;
  }

  let {
    open = $bindable(),
    versions,
    fileName,
    fromVersion = $bindable(),
    toVersion = $bindable(),
    loadDiff,
  }: Props = $props();

  const uid = $props.id();
  const compact = $derived(page.stage === 'compact');

  let retryTick = $state(0);

  /**
   * Self-contained reactive request session for one `(fromVersion, toVersion)` fetch.
   * Each reactive parameter change derives a fresh instance while `$effect` teardown
   * aborts and closes the previous one, so stale responses never reach the UI and no
   * `$state` is mutated inside an `$effect`.
   */
  class DiffFetch {
    status = $state<'loading' | 'ready' | 'failed'>('loading');
    diff = $state.raw<FileVersionDiff>();
    readonly #controller = new AbortController();
    #closed = false;

    constructor(from: number, to: number, fetcher: Props['loadDiff']) {
      void fetcher(from, to, this.#controller.signal).then(
        (result) => {
          if (this.#closed || this.#controller.signal.aborted) return;
          this.diff = result;
          this.status = 'ready';
        },
        () => {
          if (this.#closed || this.#controller.signal.aborted) return;
          this.diff = undefined;
          this.status = 'failed';
        },
      );
    }

    close(): void {
      this.#closed = true;
      this.#controller.abort();
    }
  }

  /** Versions sorted ascending so selectors read naturally from oldest to newest. */
  const orderedVersions = $derived([...versions].sort((a, b) => a.version - b.version));

  const activeFetch = $derived.by(() => {
    const attempt = retryTick;
    if (!open || attempt < 0) return undefined;
    return new DiffFetch(fromVersion, toVersion, loadDiff);
  });

  $effect(() => {
    const current = activeFetch;
    return () => {
      current?.close();
    };
  });

  const status = $derived(activeFetch?.status ?? 'idle');
  const diff = $derived(activeFetch?.diff);

  function swapVersions(): void {
    const prevFrom = fromVersion;
    fromVersion = toVersion;
    toVersion = prevFrom;
  }

  function handleFromChange(event: Event): void {
    const value = Number((event.currentTarget as HTMLSelectElement).value);
    if (Number.isInteger(value) && value > 0) fromVersion = value;
  }

  function handleToChange(event: Event): void {
    const value = Number((event.currentTarget as HTMLSelectElement).value);
    if (Number.isInteger(value) && value > 0) toVersion = value;
  }

  function lineClass(kind: FileVersionDiffLineKind): string {
    switch (kind) {
      case 'added':
        return 'diff-line-added';
      case 'removed':
        return 'diff-line-removed';
      default:
        return 'diff-line-equal';
    }
  }

  function markerClass(kind: FileVersionDiffLineKind): string {
    switch (kind) {
      case 'added':
        return 'diff-marker-added';
      case 'removed':
        return 'diff-marker-removed';
      default:
        return 'text-muted-foreground';
    }
  }

  function markerSymbol(kind: FileVersionDiffLineKind): string {
    switch (kind) {
      case 'added':
        return '+';
      case 'removed':
        return '-';
      default:
        return ' ';
    }
  }

  function lineLabel(kind: FileVersionDiffLineKind): string {
    switch (kind) {
      case 'added':
        return m.file_version_diff_added_label();
      case 'removed':
        return m.file_version_diff_removed_label();
      default:
        return m.file_version_diff_context_label();
    }
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    showCloseButton={false}
    data-testid="file-version-diff-dialog"
    class={[
      'flex min-w-0 flex-col gap-0 overflow-hidden bg-background p-0',
      compact
        ? 'top-0 left-0 h-dvh w-full max-w-none translate-x-0 translate-y-0 rounded-none pt-(--safe-top) pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) ring-0 sm:max-w-none'
        : 'h-[min(calc(100dvh-4rem),52rem)] max-w-[min(56rem,calc(100%-2rem))] sm:max-w-[min(56rem,calc(100%-2rem))]',
    ]}
  >
    <header class="flex min-h-12 min-w-0 items-center gap-2 border-b py-1.5 pr-1.5 pl-4">
      <div class="min-w-0 flex-1">
        <Dialog.Title class="truncate text-base font-semibold">
          {m.file_version_diff_title()}
        </Dialog.Title>
        {#if fileName}
          <p class="truncate text-xs text-muted-foreground">{fileName}</p>
        {/if}
        <Dialog.Description class="sr-only">
          {m.file_version_diff_description()}
        </Dialog.Description>
      </div>
      <IconButton
        label={m.ui_close()}
        data-testid="file-version-diff-close"
        onclick={() => {
          open = false;
        }}
      >
        <XIcon aria-hidden="true" />
      </IconButton>
    </header>

    <div
      class="flex min-w-0 flex-wrap items-end gap-2 border-b bg-muted/40 px-3 py-2.5 sm:px-4"
      data-testid="file-version-diff-controls"
    >
      <div class="grid min-w-0 flex-1 basis-32 gap-1">
        <label for="{uid}-from" class="text-xs font-medium text-muted-foreground">
          {m.file_version_diff_from()}
        </label>
        <select
          id="{uid}-from"
          class="h-9 w-full max-w-full min-w-0 rounded-lg border border-input-border bg-transparent pr-8 pl-2.5 text-base text-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none dark:bg-input/30 fine:md:text-sm roomy:min-h-touch"
          value={String(fromVersion)}
          data-testid="file-version-diff-from"
          onchange={handleFromChange}
        >
          {#each orderedVersions as version (version.version)}
            <option value={String(version.version)}>
              {m.file_version_number({ version: version.version })}
            </option>
          {/each}
        </select>
      </div>

      <IconButton
        label={m.file_version_diff_swap()}
        class="shrink-0"
        data-testid="file-version-diff-swap"
        onclick={swapVersions}
      >
        <ArrowLeftRightIcon aria-hidden="true" />
      </IconButton>

      <div class="grid min-w-0 flex-1 basis-32 gap-1">
        <label for="{uid}-to" class="text-xs font-medium text-muted-foreground">
          {m.file_version_diff_to()}
        </label>
        <select
          id="{uid}-to"
          class="h-9 w-full max-w-full min-w-0 rounded-lg border border-input-border bg-transparent pr-8 pl-2.5 text-base text-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none dark:bg-input/30 fine:md:text-sm roomy:min-h-touch"
          value={String(toVersion)}
          data-testid="file-version-diff-to"
          onchange={handleToChange}
        >
          {#each orderedVersions as version (version.version)}
            <option value={String(version.version)}>
              {m.file_version_number({ version: version.version })}
            </option>
          {/each}
        </select>
      </div>

      {#if status === 'ready' && diff?.supported}
        <p
          class="flex shrink-0 items-center gap-2 rounded-md border bg-background px-2.5 py-1 text-xs font-medium tabular-nums"
          data-testid="file-version-diff-summary"
        >
          <span class="sr-only">
            {m.file_version_diff_summary({
              added: diff.addedLines,
              removed: diff.removedLines,
            })}
          </span>
          <span aria-hidden="true" class="diff-marker-added">+{diff.addedLines}</span>
          <span aria-hidden="true" class="diff-marker-removed">-{diff.removedLines}</span>
        </p>
      {/if}
    </div>

    {#if status === 'ready' && diff?.truncated}
      <p
        class="border-b bg-muted px-4 py-2 text-xs text-muted-foreground"
        role="status"
        data-testid="file-version-diff-truncated"
      >
        {m.file_version_diff_truncated()}
      </p>
    {/if}

    <div
      class="min-h-0 min-w-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain p-3 sm:p-4"
      data-testid="file-version-diff-body"
    >
      {#if status === 'loading'}
        <p class="py-8 text-center text-sm text-muted-foreground" role="status">
          {m.file_version_diff_loading()}
        </p>
      {:else if status === 'failed'}
        <div class="grid justify-items-start gap-2 py-4" role="alert">
          <p class="text-sm">{m.file_version_diff_failed()}</p>
          <Button
            variant="outline"
            class="roomy:min-h-touch"
            data-testid="file-version-diff-retry"
            onclick={() => {
              retryTick += 1;
            }}
          >
            {m.app_retry()}
          </Button>
        </div>
      {:else if status === 'ready' && diff}
        {#if !diff.supported}
          <p
            class="py-8 text-center text-sm text-muted-foreground"
            role="status"
            data-testid="file-version-diff-unsupported"
          >
            {m.file_version_diff_unsupported()}
          </p>
        {:else if diff.hunks.length === 0}
          <p
            class="py-8 text-center text-sm text-muted-foreground"
            role="status"
            data-testid="file-version-diff-empty"
          >
            {diff.truncated ? m.file_version_diff_empty_truncated() : m.file_version_diff_empty()}
          </p>
        {:else}
          <div class="grid min-w-0 grid-cols-1 gap-3" data-testid="file-version-diff-hunks">
            {#each diff.hunks as hunk (`${hunk.fromStart}:${hunk.fromCount}:${hunk.toStart}:${hunk.toCount}`)}
              <section
                class="min-w-0 overflow-hidden rounded-md border"
                data-testid="file-version-diff-hunk"
              >
                <h3 class="border-b bg-muted px-2.5 py-1 text-xs font-medium text-muted-foreground">
                  {m.file_version_diff_hunk({
                    fromStart: hunk.fromStart,
                    toStart: hunk.toStart,
                  })}
                </h3>
                <ol class="grid min-w-0 grid-cols-1 divide-y divide-border/40">
                  {#each hunk.lines as line (`${line.kind}:${line.fromLine ?? 'x'}:${line.toLine ?? 'x'}`)}
                    <li
                      class={[
                        'flex min-w-0 items-start gap-1.5 px-2 py-1 font-mono text-xs leading-relaxed',
                        lineClass(line.kind),
                      ]}
                      data-diff-kind={line.kind}
                      data-testid="file-version-diff-line"
                    >
                      <span
                        class="min-w-9 shrink-0 text-right text-muted-foreground tabular-nums select-none"
                        aria-hidden="true"
                      >
                        {line.fromLine ?? ''}
                      </span>
                      <span
                        class="min-w-9 shrink-0 text-right text-muted-foreground tabular-nums select-none"
                        aria-hidden="true"
                      >
                        {line.toLine ?? ''}
                      </span>
                      <span
                        class={[
                          'w-3 shrink-0 text-center font-semibold select-none',
                          markerClass(line.kind),
                        ]}
                        aria-hidden="true"
                      >
                        {markerSymbol(line.kind)}
                      </span>
                      <span class="sr-only">{lineLabel(line.kind)}: </span>
                      <span class="min-w-0 flex-1 break-words whitespace-pre-wrap">
                        {line.text}
                      </span>
                    </li>
                  {/each}
                </ol>
              </section>
            {/each}
          </div>
        {/if}
      {/if}
    </div>
  </Dialog.Content>
</Dialog.Root>

<style>
  .diff-line-added {
    background-color: var(--diff-added);
    border-inline-start: 3px solid var(--diff-added-line);
  }

  .diff-line-removed {
    background-color: var(--diff-removed);
    border-inline-start: 3px dashed var(--diff-removed-line);
  }

  .diff-line-equal {
    border-inline-start: 3px solid transparent;
  }

  .diff-marker-added {
    color: var(--code-added);
  }

  .diff-marker-removed {
    color: var(--code-removed);
  }
</style>
