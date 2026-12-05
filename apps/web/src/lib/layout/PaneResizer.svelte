<!--
  Accessible vertical pane splitter (`role="separator"`, `aria-orientation="vertical"`):
  pointer-captured mouse, trackpad and touch dragging, hover/focus semantic `--ring`
  highlight bar, double-click reset to default width, ArrowLeft/ArrowRight (`±16px`,
  the handle moves the way the arrow points) and Home/End keyboard resizing.
  Hidden on `compact` pages unless the caller says when it shows (`visible`).

  While any splitter is dragged, `<html data-pane-resizing>` stops text selection
  and shows the resize cursor on the whole page (app.css), and `paneWidths` saves
  once, when the last drag ends. A drag ends when its pointer goes up, is
  cancelled or loses its capture (on the separator or, failing that, anywhere on
  the page), and when the separator leaves the page in the middle of it.
-->
<script module lang="ts">
  import { paneWidths } from './pane-widths.svelte.ts';

  /** Drags under way, over every splitter of the page. */
  let drags = 0;
  let releaseSaves: (() => void) | undefined;

  /** One drag begins. The function returned ends it; calling it again does nothing. */
  function beginDrag(): () => void {
    drags += 1;
    if (drags === 1) {
      document.documentElement.setAttribute('data-pane-resizing', '');
      releaseSaves = paneWidths.holdSaves();
    }
    let ended = false;
    return () => {
      if (ended) return;
      ended = true;
      drags -= 1;
      if (drags > 0) return;
      document.documentElement.removeAttribute('data-pane-resizing');
      releaseSaves?.();
      releaseSaves = undefined;
    };
  }
</script>

<script lang="ts">
  import type { ClassValue } from 'svelte/elements';

  import { clampWidth, KEYBOARD_RESIZE_STEP } from './pane-widths.svelte.ts';
  import { page } from './room.svelte.ts';

  interface Props {
    label: string;
    value: number;
    min: number;
    max: number;
    step?: number;
    /** Multiplier from pointer deltaX (px) to width delta (`1`, `-1`, or `±2` for centered dialogs). */
    dragFactor?: number;
    /** `dock` wraps in a zero-width flex item so sibling coordinates stay exact; `overlay` positions directly. */
    placement?: 'dock' | 'overlay';
    /** Alignment of the 2px highlight line within the pointer hit strip. */
    lineAlign?: 'center' | 'start' | 'end';
    /** Whether the handle shows. Unset: everywhere but on a `compact` page. */
    visible?: boolean | undefined;
    testId?: string | undefined;
    class?: ClassValue | undefined;
    onChange: (next: number) => void;
    onReset: () => void;
  }

  let {
    label,
    value,
    min,
    max,
    step = KEYBOARD_RESIZE_STEP,
    dragFactor = 1,
    placement = 'dock',
    lineAlign = 'center',
    visible,
    testId,
    class: className,
    onChange,
    onReset,
  }: Props = $props();

  const shown = $derived(visible ?? page.stage !== 'compact');
  const clampedNow = $derived(clampWidth(value, min, max));
  /** `-1` when a larger width moves the handle left (it sits on the left edge of what it sizes). */
  const direction = $derived(dragFactor < 0 ? -1 : 1);

  let dragging = $state(false);
  let activePointerId: number | undefined;
  let startX = 0;
  let startValue = 0;
  let endDrag: (() => void) | undefined;

  function stopDrag(): void {
    if (!dragging) return;
    dragging = false;
    activePointerId = undefined;
    endDrag?.();
    endDrag = undefined;
  }

  /** The separator leaves the page (a compact page, a closed frame): a drag in it ends. */
  function endWithElement(): () => void {
    return stopDrag;
  }

  function onpointerdown(event: PointerEvent): void {
    // A second finger, or a second button, while one drag goes on is not another drag.
    if (dragging || event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const el = event.currentTarget as HTMLElement;
    // `preventDefault` keeps the press from selecting text, and from focusing: the separator takes the focus itself.
    el.focus({ preventScroll: true });
    try {
      el.setPointerCapture(event.pointerId);
    } catch (error) {
      // The browser refuses a pointer that is not down (a synthetic event's): the drag goes on uncaptured.
      if (!(error instanceof DOMException)) throw error;
    }
    activePointerId = event.pointerId;
    startX = event.clientX;
    startValue = clampedNow;
    dragging = true;
    endDrag = beginDrag();
  }

  function onpointermove(event: PointerEvent): void {
    if (!dragging || event.pointerId !== activePointerId) return;
    const next = clampWidth(startValue + (event.clientX - startX) * dragFactor, min, max);
    if (next !== clampedNow) onChange(next);
  }

  function onpointerup(event: PointerEvent): void {
    if (!dragging || event.pointerId !== activePointerId) return;
    event.stopPropagation();
    stopDrag();
  }

  /** The drag's pointer was cancelled or lost its capture; on the window and document, a fallback. */
  function onpointerend(event: PointerEvent): void {
    if (dragging && event.pointerId === activePointerId) stopDrag();
  }

  function ondblclick(event: MouseEvent): void {
    event.preventDefault();
    event.stopPropagation();
    onReset();
  }

  /** The width a key asks for: an arrow moves the handle the way it points (the window splitter of ARIA). */
  function keyed(key: string): number | undefined {
    switch (key) {
      case 'ArrowRight':
        return clampWidth(clampedNow + step * direction, min, max);
      case 'ArrowLeft':
        return clampWidth(clampedNow - step * direction, min, max);
      case 'Home':
        return Math.round(min);
      case 'End':
        return Math.round(max);
      default:
        return undefined;
    }
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const next = keyed(event.key);
    if (next === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    onChange(next);
  }
</script>

<svelte:window onpointerup={onpointerend} onpointercancel={onpointerend} />
<svelte:document onlostpointercapture={onpointerend} />

{#snippet separator(position: ClassValue)}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (a separator that can be moved is a control: the window splitter of ARIA) -->
  <div
    role="separator"
    aria-orientation="vertical"
    aria-label={label}
    aria-valuemin={Math.round(min)}
    aria-valuemax={Math.round(max)}
    aria-valuenow={clampedNow}
    aria-valuetext="{clampedNow}px"
    tabindex={0}
    data-testid={testId}
    data-dragging={dragging ? '' : undefined}
    data-print-hide
    class={[
      'group flex w-2 cursor-col-resize touch-none items-stretch select-none focus-visible:outline-none roomy:w-3',
      lineAlign === 'start'
        ? 'justify-start'
        : lineAlign === 'end'
          ? 'justify-end'
          : 'justify-center',
      position,
    ]}
    {@attach endWithElement}
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={onpointerend}
    onlostpointercapture={onpointerend}
    {ondblclick}
    {onkeydown}
  >
    <span
      aria-hidden="true"
      class={[
        'h-full w-0.5 transition-colors',
        dragging
          ? 'bg-ring'
          : 'bg-transparent group-focus-visible:bg-ring can-hover:group-hover:bg-ring/70',
      ]}
    ></span>
  </div>
{/snippet}

{#if shown}
  {#if placement === 'dock'}
    <div class={['relative z-20 w-0 shrink-0', className]} data-print-hide>
      {@render separator('absolute inset-y-0 -left-1 roomy:-left-1.5')}
    </div>
  {:else}
    {@render separator(['absolute', className])}
  {/if}
{/if}
