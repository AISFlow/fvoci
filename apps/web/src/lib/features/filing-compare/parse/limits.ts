/**
 * How much of a filing the studio takes: a file is refused before it is read
 * when it is larger than `MAX_FILE_BYTES`, a `.docx` or `.hwpx` before any
 * part is unpacked when its parts say they unpack past `MAX_UNPACKED_BYTES`,
 * and text, pasted or read, past `MAX_TEXT_CHARS`. A filing is cut into at
 * most `MAX_SECTIONS` sections; what follows goes into the last.
 */

/** The most bytes a file chosen for a period may have. */
export const MAX_FILE_BYTES = 16 * 1024 * 1024;

/** The most bytes the parts read from one `.docx` or `.hwpx` may unpack to, together. */
export const MAX_UNPACKED_BYTES = 48 * 1024 * 1024;

/** The most characters of text one period's filing may have, pasted or read. */
export const MAX_TEXT_CHARS = 8 * 1024 * 1024;

/** The most sections one filing is cut into. */
export const MAX_SECTIONS = 800;

/** The most sections a `.hwpx` may have, read in order; one with more is refused as too large. */
export const MAX_PACKAGE_PARTS = 64;

/** The extensions of the files a period takes. */
export const FILE_EXTENSIONS = ['.txt', '.md', '.html', '.htm', '.xml', '.docx', '.hwpx'] as const;

/** What the file field offers to choose. */
export const FILE_ACCEPT = FILE_EXTENSIONS.join(',');
