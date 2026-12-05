/**
 * The AI assistant of a card or a page (features/ai/AiAssist.svelte): shown
 * only where the workspace has it; one who may only read summarizes and
 * copies, one who may edit also improves, makes a checklist and puts the
 * suggestion in the body. The answer is shown as it comes; what came before a
 * refusal is no suggestion, and nothing of it is offered. And the diary's
 * screens have no way to the assistant at all.
 */
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';

import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import AiAssist from '$lib/features/ai/AiAssist.svelte';
import { assistProblem } from '$lib/features/ai/ai-problem.ts';
import { m } from '$lib/i18n/paraglide/messages.js';
import {
  offersAssistant,
  type AiAsk,
  type AiAvailability,
  type Assistant,
} from '$lib/state/assistant.ts';
import { BackendError } from '$lib/state/backend.ts';

afterEach(cleanup);

const TARGET = { kind: 'card', boardId: 'b1', cardId: 'c1' } as const;

/**
 * An assistant that answers each ask with `pieces`, one by one, or refuses
 * with `refusal` after them; `truncated` says the answer stopped at its length.
 */
function assistantOf(
  available: boolean,
  pieces: string[] = ['- [ ] 배포 ', '준비'],
  refusal?: BackendError,
  truncated = false,
): Assistant & { asks: AiAsk[] } {
  const asks: AiAsk[] = [];
  return {
    asks,
    available: () => Promise.resolve(available),
    suggest: (_, ask, onText) => {
      asks.push(ask);
      for (const piece of pieces) onText(piece);
      if (refusal) return Promise.reject(refusal);
      return Promise.resolve({ result: pieces.join(''), model: 'claude-opus-5-5', truncated });
    },
  };
}

async function open(): Promise<void> {
  await fireEvent.click(await screen.findByTestId('ai-assist'));
  await screen.findByTestId('ai-assist-panel');
}

describe('the AI assistant of a card or a page', () => {
  it('is not there where the workspace does not have it', async () => {
    const assistant = assistantOf(false);
    render(AiAssist, { props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: true } });
    await Promise.resolve();
    await Promise.resolve();
    expect(screen.queryByTestId('ai-assist')).toBeNull();
  });

  it('lets one who may only read summarize and copy, and nothing else', async () => {
    const assistant = assistantOf(true);
    const insert = vi.fn(() => Promise.resolve(true));
    render(AiAssist, {
      props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: false, insert },
    });
    await open();
    expect(screen.queryByTestId('ai-assist-improve')).toBeNull();
    expect(screen.queryByTestId('ai-assist-checklist')).toBeNull();
    expect(screen.queryByTestId('ai-assist-quiz')).toBeNull();
    await fireEvent.click(screen.getByTestId('ai-assist-summarize'));
    await screen.findByTestId('ai-assist-copy');
    expect(screen.queryByTestId('ai-assist-insert')).toBeNull();
    expect(assistant.asks).toEqual([
      { target: TARGET, action: 'summarize', prompt: '', includeAttachments: true },
    ]);
  });

  it('shows the answer as it comes and puts it at the end of the body for one who may edit', async () => {
    const assistant = assistantOf(true);
    const insert = vi.fn((markdown: string) => Promise.resolve(markdown !== ''));
    render(AiAssist, {
      props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: true, insert },
    });
    await open();
    expect(screen.queryByTestId('ai-assist-quiz')).toBeNull();
    await fireEvent.input(screen.getByTestId('ai-assist-prompt'), {
      target: { value: '배포 일정' },
    });
    await fireEvent.click(screen.getByTestId('ai-assist-checklist'));
    expect((await screen.findByTestId('ai-assist-result')).textContent).toContain(
      '- [ ] 배포 준비',
    );
    await fireEvent.click(await screen.findByTestId('ai-assist-insert'));
    await waitFor(() => {
      expect(insert).toHaveBeenCalledWith('- [ ] 배포 준비');
    });
    expect(await screen.findByRole('status')).toHaveTextContent(/end of the body/);
    expect(assistant.asks[0]).toEqual({
      target: TARGET,
      action: 'checklist',
      prompt: '배포 일정',
      includeAttachments: true,
    });
  });

  it('lets the reader toggle attached documents off before asking', async () => {
    const assistant = assistantOf(true, ['요약 결과']);
    render(AiAssist, {
      props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: true },
    });
    await open();
    const toggle = screen.getByTestId('ai-assist-include-attachments');
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    await fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    await fireEvent.click(screen.getByTestId('ai-assist-summarize'));
    await screen.findByTestId('ai-assist-result');
    expect(assistant.asks).toEqual([
      { target: TARGET, action: 'summarize', prompt: '', includeAttachments: false },
    ]);
  });

  it('offers nothing of an answer the model declined, and says so', async () => {
    const assistant = assistantOf(true, ['반쯤'], new BackendError(409, { reason: 'ai_refused' }));
    render(AiAssist, {
      props: {
        assistant,
        workspaceId: 'w1',
        target: TARGET,
        canEdit: true,
        insert: () => Promise.resolve(true),
      },
    });
    await open();
    await fireEvent.click(screen.getByTestId('ai-assist-improve'));
    expect(await screen.findByTestId('ai-assist-problem')).toHaveTextContent(/declined/);
    expect(screen.queryByTestId('ai-assist-result')).toBeNull();
    expect(screen.queryByTestId('ai-assist-copy')).toBeNull();
    expect(screen.queryByTestId('ai-assist-insert')).toBeNull();
  });

  it('says an answer was cut short, and copies a rewrite cut short but never puts it in the body', async () => {
    const assistant = assistantOf(true, ['고친 본문의 앞'], undefined, true);
    render(AiAssist, {
      props: {
        assistant,
        workspaceId: 'w1',
        target: TARGET,
        canEdit: true,
        insert: () => Promise.resolve(true),
      },
    });
    await open();
    await fireEvent.click(screen.getByTestId('ai-assist-improve'));
    expect(await screen.findByTestId('ai-assist-truncated')).toHaveTextContent(
      /length limit.*not put in the body/,
    );
    expect(screen.getByTestId('ai-assist-copy')).toBeInTheDocument();
    expect(screen.queryByTestId('ai-assist-insert')).toBeNull();

    // A checklist cut short is a list of fewer tasks: it may still go in the body.
    await fireEvent.click(screen.getByTestId('ai-assist-checklist'));
    await screen.findByTestId('ai-assist-insert');
    expect(screen.getByTestId('ai-assist-truncated')).not.toHaveTextContent(/not put/);
  });

  it('says so when the suggestion could not be put in the body', async () => {
    const assistant = assistantOf(true);
    render(AiAssist, {
      props: {
        assistant,
        workspaceId: 'w1',
        target: TARGET,
        canEdit: true,
        insert: () => Promise.reject(new Error('the editor did not load')),
      },
    });
    await open();
    await fireEvent.click(screen.getByTestId('ai-assist-summarize'));
    await fireEvent.click(await screen.findByTestId('ai-assist-insert'));
    expect(await screen.findByTestId('ai-assist-problem')).toHaveTextContent(/Copy the suggestion/);
  });

  it('says what the organization has to do where it has no key', async () => {
    const assistant = assistantOf(true, [], new BackendError(503, { reason: 'ai_not_configured' }));
    render(AiAssist, { props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: true } });
    await open();
    await fireEvent.click(screen.getByTestId('ai-assist-summarize'));
    expect(await screen.findByTestId('ai-assist-problem')).toHaveTextContent(/administrator/);
  });

  it('explains when a document is too long for a full rewrite and suggests Summarize', async () => {
    const tooLong = new BackendError(400, {
      errors: [{ pointer: '/blockId', reason: 'too_long', detail: 'too long to rewrite' }],
    });
    expect(assistProblem(tooLong)).toBe(m.ai_refused_too_long());
    expect(assistProblem(tooLong)).toMatch(/too long.*Summarize/i);
    expect(
      assistProblem(
        new BackendError(400, {
          errors: [{ pointer: '/prompt', reason: 'too_long', detail: 'prompt too long' }],
        }),
      ),
    ).toBe(m.ai_refused_failed());
    expect(
      assistProblem(
        new BackendError(400, {
          errors: [{ pointer: '/blockId', reason: 'invalid', detail: 'bad block' }],
        }),
      ),
    ).toBe(m.ai_refused_failed());

    const assistant = assistantOf(true, [], tooLong);
    render(AiAssist, { props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: true } });
    await open();
    await fireEvent.click(screen.getByTestId('ai-assist-improve'));
    expect(await screen.findByTestId('ai-assist-problem')).toHaveTextContent(
      m.ai_refused_too_long(),
    );
  });

  it('recovers from a transient availability failure via retry or window focus without re-polling unconfigured workspaces', async () => {
    let w1Calls = 0;
    const transient: Assistant = {
      available: () => Promise.resolve(false),
      availability: () => {
        w1Calls += 1;
        return Promise.resolve(w1Calls === 1 ? 'failed' : 'available');
      },
      suggest: () => Promise.resolve({ result: '요약', model: 'm', truncated: false }),
    };

    const first = render(AiAssist, {
      props: { assistant: transient, workspaceId: 'w1', target: TARGET, canEdit: true },
    });
    // Transient failure exposes a retry button on the current screen.
    const retryBtn = await screen.findByTestId('ai-assist-retry');
    await fireEvent.click(retryBtn);
    // Retrying succeeds and opens the assistant panel directly.
    expect(await screen.findByTestId('ai-assist-panel')).toBeInTheDocument();
    expect(w1Calls).toBe(2);
    first.unmount();

    // Also recovers automatically on window focus when transient failure occurred.
    let focusCalls = 0;
    const focusRecovery: Assistant = {
      available: () => Promise.resolve(false),
      availability: () => {
        focusCalls += 1;
        return Promise.resolve(focusCalls === 1 ? 'failed' : 'available');
      },
      suggest: () => Promise.resolve({ result: '요약', model: 'm', truncated: false }),
    };
    const second = render(AiAssist, {
      props: { assistant: focusRecovery, workspaceId: 'w1', target: TARGET, canEdit: true },
    });
    await screen.findByTestId('ai-assist-retry');
    await fireEvent.focus(window);
    expect(await screen.findByTestId('ai-assist')).toBeInTheDocument();
    expect(focusCalls).toBe(2);
    second.unmount();

    // Genuinely unconfigured (`'unavailable'`) renders nothing and never re-polls on focus.
    let unconfiguredCalls = 0;
    const unconfigured: Assistant = {
      available: () => Promise.resolve(false),
      availability: () => {
        unconfiguredCalls += 1;
        return Promise.resolve('unavailable');
      },
      suggest: () => Promise.resolve({ result: '', model: 'm', truncated: false }),
    };
    render(AiAssist, {
      props: { assistant: unconfigured, workspaceId: 'w2', target: TARGET, canEdit: true },
    });
    await Promise.resolve();
    await Promise.resolve();
    expect(screen.queryByTestId('ai-assist')).toBeNull();
    expect(screen.queryByTestId('ai-assist-retry')).toBeNull();
    await fireEvent.focus(window);
    await Promise.resolve();
    expect(unconfiguredCalls).toBe(1);
  });

  it('keeps the Retry button mounted with aria-busy and preserves keyboard focus across a failing retry', async () => {
    const resolvers: ((state: AiAvailability) => void)[] = [];
    const assistant: Assistant = {
      available: () => Promise.resolve(false),
      availability: () =>
        new Promise<AiAvailability>((resolve) => {
          resolvers.push(resolve);
        }),
      suggest: () => Promise.resolve({ result: '요약', model: 'm', truncated: false }),
    };

    render(AiAssist, {
      props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: true },
    });
    resolvers[0]?.('failed');
    const retryBtn = await screen.findByTestId('ai-assist-retry');
    const statusRegion = screen.getByRole('status');
    expect(statusRegion).toHaveTextContent('');

    retryBtn.focus();
    expect(document.activeElement).toBe(retryBtn);

    // Trigger retry: button stays mounted, announces pending status, and keeps keyboard focus.
    await fireEvent.click(retryBtn);
    await tick();
    expect(screen.getByTestId('ai-assist-retry')).toBe(retryBtn);
    expect(retryBtn).toHaveAttribute('aria-busy', 'true');
    expect(retryBtn).toHaveAttribute('aria-disabled', 'true');
    expect(document.activeElement).toBe(retryBtn);
    expect(statusRegion).toHaveTextContent(/Loading/);

    // Second check also fails: exact same button keeps focus and clears busy state.
    resolvers[1]?.('failed');
    await waitFor(() => {
      expect(retryBtn).not.toHaveAttribute('aria-busy');
    });
    expect(screen.getByTestId('ai-assist-retry')).toBe(retryBtn);
    expect(document.activeElement).toBe(retryBtn);
    expect(statusRegion).toHaveTextContent('');

    // Third attempt succeeds and opens the panel.
    await fireEvent.click(retryBtn);
    resolvers[2]?.('available');
    expect(await screen.findByTestId('ai-assist-panel')).toBeInTheDocument();
  });

  it('resets pending retry state when switching workspaces so workspace B neither auto-opens nor double-queries', async () => {
    let resolveW1Retry: ((state: AiAvailability) => void) | undefined;
    let resolveW2Initial: ((state: AiAvailability) => void) | undefined;
    let w1Calls = 0;
    let w2Calls = 0;
    const assistant: Assistant = {
      available: () => Promise.resolve(false),
      availability: (wsId) => {
        if (wsId === 'w1') {
          w1Calls += 1;
          if (w1Calls === 1) return Promise.resolve('failed');
          return new Promise<AiAvailability>((resolve) => {
            resolveW1Retry = resolve;
          });
        }
        w2Calls += 1;
        return new Promise<AiAvailability>((resolve) => {
          resolveW2Initial = resolve;
        });
      },
      suggest: () => Promise.resolve({ result: '요약', model: 'm', truncated: false }),
    };

    const view = render(AiAssist, {
      props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: true },
    });
    const retryBtn = await screen.findByTestId('ai-assist-retry');
    await fireEvent.click(retryBtn);
    expect(w1Calls).toBe(2);

    // Switch to workspace B while workspace A's retry (`openAfterRetry = true`) is still pending.
    await view.rerender({ assistant, workspaceId: 'w2', target: TARGET, canEdit: true });
    expect(w2Calls).toBe(1);

    // Window focus during workspace B's initial load must NOT double-query workspace B.
    await fireEvent.focus(window);
    expect(w2Calls).toBe(1);

    // Workspace B resolves `'available'` — must show closed trigger button, NOT auto-open panel!
    resolveW2Initial?.('available');
    expect(await screen.findByTestId('ai-assist')).toBeInTheDocument();
    expect(screen.queryByTestId('ai-assist-panel')).toBeNull();

    // Workspace A's late retry resolution must also be ignored.
    resolveW1Retry?.('available');
    await Promise.resolve();
    await tick();
    expect(screen.queryByTestId('ai-assist-panel')).toBeNull();
    expect(w2Calls).toBe(1);
  });

  it('ignores stale insert completion notice/problem once a new ask request has begun', async () => {
    let call = 0;
    let resolveSecondSuggest: (() => void) | undefined;
    const assistant: Assistant = {
      available: () => Promise.resolve(true),
      suggest: (_ws, _ask, onText) => {
        call += 1;
        if (call === 1) {
          onText('첫 제안');
          return Promise.resolve({ result: '첫 제안', model: 'm', truncated: false });
        }
        onText('둘째 조각');
        return new Promise((resolve) => {
          resolveSecondSuggest = () => {
            resolve({ result: '둘째 제안', model: 'm', truncated: false });
          };
        });
      },
    };

    const insertResolvers: ((ok: boolean) => void)[] = [];
    const insert = vi.fn(
      () =>
        new Promise<boolean>((resolve) => {
          insertResolvers.push(resolve);
        }),
    );

    render(AiAssist, {
      props: { assistant, workspaceId: 'w1', target: TARGET, canEdit: true, insert },
    });
    await open();
    await fireEvent.click(screen.getByTestId('ai-assist-summarize'));
    await fireEvent.click(await screen.findByTestId('ai-assist-insert'));
    expect(insert).toHaveBeenCalledTimes(1);

    // Start request B before request A's `insert()` resolves.
    await fireEvent.click(screen.getByTestId('ai-assist-checklist'));
    expect(await screen.findByTestId('ai-assist-result')).toHaveTextContent('둘째 조각');

    // Request A's `insert()` finishes now — flush Svelte DOM and verify `[role="status"]` is absent!
    insertResolvers[0]?.(true);
    await Promise.resolve();
    await tick();
    expect(document.querySelector('[role="status"]')).toBeNull();
    expect(screen.queryByTestId('ai-assist-problem')).toBeNull();

    // Finish request B: still no stale status before inserting request B.
    resolveSecondSuggest?.();
    await Promise.resolve();
    await tick();
    expect(document.querySelector('[role="status"]')).toBeNull();

    // Insert request B normally — DOM status appears with expected text.
    const secondInsertBtn = await screen.findByTestId('ai-assist-insert');
    await fireEvent.click(secondInsertBtn);
    insertResolvers[1]?.(true);
    await Promise.resolve();
    await tick();
    const statusNode = document.querySelector('[role="status"]');
    expect(statusNode).not.toBeNull();
    expect(statusNode).toHaveTextContent(/end of the body/);
  });

  it('targets a course unit with self-check quiz for both editor and read-only reader', async () => {
    const unitTarget = { kind: 'unit', courseId: 'cr1', unitId: 'u1' } as const;
    const rawQuiz = [
      '```markdown',
      '<details>',
      '<summary>Q1. 소유권이란?</summary>',
      '각 값은 하나의 소유자를 가집니다.',
      '</details>',
      '<details>',
      '<summary>Q2. 빌림 규칙은?</summary>',
      '가변 참조는 하나만 존재합니다.',
      '</details>',
      '```',
    ].join('\n');
    const editorAssistant = assistantOf(true, [rawQuiz]);
    const insert = vi.fn(() => Promise.resolve(true));
    const editorView = render(AiAssist, {
      props: {
        assistant: editorAssistant,
        workspaceId: 'w1',
        target: unitTarget,
        canEdit: true,
        insert,
      },
    });
    await open();
    expect(screen.getByTestId('ai-assist-include-attachments')).toHaveAttribute(
      'aria-label',
      m.ai_assist_include_attachments(),
    );
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    });
    await fireEvent.click(screen.getByTestId('ai-assist-quiz'));
    await fireEvent.click(await screen.findByTestId('ai-assist-copy'));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledTimes(1);
    });
    const copiedArg = (writeText.mock.calls[0] as unknown as [string])[0];
    expect(copiedArg).not.toContain('```');
    expect(copiedArg).toContain('<details>\n<summary>Q1. 소유권이란?</summary>\n\n');
    expect(copiedArg).toContain('</details>\n\n<details>');
    await fireEvent.click(screen.getByTestId('ai-assist-insert'));
    await waitFor(() => {
      expect(insert).toHaveBeenCalledTimes(1);
    });
    const insertedArg = (insert.mock.calls[0] as unknown as [string])[0];
    expect(insertedArg).toBe(copiedArg);
    expect(editorAssistant.asks).toEqual([
      { target: unitTarget, action: 'quiz', prompt: '', includeAttachments: true },
    ]);
    editorView.unmount();

    const viewerAssistant = assistantOf(true, ['핵심 요약']);
    render(AiAssist, {
      props: {
        assistant: viewerAssistant,
        workspaceId: 'w1',
        target: unitTarget,
        canEdit: false,
        insert,
      },
    });
    await open();
    expect(screen.queryByTestId('ai-assist-improve')).toBeNull();
    expect(screen.queryByTestId('ai-assist-checklist')).toBeNull();
    expect(screen.getByTestId('ai-assist-quiz')).toBeInTheDocument();
    await fireEvent.click(screen.getByTestId('ai-assist-summarize'));
    await screen.findByTestId('ai-assist-copy');
    expect(screen.queryByTestId('ai-assist-insert')).toBeNull();
    expect(viewerAssistant.asks).toEqual([
      { target: unitTarget, action: 'summarize', prompt: '', includeAttachments: true },
    ]);
  });
});

describe('where the assistant is offered at all', () => {
  it('is a workspace of an organization, to all but its guests', () => {
    const shared = { id: 'w1', title: 'Team', orgId: 'o1', kind: 'shared' } as const;
    expect(offersAssistant({ ...shared, role: 'admin' })).toBe(true);
    expect(offersAssistant({ ...shared, role: 'member' })).toBe(true);
    expect(offersAssistant({ ...shared, role: 'guest' })).toBe(false);
    expect(offersAssistant({ ...shared, kind: 'personal', role: 'admin' })).toBe(false);
    expect(offersAssistant(undefined)).toBe(false);
  });
});

/** Every file under `dir`. */
function filesIn(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? filesIn(path) : [path];
  });
}

describe('a diary', () => {
  it('has no way to the assistant on any of its screens', () => {
    const root = join(import.meta.dirname, '../../../src');
    const screens = [
      ...filesIn(join(root, 'lib/features/diary')),
      ...filesIn(join(root, 'app')).filter((path) => /[/\\]Diary[^/\\]*\.svelte$/.test(path)),
    ];
    expect(screens.length).toBeGreaterThan(3);
    for (const path of screens) {
      const text = readFileSync(path, 'utf8');
      expect(text, path).not.toMatch(/AiAssist|backend\.assistant|features\/ai\//);
    }
  });
});
