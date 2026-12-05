<!--
  Reads a spreadsheet (.csv, .tsv, .xlsx) into cards, from "…" of a view of
  a board its reader may edit. Two ways, switched at its head: add the rows
  to this board as cards, one step of the history (⌘Z takes them all back),
  or make a new board of them, which is then opened. The file is read for a
  preview as soon as it is chosen (again for another sheet of a workbook):
  its first rows, how many there are, what each column is inferred as, which
  the reader can change. Where the server changed or left out something of
  the rows as it made the cards, the dialog says what before it closes (a
  new board opens as it closes). Loaded on first open (`LazyDialog`): the
  board page carries none of it.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import { whileHere } from '$lib/state/here.ts';
  import {
    importSpreadsheetBoard,
    importSpreadsheetCards,
    previewSpreadsheet,
  } from '$lib/state/spreadsheet-import.ts';
  import type {
    SpreadsheetPreview,
    SpreadsheetWarning,
  } from '$lib/state/spreadsheet-import-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import ColumnMappings from './ColumnMappings.svelte';
  import ImportResult from './ImportResult.svelte';
  import SheetPreview from './SheetPreview.svelte';
  import {
    fileStemOf,
    importErrorText,
    initialRows,
    mappingsOf,
    rowsForMode,
    rowsProblem,
    SPREADSHEET_ACCEPT,
    type ColumnRow,
    type ImportMode,
  } from './spreadsheet-mapping.ts';

  interface Props {
    open: boolean;
    board: BoardStore;
    /** Opens a board made of a sheet, at its table; left out, the board is filed and not opened. */
    onOpenBoard?: ((boardId: string, viewId: string) => void) | undefined;
  }

  let { open = $bindable(), board, onOpenBoard }: Props = $props();

  const uid = $props.id();
  /** A board a finished import made, and the view to open it at. */
  interface Made {
    boardId: string;
    viewId: string;
  }
  /** What `opening` is reset to when the board the dialog is open over changes. */
  const none = (_over: BoardStore): Made | undefined => undefined;
  /**
   * One per opening and per board it is open over: what was chosen in the last
   * one does not come back, and what was read for one board (its preview, how
   * its columns are mapped, a refusal) is never added to another.
   */
  const session = $derived(open ? { boardId: board.boardId } : undefined);
  let mode = $derived<ImportMode>(session ? 'append' : 'append');
  let file = $derived<File | undefined>(session ? undefined : undefined);
  let preview = $derived<SpreadsheetPreview | undefined>(session ? undefined : undefined);
  let rows = $derived<ColumnRow[]>(session ? [] : []);
  let boardTitle = $derived(session ? '' : '');
  let reading = $derived<symbol | undefined>(session ? undefined : undefined);
  let submitting = $derived<symbol | undefined>(session ? undefined : undefined);
  let errorText = $derived<string | undefined>(session ? undefined : undefined);
  /** An import done with notes of what it changed or left out, shown in place of the form. */
  let finished = $derived<{ count: number; warnings: readonly SpreadsheetWarning[] } | undefined>(
    session ? undefined : undefined,
  );
  /**
   * The board a finished import made, opened as the dialog closes, however it
   * closes. Nothing shows it, and it outlives the opening's state, which the
   * closing resets: it is of the board the dialog was open over, and goes (as
   * the rest does) when the dialog is shown another, so that closing it there
   * does not open a board that was made from the first.
   */
  let opening = $derived(none(board));

  const busy = $derived(reading !== undefined || submitting !== undefined);
  const properties = $derived(board.board?.cardProperties ?? []);
  const problem = $derived(preview ? rowsProblem(rows) : undefined);
  const canSubmit = $derived(
    file !== undefined &&
      preview !== undefined &&
      problem === undefined &&
      !busy &&
      (mode === 'append' || boardTitle.trim() !== ''),
  );
  const SELECT =
    'h-9 w-full rounded-md border border-input bg-background px-3 text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 md:text-sm roomy:min-h-touch';

  /** Whether an answer is still the one waited for, in the opening it was asked in. */
  function current(attempt: symbol, asked: object | undefined, target: BoardStore): boolean {
    return (
      open &&
      session === asked &&
      board === target &&
      (reading === attempt || submitting === attempt)
    );
  }

  /**
   * Reads `sheet` of the file (its first with cells where left out) into the
   * preview; whether it did. A sheet of the same file that cannot be read
   * leaves the preview of the one read before, its picker with it.
   */
  async function read(chosen: File, sheet: string | undefined): Promise<boolean> {
    const [attempt, asked, target, appending] = [Symbol('read'), session, board, mode === 'append'];
    [reading, errorText] = [attempt, undefined];
    const ask = () =>
      previewSpreadsheet(target.workspace, chosen, {
        ...(sheet === undefined ? {} : { sheet }),
        ...(appending ? { boardId: target.boardId } : {}),
      });
    try {
      // A preview for adding rows is the board's to give to one who may manage its cards: of an
      // open board they have not joined, the first write joins it, and this is the first.
      const read = await whileHere(target, () => (appending ? target.writeJoined(ask) : ask()));
      if (!read || !current(attempt, asked, target)) return false;
      preview = read;
      rows = initialRows(read, properties, mode);
      return true;
    } catch (error) {
      if (!current(attempt, asked, target)) return false;
      if (sheet === undefined) [preview, rows] = [undefined, []];
      errorText = importErrorText(error);
      return false;
    } finally {
      if (reading === attempt) reading = undefined;
    }
  }

  /** Opens the board a finished import made, once. */
  function leave(): void {
    const made = opening;
    opening = undefined;
    if (made) onOpenBoard?.(made.boardId, made.viewId);
  }

  function onFileChange(event: Event): void {
    const chosen = (event.currentTarget as HTMLInputElement).files?.[0];
    [file, preview, rows, errorText] = [chosen, undefined, [], undefined];
    if (!chosen) return;
    boardTitle = fileStemOf(chosen.name);
    void read(chosen, undefined);
  }

  function switchMode(next: ImportMode): void {
    if (next === mode || busy) return;
    mode = next;
    errorText = undefined;
    if (preview) rows = rowsForMode(rows, preview, properties, next);
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const [chosen, read] = [file, preview];
    if (!chosen || !read || !canSubmit) return;
    const [attempt, asked, target] = [Symbol('import'), session, board];
    [submitting, errorText] = [attempt, undefined];
    const options = { sheet: read.selectedSheet, columns: mappingsOf(rows) };
    try {
      if (mode === 'append') {
        const added = await whileHere(target, () =>
          importSpreadsheetCards(target, chosen, options),
        );
        if (!added || !current(attempt, asked, target)) return;
        if (added.warnings.length > 0)
          finished = { count: added.importedCount, warnings: added.warnings };
        else open = false;
        return;
      }
      const title = boardTitle.trim();
      const made = await whileHere(target.workspace, () =>
        importSpreadsheetBoard(target.workspace, chosen, { ...options, boardTitle: title }),
      );
      if (!made || !current(attempt, asked, target)) return;
      opening = { boardId: made.boardId, viewId: made.viewId };
      if (made.warnings.length > 0) {
        finished = { count: made.importedCount, warnings: made.warnings };
        return;
      }
      open = false;
      leave();
    } catch (error) {
      if (current(attempt, asked, target)) errorText = importErrorText(error);
    } finally {
      if (submitting === attempt) submitting = undefined;
    }
  }
</script>

<Dialog.Root
  bind:open
  onOpenChange={(next: boolean) => {
    if (!next) leave();
  }}
>
  <Dialog.Content
    class="max-h-[calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom)-var(--keyboard))] overflow-x-hidden overflow-y-auto sm:max-w-2xl"
    data-testid="import-spreadsheet-dialog"
    showCloseButton={submitting === undefined}
    onEscapeKeydown={(event: KeyboardEvent) => {
      if (submitting) event.preventDefault();
    }}
    onInteractOutside={(event: Event) => {
      if (submitting) event.preventDefault();
    }}
  >
    {#if finished}
      <ImportResult
        count={finished.count}
        warnings={finished.warnings}
        onDone={() => {
          open = false;
          leave();
        }}
      />
    {:else}
      <form class="grid min-w-0 gap-4" onsubmit={(event: SubmitEvent) => void submit(event)}>
        <Dialog.Header>
          <Dialog.Title>{m.board_import_title()}</Dialog.Title>
          <Dialog.Description>{m.board_import_description()}</Dialog.Description>
        </Dialog.Header>

        <div
          role="radiogroup"
          aria-label={m.board_import_mode_label()}
          class="grid grid-cols-2 gap-1 rounded-lg bg-muted p-1"
        >
          {#each [{ value: 'append', label: m.board_import_mode_append() }, { value: 'new', label: m.board_import_mode_new() }] as const as choice (choice.value)}
            <label
              class={[
                'relative flex min-h-9 cursor-pointer items-center justify-center rounded-md px-2 text-center text-sm font-medium roomy:min-h-touch',
                'has-focus-visible:ring-[3px] has-focus-visible:ring-ring/50',
                mode === choice.value
                  ? 'bg-background text-foreground shadow-sm'
                  : 'text-muted-foreground',
              ]}
            >
              <input
                type="radio"
                class="sr-only"
                name="{uid}-mode"
                value={choice.value}
                checked={mode === choice.value}
                disabled={busy}
                data-testid="import-spreadsheet-mode-{choice.value}"
                onchange={() => {
                  switchMode(choice.value);
                }}
              />
              {choice.label}
            </label>
          {/each}
        </div>

        <div class="grid min-w-0 gap-1.5">
          <Label for="{uid}-file">{m.board_import_file_label()}</Label>
          <input
            id="{uid}-file"
            type="file"
            accept={SPREADSHEET_ACCEPT}
            disabled={busy}
            data-testid="import-spreadsheet-file"
            class="block w-full min-w-0 cursor-pointer rounded-md border border-input bg-background px-3 py-2 text-base text-foreground file:mr-3 file:rounded-sm file:border-0 file:bg-muted file:px-2.5 file:py-1 file:text-xs file:font-medium file:text-foreground hover:file:bg-accent disabled:cursor-not-allowed disabled:opacity-50 md:text-sm roomy:min-h-touch"
            onchange={onFileChange}
            {@attach (input: HTMLInputElement) => {
              if (session) input.value = '';
            }}
          />
        </div>

        {#if mode === 'new'}
          <div class="grid min-w-0 gap-1.5">
            <Label for="{uid}-title">{m.board_import_board_title_label()}</Label>
            <Input
              id="{uid}-title"
              type="text"
              bind:value={boardTitle}
              maxlength={255}
              disabled={busy}
              class="roomy:min-h-touch"
              data-testid="import-spreadsheet-board-title"
            />
          </div>
        {/if}

        {#if preview && preview.sheets.length > 1}
          <div class="grid min-w-0 gap-1.5">
            <Label for="{uid}-sheet">{m.board_import_sheet_label()}</Label>
            <select
              id="{uid}-sheet"
              class={SELECT}
              value={preview.selectedSheet}
              disabled={busy}
              data-testid="import-spreadsheet-sheet"
              onchange={(event: Event) => {
                const select = event.currentTarget as HTMLSelectElement;
                if (!file) return;
                void read(file, select.value).then((done) => {
                  // A sheet that could not be read leaves the one read before chosen.
                  if (!done && preview) select.value = preview.selectedSheet;
                });
              }}
            >
              {#each preview.sheets as sheet (sheet)}
                <option value={sheet}>{sheet}</option>
              {/each}
            </select>
          </div>
        {/if}

        {#if reading}
          <p class="text-sm text-muted-foreground" role="status">{m.board_import_reading()}</p>
        {/if}

        {#if preview}
          <ColumnMappings
            bind:rows
            {mode}
            {properties}
            disabled={busy}
            onchange={() => {
              errorText = undefined;
            }}
          />
          <SheetPreview {preview} />
        {/if}

        {#if errorText ?? problem}
          <p
            role="alert"
            data-testid="import-spreadsheet-error"
            class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive"
          >
            {errorText ?? problem}
          </p>
        {/if}

        <Dialog.Footer>
          <Button
            type="button"
            variant="outline"
            disabled={submitting !== undefined}
            class="roomy:min-h-touch"
            onclick={() => {
              open = false;
            }}
          >
            {m.shared_cancel()}
          </Button>
          <Button
            type="submit"
            disabled={!canSubmit}
            class="roomy:min-h-touch"
            data-testid="import-spreadsheet-submit"
          >
            {#if submitting}
              {m.board_import_submitting()}
            {:else if mode === 'append'}
              {m.board_import_submit_append()}
            {:else}
              {m.board_import_submit_new()}
            {/if}
          </Button>
        </Dialog.Footer>
      </form>
    {/if}
  </Dialog.Content>
</Dialog.Root>
