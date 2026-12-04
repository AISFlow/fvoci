<!--
  The files of a stop, a booking or an expense (vouchers, receipts): each by
  its name, opened in the viewer; and, for one who may change the trip, a
  button that attaches another (uploaded to the trip, then named on the row).
-->
<script lang="ts">
  import PaperclipIcon from '@lucide/svelte/icons/paperclip';

  import { m } from '$lib/i18n/paraglide/messages.js';

  import type { TripFiles } from './trip-files.ts';

  interface Props {
    fileIds: readonly string[];
    files: TripFiles;
    /** Saves the row's files once another is attached; none where nothing may be attached. */
    onChange?: ((fileIds: string[]) => Promise<unknown>) | undefined;
    label?: string;
  }

  let { fileIds, files, onChange, label = m.trip_voucher() }: Props = $props();

  let input = $state<HTMLInputElement>();
  let busy = $state(false);
  let failed = $state(false);

  async function attach(list: FileList | null): Promise<void> {
    const file = list?.[0];
    if (!file || !files.attach || !onChange) return;
    busy = true;
    failed = false;
    try {
      const fileId = await files.attach(file);
      await onChange([...fileIds, fileId]);
    } catch {
      failed = true;
    } finally {
      busy = false;
      if (input) input.value = '';
    }
  }
</script>

<span class="vouchers" data-testid="trip-vouchers">
  {#each fileIds as fileId, index (fileId)}
    <button
      type="button"
      class="voucher"
      data-testid="trip-voucher"
      onclick={(event) => {
        const opener = event.currentTarget;
        files.open(fileId, () => opener);
      }}
    >
      <PaperclipIcon class="size-3.5" aria-hidden="true" />
      {#await files.details(fileId)}
        {label} {index + 1}
      {:then details}
        {details.name}
      {/await}
    </button>
  {/each}
  {#if onChange && files.attach}
    <label class="voucher voucher-add" aria-busy={busy}>
      <input
        bind:this={input}
        type="file"
        class="sr-only"
        data-testid="trip-voucher-input"
        disabled={busy}
        onchange={(event) => void attach(event.currentTarget.files)}
      />
      + {busy ? m.trip_attaching() : m.trip_attach({ what: label })}
    </label>
  {/if}
  {#if failed}<span role="alert" class="voucher-failed">{m.trip_attach_failed()}</span>{/if}
</span>

<style>
  .vouchers {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    align-items: center;
  }
  .voucher {
    display: inline-flex;
    gap: 0.25rem;
    align-items: center;
    max-width: 16rem;
    min-height: 2rem;
    padding: 0 0.625rem;
    overflow: hidden;
    border: 1px dashed var(--border);
    border-radius: var(--radius-md);
    font-size: var(--text-xs);
    white-space: nowrap;
    text-overflow: ellipsis;
    cursor: pointer;
  }
  .voucher:hover {
    background: var(--accent);
  }
  .voucher:focus-visible,
  .voucher-add:focus-within {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .voucher-add {
    color: var(--muted-foreground);
  }
  .voucher-failed {
    font-size: var(--text-xs);
    color: var(--destructive);
  }
  /* Roomy as the `roomy:` variant is: the density chosen, or a finger where none is. */
  :global([data-density='comfortable']) .voucher {
    min-height: 2.75rem;
  }
  @media (pointer: coarse) {
    :global(html:not([data-density])) .voucher {
      min-height: 2.75rem;
    }
  }
</style>
