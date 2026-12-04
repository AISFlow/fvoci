<!--
  The entry of an intake form's address (`/forms/<token>`): the form's page,
  without an account or a workspace, its calls fetched with it. Another token
  in the address is another form, read anew.
-->
<script lang="ts">
  import FormApp from '$lib/features/forms/FormApp.svelte';

  import { startPublicForms } from './backend.ts';
  import type { Router } from './router.svelte.ts';

  let { router }: { router: Router } = $props();
  const forms = startPublicForms();
  const token = $derived(router.route.kind === 'form' ? router.route.formToken : '');
</script>

{#key token}
  <FormApp {forms} {token} />
{/key}
