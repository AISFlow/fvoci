<!--
  The links to the pages of the server's terms (lib/logic/legal-links.ts):
  under the sign-in and registration forms, and in the account settings. Each
  opens in a tab of its own, which is told nothing of the page it was opened
  from. Nothing at all where the server names none.
-->
<script lang="ts">
  import type { ClassValue } from 'svelte/elements';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { LegalLinks } from '$lib/logic/legal-links.ts';

  interface Props {
    links: LegalLinks;
    /** Under a form, centred; in the settings, at the start of the line. */
    align?: 'center' | 'start';
    /** The space around the links. */
    class?: ClassValue;
  }

  let { links, align = 'center', class: className }: Props = $props();
</script>

{#snippet link(href: string, label: string, testid: string)}
  <a
    {href}
    target="_blank"
    rel="noopener noreferrer"
    class="underline underline-offset-4 hover:text-foreground roomy:py-2"
    data-testid={testid}
  >
    {label}<span class="sr-only"> {m.legal_new_tab()}</span>
  </a>
{/snippet}

{#if links.terms || links.privacy}
  <nav
    aria-label={m.legal_links_label()}
    class={[
      'flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground',
      align === 'center' ? 'justify-center' : 'justify-start',
      className,
    ]}
    data-testid="legal-links"
  >
    {#if links.terms}
      {@render link(links.terms, m.legal_terms(), 'legal-terms')}
    {/if}
    {#if links.privacy}
      {@render link(links.privacy, m.legal_privacy(), 'legal-privacy')}
    {/if}
  </nav>
{/if}
