/**
 * Whether the app opens Hangul (HWP, HWPX) documents, to read them in the
 * viewer or change them in the editor: the server's `allowHwpViewer`
 * (`getClientConfig`). Where it is off a Hangul document is offered as a
 * download only, and nothing of rhwp (its engine, rhwp-studio) is fetched.
 *
 * The app names where the answer comes from as its backend starts
 * (`setHangulSource`); until then, and where nothing names one (the backend in
 * memory, the tests), they are opened. Each document is asked about before
 * anything is fetched for it, by what its bytes are (`hangulAllowed`): an
 * answer that could not be read is taken as off, and the next document asks
 * again. The names of files, drawn at once, go by the last answer
 * (`hangulRefused`), so that a name is drawn as a way into the viewer only
 * where the viewer would show the document.
 *
 * A module without imports: it is in what the first screen loads.
 */

let source: () => Promise<boolean> = () => Promise.resolve(true);
/** What the last answer said; undefined until there is one from the source named. */
let said: boolean | undefined = true;

/** Names where the answer comes from, and asks it at once for the names drawn next. */
export function setHangulSource(read: () => Promise<boolean>): void {
  source = read;
  said = undefined;
  void hangulAllowed();
}

/** Whether a Hangul document is opened now; false where the answer could not be read. */
export async function hangulAllowed(): Promise<boolean> {
  const asked = source;
  let allowed: boolean;
  try {
    allowed = await asked();
  } catch {
    return false;
  }
  if (source === asked) said = allowed;
  return allowed;
}

/** Whether the last answer said that Hangul documents are not opened. */
export function hangulRefused(): boolean {
  return said === false;
}

/** Whether a file's name says it is a Hangul document. */
export function isHangulName(name: string): boolean {
  return /\.hwpx?$/i.test(name);
}
