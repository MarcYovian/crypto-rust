import { expect, test } from '@playwright/test';
import {
    assertSecurityAndWcag,
    attachErrorListeners,
    BASE_URL,
    createUniqueUser,
    loginUser,
    registerUser,
} from './helpers';

test.describe('Auth, Rate-Limiting & Profile Lifecycle', () => {
    test('handles login validation, 429 throttle, profile updates, Telegram token, and logout guard', async ({
        page,
    }) => {
        const { pageErrors, consoleErrors } = attachErrorListeners(page);
        const user = createUniqueUser('auth');
        const throttleEmail = `throttle-probe-${user.uniqueId}@example.com`;
        const updatedName = `Updated Trader ${user.uniqueId}`;
        const updatedPassword = 'NewPassword456!';

        // 1. Visit landing page (/) then navigate to /login
        const homeResponse = await page.goto(`${BASE_URL}/`, { waitUntil: 'load' });
        expect(homeResponse?.status()).toBe(200);
        await expect(page.getByRole('link', { name: /Documentation/i })).toBeVisible();

        // Register a fresh account, then sign out so we can exercise the full /login flow
        await registerUser(page, user);
        await expect(page.getByRole('heading', { level: 1, name: 'Dashboard' })).toBeVisible();
        await page.getByRole('button', { name: /Sign out/i }).click();
        await page.waitForURL('**/login', { timeout: 15000 });
        await expect(page.getByRole('heading', { level: 1, name: /Sign in to your account/i })).toBeVisible();

        // 2. Invalid password error message
        await page.getByLabel('Email address').fill(user.email);
        await page.getByLabel('Password', { exact: true }).fill('WrongPassword999!');
        await page.getByRole('button', { name: /^Sign in$/i }).click();
        await expect(page.getByRole('alert')).toContainText(/These credentials do not match our records/i);

        // 3. 429 throttle alert on a dedicated unique email (login throttle key is login:<email>|<ip>, limit 5/min)
        await page.getByLabel('Email address').fill(throttleEmail);
        for (let attempt = 1; attempt <= 5; attempt++) {
            await page.getByLabel('Password', { exact: true }).fill('WrongPassword999!');
            const responsePromise = page.waitForResponse(
                (res) => res.url().endsWith('/login') && res.request().method() === 'POST',
            );
            await page.getByRole('button', { name: /^Sign in$/i }).click();
            const response = await responsePromise;
            expect(response.status()).not.toBe(429);
            await expect(page.getByRole('alert')).toContainText(/These credentials do not match our records/i);
        }

        // 6th attempt for the same dedicated email must trigger HTTP 429 Too Many Requests
        await page.getByLabel('Password', { exact: true }).fill('WrongPassword999!');
        const throttleResponsePromise = page.waitForResponse(
            (res) => res.url().endsWith('/login') && res.request().method() === 'POST',
        );
        await page.getByRole('button', { name: /^Sign in$/i }).click();
        const throttleResponse = await throttleResponsePromise;
        expect(throttleResponse.status()).toBe(429);
        await expect(page.getByText(/429|Too Many Requests/i).first()).toBeVisible({ timeout: 10000 });

        // 4. Valid login with our unthrottled user -> navigate to /profile
        await loginUser(page, user.email, user.password);
        await page.waitForURL('**/dashboard', { timeout: 15000 });

        await page.goto(`${BASE_URL}/profile`, { waitUntil: 'load' });
        await expect(page.getByRole('heading', { level: 1, name: 'Profile & Telegram' })).toBeVisible();
        await assertSecurityAndWcag(page, '/profile');

        // 5. Update display name
        await page.locator('#profile-name').fill(updatedName);
        await page.getByRole('button', { name: /Save Profile/i }).click();
        await expect(page.getByText('Updated', { exact: true })).toBeVisible({ timeout: 10000 });
        await expect(page.locator('header').getByText(updatedName)).toBeVisible();

        // 6. Update password
        await page.locator('#current_password').fill(user.password);
        await page.locator('#new_password').fill(updatedPassword);
        await page.locator('#password_confirmation').fill(updatedPassword);
        await page.getByRole('button', { name: /Update Password/i }).click();
        await expect(page.getByText('Password Updated', { exact: true })).toBeVisible({ timeout: 10000 });

        // 7. Generate Telegram link token UI
        await page.getByRole('button', { name: /Generate Linking Token/i }).click();
        await expect(page.locator('code').filter({ hasText: /^\/start\s+\S+/ })).toBeVisible({ timeout: 10000 });
        await expect(page.getByRole('button', { name: /Copy Command/i })).toBeVisible();

        // 8. Logout -> verify /dashboard redirects back to /login
        await page.getByRole('button', { name: /Sign out/i }).click();
        await page.waitForURL('**/login', { timeout: 15000 });

        await page.goto(`${BASE_URL}/dashboard`, { waitUntil: 'load' });
        await page.waitForURL('**/login', { timeout: 15000 });
        await expect(page.getByRole('heading', { level: 1, name: /Sign in to your account/i })).toBeVisible();

        expect(pageErrors).toEqual([]);
        const unexpectedConsoleErrors = consoleErrors.filter(
            (msg) => !msg.includes('status of 429') && !msg.includes('429'),
        );
        expect(unexpectedConsoleErrors).toEqual([]);
    });
});
