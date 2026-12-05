/**
 * The dialogs of a course's exam and meeting ask before `Esc` or their close
 * button drops what was typed; opened and left as they were, or saved, they
 * close at once. What the inputs make of the values they were given (a date,
 * a time, a number, the choices of a select) is no change.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';

import CourseExamDialog from '$lib/features/course/CourseExamDialog.svelte';
import CourseMeetingDialog from '$lib/features/course/CourseMeetingDialog.svelte';
import { CourseStore } from '$lib/state/course.svelte.ts';

import { setup } from '../state/support.ts';

afterEach(cleanup);

async function course(): Promise<CourseStore> {
  const made = setup();
  await made.workspace.load();
  const created = await made.backend.course.createCourse(made.world.workspace.id, {
    title: 'Type Systems',
    visibility: 'open',
  });
  const store = new CourseStore(made.workspace, created.id);
  await store.load();
  return store;
}

async function escape(): Promise<void> {
  await fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
}

const KINDS = [
  {
    name: 'exam',
    component: CourseExamDialog,
    dialog: 'course-exam-dialog',
    close: 'close-exam-dialog',
    title: 'exam-title-input',
    submit: 'exam-submit',
  },
  {
    name: 'meeting',
    component: CourseMeetingDialog,
    dialog: 'course-meeting-dialog',
    close: 'close-meeting-dialog',
    title: 'meeting-title-input',
    submit: 'meeting-submit',
  },
] as const;

describe.each(KINDS)('the dialog of a new $name', (kind) => {
  it('closes at once when nothing was typed', async () => {
    render(kind.component, { props: { open: true, course: await course() } });
    await screen.findByTestId(kind.dialog);
    await escape();
    await waitFor(() => {
      expect(screen.queryByTestId(kind.dialog)).toBeNull();
    });
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('asks before what was typed is dropped, by Esc or its close button', async () => {
    render(kind.component, { props: { open: true, course: await course() } });
    const dialog = await screen.findByTestId(kind.dialog);
    await fireEvent.input(within(dialog).getByTestId(kind.title), {
      target: { value: 'Midterm' },
    });

    await escape();
    const asked = await screen.findByRole('alertdialog');
    expect(asked).toHaveTextContent('What you changed is not saved yet.');
    await fireEvent.click(within(asked).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });
    expect(within(dialog).getByTestId(kind.title)).toHaveValue('Midterm');

    await fireEvent.click(screen.getByTestId(kind.close));
    await fireEvent.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', { name: 'Close anyway' }),
    );
    await waitFor(() => {
      expect(screen.queryByTestId(kind.dialog)).toBeNull();
    });
  });

  it('closes without asking once what was typed is saved', async () => {
    render(kind.component, { props: { open: true, course: await course() } });
    const dialog = await screen.findByTestId(kind.dialog);
    await fireEvent.input(within(dialog).getByTestId(kind.title), {
      target: { value: 'Midterm' },
    });
    await fireEvent.click(within(dialog).getByTestId(kind.submit));
    await waitFor(() => {
      expect(screen.queryByTestId(kind.dialog)).toBeNull();
    });
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });
});
