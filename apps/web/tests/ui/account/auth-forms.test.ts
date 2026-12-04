/**
 * What the forms of signing in and making an account do between the reader's
 * keys and the server: Caps Lock said under every password field, the focus at
 * the first field of the form turned to, the address typed carried to the page
 * of a forgotten password, names and addresses left as typed, and one request
 * at a time with a spinner on the button.
 */
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import PasswordInput from '$lib/components/password/PasswordInput.svelte';
import SignInPage from '$lib/features/account/SignInPage.svelte';
import { m } from '$lib/i18n/paraglide/messages.js';
import { emailOfForgotPassword } from '$lib/logic/recovery-links.ts';

afterEach(cleanup);

function signIn(options: Record<string, unknown> = {}, onSignIn = vi.fn(() => Promise.resolve())) {
  render(SignInPage, {
    onSignIn,
    onRegister: vi.fn(() => Promise.resolve('made' as const)),
    forgotHref: '/base/forgot-password',
    optionsOf: () => Promise.resolve({ registrationOpen: true, mailEnabled: true, ...options }),
  });
  return onSignIn;
}

describe('Caps Lock', () => {
  it('is said under a password field while a key pressed in it says it is on', async () => {
    render(PasswordInput, { id: 'pw', value: '' });
    const field = screen.getByTestId('pw-caps-lock');
    const input = document.getElementById('pw') as HTMLInputElement;
    expect(field).toBeEmptyDOMElement();
    expect(field).toHaveAttribute('role', 'status');
    expect(input).not.toHaveAttribute('aria-describedby');

    await fireEvent.keyDown(input, { key: 'A', modifierCapsLock: true });
    expect(field).toHaveTextContent(m.account_caps_lock_on());
    expect(input).toHaveAttribute('aria-describedby', 'pw-caps-lock');

    await fireEvent.keyUp(input, { key: 'a', modifierCapsLock: false });
    expect(field).toBeEmptyDOMElement();

    await fireEvent.keyDown(input, { key: 'A', modifierCapsLock: true });
    await fireEvent.blur(input);
    expect(field).toBeEmptyDOMElement();
  });

  it('takes a bare keydown, as a browser’s autofill sends, for no warning', async () => {
    render(PasswordInput, { id: 'pw', value: '' });
    const input = document.getElementById('pw') as HTMLInputElement;
    await fireEvent.keyDown(input, { key: 'A', modifierCapsLock: true });
    expect(screen.getByTestId('pw-caps-lock')).toHaveTextContent(m.account_caps_lock_on());
    await fireEvent(input, new Event('keydown', { bubbles: true }));
    expect(screen.getByTestId('pw-caps-lock')).toBeEmptyDOMElement();
  });

  it('keeps what else describes the field beside it', async () => {
    render(PasswordInput, { id: 'pw', value: '', ariaDescribedby: 'pw-problem' });
    const input = document.getElementById('pw') as HTMLInputElement;
    await fireEvent.keyDown(input, { key: 'A', modifierCapsLock: true });
    expect(input).toHaveAttribute('aria-describedby', 'pw-problem pw-caps-lock');
  });

  it('is said on the sign-in page and on the form that makes an account', async () => {
    signIn();
    await fireEvent.keyDown(screen.getByLabelText(/^password$/i), { modifierCapsLock: true });
    expect(screen.getByTestId('account-password-caps-lock')).toHaveTextContent(
      m.account_caps_lock_on(),
    );
    await fireEvent.click(await screen.findByRole('button', { name: m.account_to_register() }));
    await fireEvent.keyDown(screen.getByLabelText(/^confirm password$/i), {
      modifierCapsLock: true,
    });
    expect(screen.getByTestId('account-password-confirm-caps-lock')).toHaveTextContent(
      m.account_caps_lock_on(),
    );
  });
});

describe('the sign-in page', () => {
  it('signs in at an address, left as typed, and asks no handle of a new account', async () => {
    signIn();
    const login = screen.getByLabelText(m.account_login());
    expect(login).toHaveAttribute('type', 'email');
    expect(login).toHaveAttribute('name', 'email');
    expect(login).toHaveAttribute('autocomplete', 'email');
    expect(login).toHaveAttribute('autocapitalize', 'none');
    expect(login).toHaveAttribute('autocorrect', 'off');
    expect(login).toHaveAttribute('spellcheck', 'false');
    await fireEvent.click(await screen.findByRole('button', { name: m.account_to_register() }));
    expect(screen.queryByRole('textbox', { name: /username|아이디/i })).toBeNull();
    const email = screen.getByLabelText(m.account_email());
    expect(email).toHaveAttribute('spellcheck', 'false');
    expect(email).toHaveAttribute('autocapitalize', 'none');
    expect(screen.getByLabelText(m.account_display_name())).not.toBeRequired();
    // The address first, then the name, then the password.
    const form = screen.getByTestId('register-form');
    const order = [...form.querySelectorAll('input[name]')].map((field) =>
      field.getAttribute('name'),
    );
    expect(
      order.filter((name) => ['email', 'displayName', 'password'].includes(name ?? '')),
    ).toEqual(['email', 'displayName', 'password']);
  });

  it('tells a password that is the handle the address makes as unmet, as the server refuses it', async () => {
    signIn();
    await fireEvent.click(await screen.findByRole('button', { name: m.account_to_register() }));
    await fireEvent.input(screen.getByLabelText(m.account_email()), {
      target: { value: 'alex.1234+work@example.com' },
    });
    const password = screen.getByLabelText(/^password$/i);
    const distinct = screen.getByTestId('password-rule-distinct');
    // Long enough and of three classes: only the handle `alex.1234` makes it unmet.
    await fireEvent.input(password, { target: { value: 'Alex.1234' } });
    expect(screen.getByTestId('password-rule-classes')).toHaveTextContent('✓');
    expect(distinct).toHaveTextContent('•');
    await fireEvent.input(password, { target: { value: 'alex.12345' } });
    expect(distinct).toHaveTextContent('✓');
  });

  it('puts the focus in the first field of the form it turns to', async () => {
    signIn();
    await fireEvent.click(await screen.findByRole('button', { name: m.account_to_register() }));
    await tick();
    expect(screen.getByLabelText(m.account_email())).toHaveFocus();
    await fireEvent.click(screen.getByRole('button', { name: m.account_to_sign_in() }));
    await tick();
    expect(screen.getByLabelText(m.account_login())).toHaveFocus();
  });

  it('puts the focus in the name of the organization once working together is chosen', async () => {
    signIn();
    await fireEvent.click(await screen.findByRole('button', { name: m.account_to_register() }));
    await fireEvent.click(await screen.findByTestId('register-together'));
    await tick();
    const name = screen.getByTestId('register-organization-name');
    expect(name).toHaveFocus();
    expect(name).toHaveAttribute('maxlength', '64');
  });

  it('carries an address typed to sign in to the page of a forgotten password', async () => {
    signIn();
    const link = await screen.findByRole('link', { name: m.reset_forgot() });
    expect(link).toHaveAttribute('href', '/base/forgot-password');
    const login = screen.getByLabelText(m.account_login());
    // What is no address yet: the page starts empty.
    await fireEvent.input(login, { target: { value: 'grace' } });
    expect(link).toHaveAttribute('href', '/base/forgot-password');
    await fireEvent.input(login, { target: { value: ' grace+work@example.com ' } });
    const href = link.getAttribute('href') ?? '';
    expect(href).toBe('/base/forgot-password#email=grace%2Bwork%40example.com');
    // In the fragment, which no request carries to the server.
    expect(emailOfForgotPassword(new URL(href, 'http://x').hash)).toBe('grace+work@example.com');
  });

  it('sends one request at a time, with a spinner on the busy button', async () => {
    let finish = (): void => undefined;
    const onSignIn = signIn(
      {},
      vi.fn(
        () =>
          new Promise<void>((resolve) => {
            finish = resolve;
          }),
      ),
    );
    await fireEvent.input(screen.getByLabelText(m.account_login()), { target: { value: 'grace' } });
    await fireEvent.input(screen.getByLabelText(/^password$/i), { target: { value: 'pw' } });
    const form = screen.getByTestId('sign-in-form');
    await fireEvent.submit(form);
    await fireEvent.submit(form);
    expect(onSignIn).toHaveBeenCalledOnce();
    const button = screen.getByTestId('account-submit');
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute('aria-busy', 'true');
    expect(button.querySelector('svg.animate-spin')).not.toBeNull();
    finish();
    await vi.waitFor(() => {
      expect(button).not.toHaveAttribute('aria-busy');
    });
    expect(button).toBeEnabled();
  });
});
