<!--
  The organization's AI assistant, for its administrators: whether its
  members may use it, the model to ask for, and an API key of its own, which
  is used before the server operator's. A key is typed to be stored or
  tried and never shown again: what is shown of a stored one is its last
  characters (`…abcd`). The section says whose key requests use now, and
  what is sent where when the assistant is on (a diary never is).

  The settings are read when the section is shown and saved together; what
  the server has after a save is what is shown. Trying a key asks the
  provider whether the key typed (or, with none typed, the one requests
  would use) works with the model.
-->
<script lang="ts">
  import { onMount } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { isBackendError } from '$lib/state/backend.ts';
  import type { OrgAiChange, OrgAiSettings, OrgAiTest } from '$lib/state/assistant.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Switch } from '$lib/ui/switch/index.js';

  interface Props {
    read: () => Promise<OrgAiSettings>;
    save: (change: OrgAiChange) => Promise<OrgAiSettings>;
    test: (apiKey?: string, model?: string) => Promise<OrgAiTest>;
  }

  let { read, save, test }: Props = $props();

  const uid = $props.id();
  let settings = $state.raw<OrgAiSettings>();
  let enabled = $state(false);
  let model = $state('');
  let apiKey = $state('');
  let clearKey = $state(false);
  let busy = $state(false);
  let problem = $state('');
  let notice = $state('');

  function accept(value: OrgAiSettings): void {
    settings = value;
    enabled = value.enabled;
    model = value.model;
    apiKey = '';
    clearKey = false;
  }

  function problemOf(error: unknown): string {
    if (!isBackendError(error)) return m.org_ai_failed();
    if (error.reason === 'secret_key_required') return m.org_ai_refused_secret_key();
    if (error.reason === 'ai_key_unreadable') return m.org_ai_refused_unreadable();
    if (error.status === 400) return m.org_ai_refused_invalid();
    if (error.status === 404) return m.org_missing();
    return m.org_ai_failed();
  }

  async function run(
    work: () => Promise<void>,
    said: (error: unknown) => string = problemOf,
  ): Promise<void> {
    if (busy) return;
    busy = true;
    problem = '';
    notice = '';
    try {
      await work();
    } catch (error) {
      problem = said(error);
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void run(
      async () => {
        accept(await read());
      },
      (error) =>
        isBackendError(error) && error.status === 404 ? m.org_missing() : m.app_problem_load(),
    );
  });

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const key = apiKey.trim();
    void run(async () => {
      accept(
        await save({
          enabled,
          model: model.trim(),
          ...(key ? { apiKey: key } : {}),
          ...(clearKey && !key ? { clearApiKey: true } : {}),
        }),
      );
      notice = m.org_ai_saved();
    });
  }

  function tested(result: OrgAiTest): string {
    switch (result.outcome) {
      case 'ok':
        return m.org_ai_test_ok({ model: result.model });
      case 'key_rejected':
        return m.org_ai_test_key_rejected();
      case 'model_not_found':
        return m.org_ai_test_model_not_found({ model: result.model });
      case 'rate_limited':
        return m.org_ai_test_rate_limited();
      case 'unreachable':
        return m.org_ai_test_unreachable();
      case 'no_key':
        return m.org_ai_test_no_key();
    }
  }

  function tryKey(): void {
    const key = apiKey.trim();
    void run(async () => {
      const result = await test(key || undefined, model.trim() || undefined);
      if (result.outcome === 'ok') notice = tested(result);
      else problem = tested(result);
    });
  }

  const source = $derived(
    settings &&
      {
        org: m.org_ai_source_org,
        operator: m.org_ai_source_operator,
        none: m.org_ai_source_none,
      }[settings.effectiveSource](),
  );
</script>

<section class="flex flex-col gap-3" aria-labelledby="{uid}-heading" data-testid="org-ai">
  <h2 id="{uid}-heading" class="text-base font-semibold">{m.org_ai()}</h2>
  <p class="text-xs text-muted-foreground">{m.org_ai_hint()}</p>
  {#if settings}
    <form class="flex flex-col gap-3 rounded-md border px-3 py-2" onsubmit={submit}>
      <label class="flex items-center gap-3">
        <span class="min-w-0 flex-1">{m.org_ai_enabled()}</span>
        <Switch bind:checked={enabled} disabled={busy} data-testid="org-ai-enabled" />
      </label>
      <div class="grid gap-1">
        <label for="{uid}-model" class="text-sm">{m.org_ai_model()}</label>
        <Input
          id="{uid}-model"
          bind:value={model}
          maxlength={100}
          autocomplete="off"
          spellcheck={false}
          placeholder={m.org_ai_model_placeholder({ model: settings.defaultModel })}
          disabled={busy}
          class="text-base md:text-sm roomy:h-touch"
          data-testid="org-ai-model"
        />
      </div>
      <div class="grid gap-1">
        <label for="{uid}-key" class="text-sm">{m.org_ai_key()}</label>
        <p class="text-xs text-muted-foreground" data-testid="org-ai-key-state">
          {settings.hasOrgApiKey
            ? m.org_ai_key_stored({ hint: settings.keyHint })
            : m.org_ai_key_none()}
        </p>
        <Input
          id="{uid}-key"
          type="password"
          bind:value={apiKey}
          maxlength={512}
          autocomplete="off"
          spellcheck={false}
          placeholder={m.org_ai_key_new()}
          disabled={busy}
          class="text-base md:text-sm roomy:h-touch"
          data-testid="org-ai-key"
        />
        {#if settings.hasOrgApiKey}
          <label class="flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              bind:checked={clearKey}
              disabled={busy || apiKey.trim() !== ''}
              data-testid="org-ai-key-clear"
            />
            {m.org_ai_key_remove()}
          </label>
        {/if}
      </div>
      <p class="text-sm" data-testid="org-ai-source">{source}</p>
      <div class="flex flex-wrap gap-2">
        <Button type="submit" class="roomy:min-h-touch" disabled={busy} data-testid="org-ai-save">
          {m.org_ai_save()}
        </Button>
        <Button
          type="button"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={busy}
          data-testid="org-ai-test"
          onclick={tryKey}
        >
          {m.org_ai_test()}
        </Button>
      </div>
    </form>
  {/if}
  {#if problem}
    <p class="text-sm text-destructive" role="alert" data-testid="org-ai-problem">{problem}</p>
  {:else if notice}
    <p class="text-sm text-muted-foreground" role="status" data-testid="org-ai-notice">
      {notice}
    </p>
  {/if}
</section>
