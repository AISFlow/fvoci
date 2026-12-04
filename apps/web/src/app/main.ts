import { mount, type Component } from 'svelte';

import '../styles/app.css';
import { noteChunkFailure, reloadForNewVersion } from '$lib/chunk-reload.svelte.ts';
import { watchDisplay } from '$lib/display.svelte.ts';
import { startCodeLines } from '$lib/editor/code-lines.svelte.ts';
import { loadFontFaces } from '$lib/fonts.js';
import { watchKeyboard } from '$lib/layout/keyboard.ts';
import { insets, page } from '$lib/layout/room.svelte.ts';
import { watchSystemTheme } from '$lib/theme.svelte.js';

import { startLocale } from './locale.ts';
import { isSharedRoute, readBasePath, Router } from './router.svelte.ts';

const target = document.getElementById('app');
if (!target) throw new Error('index.html has no #app element');

const locale = startLocale();
watchSystemTheme();
watchDisplay();
startCodeLines();
watchKeyboard((height) => {
  insets.keyboard = height;
});
insets.watch();
// The page is what is inside the edges the device keeps: #app has them as padding.
page.attach(target);
loadFontFaces(locale);

const router = new Router(readBasePath(document));
router.listen();

/** Kept inline so an offline or failed entry chunk needs no second network request to tell the reader. */
const ENTRY_FAILURE_TEXT = {
  en: { alert: 'Your boards could not be loaded.', retry: 'Try again' },
  ko: { alert: '보드를 불러오지 못했습니다.', retry: '다시 시도' },
} as const;

function renderEntryFailure(appTarget: HTMLElement): void {
  const text = ENTRY_FAILURE_TEXT[locale];
  const main = document.createElement('main');
  main.className = 'grid min-h-dvh place-items-center p-4';
  const box = document.createElement('div');
  box.className = 'text-center';
  const alert = document.createElement('p');
  alert.className = 'text-lg font-medium';
  alert.setAttribute('role', 'alert');
  alert.textContent = text.alert;
  const retry = document.createElement('button');
  retry.type = 'button';
  retry.className =
    'mt-4 inline-flex h-9 items-center justify-center rounded-md bg-primary px-4 py-2 text-sm font-medium text-primary-foreground roomy:min-h-touch';
  retry.textContent = text.retry;
  retry.addEventListener('click', () => {
    location.reload();
  });
  box.append(alert, retry);
  main.append(box);
  appTarget.replaceChildren(main);
}

async function loadEntryComponent(): Promise<Component<{ router: Router }>> {
  if (router.route.kind === 'passwordReset' || router.route.kind === 'passwordForgot') {
    return (await import('./ResetPasswordApp.svelte')).default;
  }
  if (router.route.kind === 'emailVerify') {
    return (await import('./VerifyEmailApp.svelte')).default;
  }
  if (router.route.kind === 'emailConfirm') {
    return (await import('./ConfirmEmailApp.svelte')).default;
  }
  if (router.route.kind === 'emailRevert') {
    return (await import('./RevertEmailApp.svelte')).default;
  }
  if (router.route.kind === 'form') {
    return (await import('./FormEntry.svelte')).default;
  }
  if (isSharedRoute(router.route)) {
    return (await import('./SharedApp.svelte')).default;
  }
  return (await import('./App.svelte')).default;
}

async function mountEntry(appTarget: HTMLElement): Promise<Record<string, unknown>> {
  let Entry: Component<{ router: Router }>;
  try {
    Entry = await loadEntryComponent();
  } catch {
    if (await noteChunkFailure()) {
      await reloadForNewVersion();
      return {};
    }
    renderEntryFailure(appTarget);
    return {};
  }
  return mount(Entry, { target: appTarget, props: { router } });
}

export default mountEntry(target);
