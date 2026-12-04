/**
 * The look of the studio's plain fields: a file field (not the shared
 * `Input`, which binds the field's value: one cleared at once after a choice,
 * so the same file can be chosen again, would be written back the old one,
 * which a browser refuses). Text of
 * 16 px on a touch screen, where a smaller one would zoom the page.
 */
export const FILE_FIELD =
  'block w-full min-w-0 cursor-pointer rounded-md border border-input-border bg-background px-3 py-1.5 text-base text-foreground outline-none file:mr-3 file:rounded-sm file:border-0 file:bg-muted file:px-2.5 file:py-1 file:text-xs file:font-medium file:text-foreground hover:file:bg-accent focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 fine:md:text-sm roomy:min-h-touch';
