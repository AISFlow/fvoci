/**
 * Account settings calendar subscription section: issuing a feed link once,
 * copying https:// and webcal:// URLs, warning before rotation, revoking, and
 * recovering from read/write failures.
 */
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import CalendarFeedSection from '$lib/features/account/CalendarFeedSection.svelte';
import type { CalendarFeedStatus, IssuedCalendarFeed } from '$lib/state/calendar-feed.ts';

afterEach(cleanup);

const T0 = Date.UTC(2026, 11, 2);

const sampleIssued = (token = 'secret-token-1'): IssuedCalendarFeed => ({
  active: true,
  createdAt: T0,
  httpsUrl: `https://fvoci.example/api/v1/calendar/${token}.ics`,
  webcalUrl: `webcal://fvoci.example/api/v1/calendar/${token}.ics`,
});

function mountSection(
  options: {
    status?: CalendarFeedStatus;
    read?: () => Promise<CalendarFeedStatus>;
    issue?: () => Promise<IssuedCalendarFeed>;
    revoke?: () => Promise<void>;
  } = {},
) {
  const read = vi.fn(options.read ?? (() => Promise.resolve(options.status ?? { active: false })));
  const issue = vi.fn(options.issue ?? (() => Promise.resolve(sampleIssued())));
  const revoke = vi.fn(options.revoke ?? (() => Promise.resolve()));
  render(CalendarFeedSection, { props: { read, issue, revoke } });
  return { read, issue, revoke };
}

describe('CalendarFeedSection', () => {
  it('issues a feed link, shows https and webcal URLs once, copies them, and clears on Done', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    });

    const { issue } = mountSection();
    expect(
      screen.getByText(/Personal spaces and private diaries are never included\./),
    ).toBeInTheDocument();
    const issueButton = await screen.findByTestId('calendar-feed-issue');
    await fireEvent.click(issueButton);
    expect(issue).toHaveBeenCalledTimes(1);

    const panel = await screen.findByTestId('calendar-feed-issued');
    expect(panel).toHaveFocus();
    expect(within(panel).getByTestId('calendar-feed-https-url')).toHaveTextContent(
      'https://fvoci.example/api/v1/calendar/secret-token-1.ics',
    );
    expect(within(panel).getByTestId('calendar-feed-webcal-url')).toHaveTextContent(
      'webcal://fvoci.example/api/v1/calendar/secret-token-1.ics',
    );

    await fireEvent.click(within(panel).getByTestId('calendar-feed-copy-https'));
    expect(writeText).toHaveBeenCalledWith(
      'https://fvoci.example/api/v1/calendar/secret-token-1.ics',
    );
    expect(within(panel).getByTestId('calendar-feed-copy-https')).toHaveTextContent('Copied');

    await fireEvent.click(within(panel).getByTestId('calendar-feed-copy-webcal'));
    expect(writeText).toHaveBeenCalledWith(
      'webcal://fvoci.example/api/v1/calendar/secret-token-1.ics',
    );
    expect(within(panel).getByTestId('calendar-feed-copy-webcal')).toHaveTextContent('Copied');

    await fireEvent.click(within(panel).getByTestId('calendar-feed-done'));
    expect(screen.queryByTestId('calendar-feed-issued')).toBeNull();
    expect(screen.queryByText(/secret-token-1/)).toBeNull();
    expect(screen.getByTestId('calendar-feed-active')).toBeInTheDocument();
  });

  it('requires confirmation before rotating an active link and re-focuses new URLs', async () => {
    let count = 0;
    const { issue } = mountSection({
      status: { active: true, createdAt: T0, lastUsedAt: T0 + 3_600_000 },
      issue: () => {
        count += 1;
        return Promise.resolve(sampleIssued(`rotated-token-${count}`));
      },
    });

    const rotateBtn = await screen.findByTestId('calendar-feed-rotate');
    expect(screen.getByTestId('calendar-feed-active')).toHaveTextContent('Last synced');
    await fireEvent.click(rotateBtn);

    const dialog = await screen.findByRole('alertdialog');
    expect(dialog).toHaveTextContent('stop working immediately');
    expect(issue).not.toHaveBeenCalled();

    await fireEvent.click(within(dialog).getByRole('button', { name: 'Rotate link' }));
    expect(issue).toHaveBeenCalledTimes(1);
    const panel = await screen.findByTestId('calendar-feed-issued');
    expect(panel).toHaveFocus();
    expect(within(panel).getByTestId('calendar-feed-https-url')).toHaveTextContent(
      'rotated-token-1.ics',
    );

    // Rotate again while the issued panel is still mounted -> focus moves back to the panel.
    await fireEvent.click(screen.getByTestId('calendar-feed-rotate'));
    const secondDialog = await screen.findByRole('alertdialog');
    await fireEvent.click(within(secondDialog).getByRole('button', { name: 'Rotate link' }));
    expect(issue).toHaveBeenCalledTimes(2);
    await vi.waitFor(() => {
      expect(within(panel).getByTestId('calendar-feed-https-url')).toHaveTextContent(
        'rotated-token-2.ics',
      );
      expect(panel).toHaveFocus();
    });
  });

  it('requires confirmation before revoking, returns to inactive state, and focuses Create', async () => {
    const { revoke } = mountSection({
      status: { active: true, createdAt: T0 },
    });

    await fireEvent.click(await screen.findByTestId('calendar-feed-revoke'));
    const dialog = await screen.findByRole('alertdialog');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Revoke subscription' }));

    expect(revoke).toHaveBeenCalledTimes(1);
    const issueBtn = await screen.findByTestId('calendar-feed-issue');
    expect(issueBtn).toBeInTheDocument();
    expect(issueBtn).toHaveFocus();
  });

  it('shows retry UI when loading fails and recovers on retry', async () => {
    let attempts = 0;
    const { read } = mountSection({
      read: () => {
        attempts += 1;
        if (attempts === 1) return Promise.reject(new Error('offline'));
        return Promise.resolve({ active: false });
      },
    });

    const retry = await screen.findByRole('button', { name: 'Try again' });
    await fireEvent.click(retry);
    expect(read).toHaveBeenCalledTimes(2);
    expect(await screen.findByTestId('calendar-feed-issue')).toBeInTheDocument();
  });
});
