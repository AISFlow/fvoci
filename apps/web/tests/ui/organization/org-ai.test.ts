/**
 * The organization's AI assistant on its screen (OrgAi.svelte): a stored key
 * is shown by its last characters only, and the field is emptied once it is
 * sent; a key is removed only when asked; a server without the key to seal it
 * says so; a key is tried with the provider before it is stored.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import OrgAi from '$lib/features/organization/OrgAi.svelte';
import type { OrgAiChange, OrgAiSettings, OrgAiTest } from '$lib/state/assistant.ts';
import { BackendError } from '$lib/state/backend.ts';

afterEach(cleanup);

const NONE: OrgAiSettings = {
  enabled: false,
  provider: 'anthropic',
  model: '',
  defaultModel: 'claude-opus-5-5',
  hasOrgApiKey: false,
  keyHint: '',
  operatorKeyAvailable: true,
  effectiveSource: 'operator',
  updatedAt: 0,
};

const KEY = 'sk-ant-org-key-fedcba9876543210wxyz';

function mount(
  stored: OrgAiSettings,
  save: (change: OrgAiChange) => Promise<OrgAiSettings>,
  test: (apiKey?: string, model?: string) => Promise<OrgAiTest> = () =>
    Promise.resolve({ outcome: 'ok', source: 'org', model: 'claude-opus-5-5' }),
) {
  const saved = vi.fn(save);
  const tried = vi.fn(test);
  render(OrgAi, { props: { read: () => Promise.resolve(stored), save: saved, test: tried } });
  return { saved, tried };
}

describe('the AI assistant of the organization', () => {
  it('stores a key, shows only its last characters, and empties the field', async () => {
    const { saved } = mount(NONE, (change) =>
      Promise.resolve({
        ...NONE,
        enabled: change.enabled,
        hasOrgApiKey: true,
        keyHint: '…wxyz',
        effectiveSource: 'org',
      }),
    );
    expect(await screen.findByTestId('org-ai-source')).toHaveTextContent(/operator/);
    const field = screen.getByTestId<HTMLInputElement>('org-ai-key');
    expect(field.type).toBe('password');
    await fireEvent.click(screen.getByTestId('org-ai-enabled'));
    await fireEvent.input(field, { target: { value: `  ${KEY}  ` } });
    await fireEvent.click(screen.getByTestId('org-ai-save'));
    await waitFor(() => {
      expect(saved).toHaveBeenCalledWith({ enabled: true, model: '', apiKey: KEY });
    });
    expect(await screen.findByTestId('org-ai-key-state')).toHaveTextContent('…wxyz');
    expect(screen.getByTestId('org-ai-source')).toHaveTextContent(/organization's key/);
    expect(screen.getByTestId<HTMLInputElement>('org-ai-key').value).toBe('');
    expect(document.body.textContent).not.toContain(KEY);
  });

  it('removes the stored key only when asked', async () => {
    const stored = { ...NONE, enabled: true, hasOrgApiKey: true, keyHint: '…wxyz' };
    const { saved } = mount(stored, () => Promise.resolve(stored));
    const save = await screen.findByTestId('org-ai-save');
    await waitFor(() => {
      expect(save).toBeEnabled();
    });
    await fireEvent.click(save);
    await waitFor(() => {
      expect(saved).toHaveBeenLastCalledWith({ enabled: true, model: '' });
    });
    await waitFor(() => {
      expect(save).toBeEnabled();
    });
    await fireEvent.click(screen.getByTestId('org-ai-key-clear'));
    await fireEvent.click(save);
    await waitFor(() => {
      expect(saved).toHaveBeenLastCalledWith({ enabled: true, model: '', clearApiKey: true });
    });
  });

  it('says that the server cannot seal a key without its secret key', async () => {
    mount(NONE, () => Promise.reject(new BackendError(409, { reason: 'secret_key_required' })));
    await fireEvent.input(await screen.findByTestId('org-ai-key'), { target: { value: KEY } });
    await fireEvent.click(screen.getByTestId('org-ai-save'));
    expect(await screen.findByTestId('org-ai-problem')).toHaveTextContent(/FVOCI_SECRET_KEY/);
  });

  it('tries the key typed with the model, and says what the provider answered', async () => {
    const { tried } = mount(
      NONE,
      () => Promise.resolve(NONE),
      (apiKey) =>
        Promise.resolve({
          outcome: apiKey === KEY ? 'ok' : 'key_rejected',
          source: 'org',
          model: 'claude-sonnet-5-5',
        }),
    );
    await fireEvent.input(await screen.findByTestId('org-ai-model'), {
      target: { value: 'claude-sonnet-5-5' },
    });
    await fireEvent.input(screen.getByTestId('org-ai-key'), { target: { value: 'sk-ant-wrong' } });
    await fireEvent.click(screen.getByTestId('org-ai-test'));
    expect(await screen.findByTestId('org-ai-problem')).toHaveTextContent(/refused the key/);
    await fireEvent.input(screen.getByTestId('org-ai-key'), { target: { value: KEY } });
    await fireEvent.click(screen.getByTestId('org-ai-test'));
    expect(await screen.findByTestId('org-ai-notice')).toHaveTextContent(/claude-sonnet-5-5/);
    expect(tried).toHaveBeenLastCalledWith(KEY, 'claude-sonnet-5-5');
  });
});
