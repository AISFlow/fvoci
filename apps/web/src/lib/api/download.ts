/**
 * Downloading what the server offers as a file (an archive), with its
 * progress: the answer's body is read as it arrives and counted against its
 * length.
 *
 * An answer that is no success is read as every other refusal is
 * (`errorOf` of `http.ts`), from that same answer: nothing is asked twice.
 */
import { BackendError, type DownloadedFile, type DownloadOptions } from '../state/backend.ts';

import { errorOf, type ApiPath, type Http } from './http.ts';

/** `text` percent-decoded; undefined when it is not percent-encoded after all. */
function percentDecoded(text: string): string | undefined {
  try {
    return decodeURIComponent(text);
  } catch {
    return undefined;
  }
}

/** The NFC-normalized file name of a `Content-Disposition` (the plain name when the encoded one is no such thing), or undefined. */
export function dispositionName(header: string | null): string | undefined {
  if (!header) return undefined;
  const encoded = /filename\*\s*=\s*UTF-8''([^;]+)/i.exec(header)?.[1];
  const decoded = encoded && percentDecoded(encoded.trim());
  if (decoded) return decoded.normalize('NFC');
  const plain = /filename\s*=\s*("([^"]*)"|[^;]+)/i.exec(header);
  const name = (plain?.[2] ?? plain?.[1])?.trim();
  return name ? name.normalize('NFC') : undefined;
}

export async function downloadWithProgress(
  http: Http,
  path: ApiPath,
  params: Record<string, string>,
  fallbackName: string,
  options: DownloadOptions = {},
): Promise<DownloadedFile> {
  const { signal, onProgress } = options;
  let response: Response;
  try {
    response = await fetch(http.url(path, params), { credentials: 'same-origin', signal });
  } catch (error) {
    if (signal?.aborted) throw error;
    throw new BackendError(0, { detail: `GET ${path}: no answer` });
  }
  const name = (
    dispositionName(response.headers.get('Content-Disposition')) ?? fallbackName
  ).normalize('NFC');
  if (!response.ok) throw await errorOf(response);
  const total = Number(response.headers.get('Content-Length') ?? 0) || 0;
  const body = response.body;
  if (!body) return { bytes: await response.blob(), name };
  // Counted on the way through; the browser keeps the bytes (a Blob), not this page.
  let received = 0;
  onProgress?.({ sentBytes: 0, totalBytes: total });
  const counted = body.pipeThrough(
    new TransformStream<Uint8Array, Uint8Array>({
      transform(chunk, controller) {
        received += chunk.byteLength;
        onProgress?.({ sentBytes: received, totalBytes: Math.max(total, received) });
        controller.enqueue(chunk);
      },
    }),
  );
  let bytes: Blob;
  try {
    bytes = await new Response(counted, {
      headers: {
        'Content-Type': response.headers.get('Content-Type') ?? 'application/octet-stream',
      },
    }).blob();
  } catch (error) {
    if (signal?.aborted) throw error;
    throw new BackendError(0, { detail: `GET ${path}: the answer broke off` });
  }
  // A body that ends early without breaking (a proxy that cut it) is no archive either.
  if (total > 0 && received !== total) {
    throw new BackendError(0, { detail: `GET ${path}: ${received} of ${total} bytes arrived` });
  }
  return { bytes, name };
}
