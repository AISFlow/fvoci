/** Human words for the AI assistant's refusals (RFC 9457 reasons). */
import { m } from '$lib/i18n/paraglide/messages.js';
import { isBackendError } from '$lib/state/backend.ts';

export function assistProblem(error: unknown): string {
  if (!isBackendError(error)) return m.ai_refused_failed();
  if (error.status === 400 && error.refusalAt('/blockId')?.reason === 'too_long') {
    return m.ai_refused_too_long();
  }
  const said: Record<string, () => string> = {
    ai_disabled: m.ai_refused_disabled,
    ai_not_configured: m.ai_refused_not_configured,
    ai_key_unreadable: m.ai_refused_key_unreadable,
    ai_unavailable: m.ai_refused_unavailable,
    ai_refused: m.ai_refused_refused,
    ai_rate_limited: m.ai_refused_rate_limited,
  };
  const words = error.reason === undefined ? undefined : said[error.reason];
  if (words) return words();
  if (error.status === 404) return m.app_problem_load();
  return m.ai_refused_failed();
}
