/** Mounts `GanttDateChange` inside a Svelte `$effect.root` for headless Vitest tests. */
import { flushSync } from 'svelte';

import {
  GanttDateChange,
  type GanttDateChangeSource,
} from '$lib/features/views/gantt/date-change.svelte.ts';
import type { PropertyTemplate } from '$lib/logic/wire.ts';

export function mountDateChange(source: GanttDateChangeSource): {
  dateChange: GanttDateChange;
  destroy: () => void;
} {
  let instance!: GanttDateChange;
  const destroy = $effect.root(() => {
    instance = new GanttDateChange(source);
  });
  return { dateChange: instance, destroy };
}

export class ReactiveGate {
  canEdit = $state(true);
  template = $state<PropertyTemplate | undefined>(undefined);

  constructor(canEdit: boolean, template: PropertyTemplate | undefined) {
    this.canEdit = canEdit;
    this.template = template;
  }

  setCanEdit(next: boolean): void {
    flushSync(() => {
      this.canEdit = next;
    });
  }

  setTemplate(next: PropertyTemplate | undefined): void {
    flushSync(() => {
      this.template = next;
    });
  }
}
