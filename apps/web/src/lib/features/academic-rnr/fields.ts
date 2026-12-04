/**
 * The look of the studio's native fields, as the app's other studios draw
 * theirs: a select or a file field at 16 px on a phone (no zoom on focus)
 * and the height of a touch.
 */
export const FIELD =
  'h-9 w-full rounded-md border border-input-border bg-background px-3 text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 fine:md:text-sm roomy:min-h-touch';

/**
 * A plain `<input type="file">`, not the shared `Input`: that binds the
 * field's value, and a field cleared at once after a choice (so the same
 * file can be chosen again) is written back the old one, which a browser
 * refuses.
 */
export const FILE_FIELD =
  'block w-full min-w-0 cursor-pointer rounded-md border border-input-border bg-background px-3 py-1.5 text-base text-foreground outline-none file:mr-3 file:rounded-sm file:border-0 file:bg-muted file:px-2.5 file:py-1 file:text-xs file:font-medium file:text-foreground hover:file:bg-accent focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 fine:md:text-sm roomy:min-h-touch';
