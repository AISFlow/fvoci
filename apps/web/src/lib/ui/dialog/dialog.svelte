<!-- fvoci: tracks the opener for `open`-bound dialogs (`provideDialogFocus`). See ../README.md. -->
<script lang="ts">
	import { Dialog as DialogPrimitive } from "bits-ui";
	import { provideDialogFocus } from "$lib/layout/dialog-focus.svelte.ts";

	let { open = $bindable(false), ...restProps }: DialogPrimitive.RootProps = $props();

	provideDialogFocus(() => open);
</script>

<DialogPrimitive.Root bind:open {...restProps} />
