<!--
  A booking's reference (PNR, confirmation number) with a button that copies
  it, and says so for a moment.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import { copyText } from './trip-format.ts';

  let { code }: { code: string } = $props();

  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy(): Promise<void> {
    if (!(await copyText(code))) return;
    copied = true;
    clearTimeout(timer);
    timer = setTimeout(() => {
      copied = false;
    }, 1500);
  }

  $effect(() => () => {
    clearTimeout(timer);
  });
</script>

<button
  type="button"
  class="pnr"
  data-testid="trip-pnr"
  aria-label={m.trip_copy_code({ code })}
  onclick={() => void copy()}
>
  <span class="pnr-label">PNR</span>
  <span class="pnr-code">{code}</span>
  <span class="pnr-state" aria-live="polite">{copied ? m.trip_copied() : m.trip_copy()}</span>
</button>

<style>
  .pnr {
    display: inline-flex;
    gap: 0.375rem;
    align-items: center;
    min-height: 2rem;
    padding: 0 0.625rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
  .pnr:hover {
    background: var(--accent);
  }
  .pnr:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .pnr-label {
    color: var(--muted-foreground);
  }
  .pnr-code {
    font-family: var(--font-mono-stack);
    font-weight: 600;
    letter-spacing: 0.04em;
  }
  .pnr-state {
    color: var(--muted-foreground);
  }
  /* Roomy as the `roomy:` variant is: the density chosen, or a finger where none is. */
  :global([data-density='comfortable']) .pnr {
    min-height: 2.75rem;
  }
  @media (pointer: coarse) {
    :global(html:not([data-density])) .pnr {
      min-height: 2.75rem;
    }
  }
</style>
