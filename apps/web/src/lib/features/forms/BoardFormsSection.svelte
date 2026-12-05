<!--
  A board's intake forms, in its share dialog, for its admins: each form with
  the number of responses it took, whether it takes them now, its link to copy,
  and to change it (`FormEditorSheet`), give it a new link or delete it, each
  of the last two asked first. A form takes no responses while the
  organization's public links are off: turning one on then says so. The list
  is read as the dialog opens; what is changed here before it comes is laid
  over it. The changes of one form are sent one after another, each once the
  one before it is answered, so that its last answer is its last change.
-->
<script lang="ts">
  import LinkIcon from '@lucide/svelte/icons/link';
  import PencilIcon from '@lucide/svelte/icons/pencil';
  import PlusIcon from '@lucide/svelte/icons/plus';
  import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
  import Trash2Icon from '@lucide/svelte/icons/trash-2';

  import ConfirmDialog from '$lib/components/confirm/ConfirmDialog.svelte';
  import CopyButton from '$lib/components/copy-button/CopyButton.svelte';
  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { Container } from '$lib/logic/wire.ts';
  import type { BoardForm, BoardForms, BoardFormSettings } from '$lib/state/board-form-types.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Switch } from '$lib/ui/switch/index.js';

  import FormEditorSheet from './FormEditorSheet.svelte';
  import { formProblem } from './form-problems.ts';

  interface Props {
    workspace: Workspace;
    board: Container;
    /** The whole address of a form's page. */
    formUrl: (token: string) => string;
  }

  let { workspace, board, formUrl }: Props = $props();
  const uid = $props.id();

  let forms = $state.raw<BoardForm[]>([]);
  let loaded = $state(false);
  let failure = $state('');
  let editorOpen = $state(false);
  /** The form the editor is open on; none for a new one. */
  let editing = $state.raw<BoardForm>();
  /** Opens the editor anew each time, on what it is given. */
  let editorRound = $state(0);
  let asking = $state.raw<{ kind: 'rotate' | 'delete'; form: BoardForm }>();
  let askOpen = $state(false);
  // Over the share dialog, the question has an entry of its own that "back" closes first.
  closeOnBack(
    () => askOpen,
    () => {
      askOpen = false;
    },
  );
  /** What was changed here since the list was asked for: a form as it is now, or `null` once deleted. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- consulted, never shown
  const changedHere = new Map<string, BoardForm | null>();
  /** The last change sent of each form, which its next one waits for. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- consulted, never shown
  const sending = new Map<string, Promise<unknown>>();

  const workspaceId = $derived(workspace.info?.id ?? '');

  async function calls(): Promise<BoardForms> {
    const make = workspace.backend.boardForms;
    if (!make) throw new Error('the backend has no intake forms');
    return make();
  }

  async function load(): Promise<void> {
    try {
      const listed = await (await calls()).list(workspaceId, board.id);
      const kept = listed
        .filter((form) => changedHere.get(form.id) !== null)
        .map((form) => changedHere.get(form.id) ?? form);
      const made = [...changedHere.values()].filter(
        (form): form is BoardForm => form !== null && !listed.some((one) => one.id === form.id),
      );
      forms = [...kept, ...made];
      failure = '';
    } catch {
      failure = m.boardform_load_failed();
    } finally {
      loaded = true;
    }
  }
  void load();

  /** Sends `change` of the form `formId` once its change before is answered, whatever that was. */
  function inTurn<T>(formId: string, change: () => Promise<T>): Promise<T> {
    const after = sending.get(formId) ?? Promise.resolve();
    const sent = after.then(change, change);
    sending.set(formId, sent);
    const done = () => {
      if (sending.get(formId) === sent) sending.delete(formId);
    };
    sent.then(done, done);
    return sent;
  }

  function replace(changed: BoardForm): void {
    changedHere.set(changed.id, changed);
    forms = forms.some((form) => form.id === changed.id)
      ? forms.map((form) => (form.id === changed.id ? changed : form))
      : [...forms, changed];
  }

  async function act(doing: (forms: BoardForms) => Promise<void>): Promise<void> {
    failure = '';
    try {
      await doing(await calls());
    } catch (error) {
      failure = formProblem(error);
    }
  }

  function toggle(form: BoardForm, enabled: boolean): Promise<void> {
    return act(async (calls) => {
      replace(
        await inTurn(form.id, () => calls.update(workspaceId, board.id, form.id, { enabled })),
      );
    });
  }

  function openEditor(form: BoardForm | undefined): void {
    editing = form;
    editorRound += 1;
    editorOpen = true;
  }

  /** Saves what the editor sends; whether a form takes responses is the switch's alone. */
  async function save(settings: BoardFormSettings): Promise<void> {
    const form = editing;
    const server = await calls();
    if (!form) {
      replace(await server.create(workspaceId, board.id, settings));
      return;
    }
    const { enabled: _enabled, ...changed } = settings;
    const patch = { ...changed, randomAssignment: changed.randomAssignment ?? null };
    replace(await inTurn(form.id, () => server.update(workspaceId, board.id, form.id, patch)));
  }

  function confirmed(): void {
    const asked = asking;
    if (!asked) return;
    const formId = asked.form.id;
    void act(async (calls) => {
      if (asked.kind === 'rotate') {
        replace(await inTurn(formId, () => calls.rotate(workspaceId, board.id, formId)));
        return;
      }
      await inTurn(formId, () => calls.remove(workspaceId, board.id, formId));
      changedHere.set(formId, null);
      forms = forms.filter((form) => form.id !== formId);
    });
  }

  function ask(kind: 'rotate' | 'delete', form: BoardForm): void {
    asking = { kind, form };
    askOpen = true;
  }

  const titleOf = (form: BoardForm) => form.title || m.boardform_untitled();
  const askedTitle = $derived(asking ? titleOf(asking.form) : '');
</script>

<section
  class="grid gap-3 border-t pt-4"
  aria-labelledby={`${uid}-heading`}
  data-testid="board-forms"
>
  <div class="flex items-center justify-between gap-2">
    <h3 id={`${uid}-heading`} class="text-sm font-semibold">{m.boardform_title()}</h3>
    <Button
      variant="outline"
      size="sm"
      class="roomy:min-h-touch"
      aria-haspopup="dialog"
      data-testid="board-forms-new"
      onclick={() => {
        openEditor(undefined);
      }}
    >
      <PlusIcon aria-hidden="true" />
      {m.boardform_new()}
    </Button>
  </div>
  <p class="text-sm text-muted-foreground">{m.boardform_lead()}</p>
  {#if loaded && forms.length === 0 && !failure}
    <p class="text-sm text-muted-foreground">{m.boardform_empty()}</p>
  {/if}
  <ul class="grid gap-2">
    {#each forms as form (form.id)}
      <li class="grid gap-2 rounded-lg border p-3" data-testid="board-form" data-form-id={form.id}>
        <div class="flex min-w-0 items-baseline justify-between gap-2">
          <span class="min-w-0 truncate font-medium">{titleOf(form)}</span>
          <span class="shrink-0 text-xs text-muted-foreground" data-testid="board-form-count">
            {m.boardform_responses({ count: String(form.submissionCount) })}
          </span>
        </div>
        <div class="flex flex-wrap items-center gap-1">
          <label class="mr-auto flex min-h-touch items-center gap-2 text-sm">
            <!-- Shows what the server holds: a refused change leaves it as it was. -->
            <Switch
              bind:checked={() => form.enabled, (enabled: boolean) => void toggle(form, enabled)}
              data-testid="board-form-enabled"
            />
            {m.boardform_enabled()}
          </label>
          <CopyButton
            text={formUrl(form.token)}
            label={m.boardform_copy()}
            iconOnly
            variant="ghost"
            testId="board-form-copy"
          />
          <IconButton
            label={m.boardform_edit()}
            aria-haspopup="dialog"
            data-testid="board-form-edit"
            onclick={() => {
              openEditor(form);
            }}
          >
            <PencilIcon aria-hidden="true" />
          </IconButton>
          <IconButton
            label={m.boardform_rotate()}
            data-testid="board-form-rotate"
            onclick={() => {
              ask('rotate', form);
            }}
          >
            <RefreshCwIcon aria-hidden="true" />
          </IconButton>
          <IconButton
            label={m.boardform_delete()}
            data-testid="board-form-delete"
            onclick={() => {
              ask('delete', form);
            }}
          >
            <Trash2Icon aria-hidden="true" />
          </IconButton>
        </div>
        <a
          href={formUrl(form.token)}
          target="_blank"
          rel="noopener noreferrer"
          class="flex min-w-0 items-center gap-1 text-xs text-muted-foreground underline-offset-4 hover:underline"
          data-testid="board-form-link"
        >
          <LinkIcon class="size-3 shrink-0" aria-hidden="true" />
          <span class="truncate">{formUrl(form.token)}</span>
        </a>
      </li>
    {/each}
  </ul>
  <p class="text-sm text-destructive empty:hidden" role="alert" data-testid="board-forms-failure">
    {failure}
  </p>
</section>

{#key editorRound}
  {#if editorRound > 0}
    <FormEditorSheet bind:open={editorOpen} {board} form={editing} onSave={save} />
  {/if}
{/key}

<ConfirmDialog
  bind:open={askOpen}
  title={asking?.kind === 'rotate'
    ? m.boardform_rotate_title({ title: askedTitle })
    : m.boardform_delete_title({ title: askedTitle })}
  description={asking?.kind === 'rotate'
    ? m.boardform_rotate_description()
    : m.boardform_delete_description()}
  confirmLabel={asking?.kind === 'rotate' ? m.boardform_rotate() : m.boardform_delete()}
  destructive={asking?.kind === 'delete'}
  onConfirm={confirmed}
/>
