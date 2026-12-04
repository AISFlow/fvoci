<!--
  The FVOCI monogram (`f` in a rounded square, matching `public/static/favicon.svg`),
  drawn with semantic theme tokens (`fill-primary`, `stroke-primary-foreground`) so
  it follows manual and system light/dark switches immediately.
-->
<script lang="ts">
  interface Props {
    class?: string | undefined;
    'data-testid'?: string | undefined;
  }

  let { class: className, 'data-testid': testId }: Props = $props();
</script>

<svg
  viewBox="0 0 32 32"
  aria-hidden="true"
  data-testid={testId}
  class={['size-6 shrink-0', className]}
>
  <rect width="32" height="32" rx="7" class="fill-primary" />
  <path
    d="M12 25V12.5A4.5 4.5 0 0 1 16.5 8H21M8.5 15.5H19"
    fill="none"
    stroke-width="3.2"
    stroke-linecap="round"
    stroke-linejoin="round"
    class="stroke-primary-foreground"
  />
</svg>
