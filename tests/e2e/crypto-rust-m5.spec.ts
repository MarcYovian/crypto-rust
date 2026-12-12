import { expect, test } from '@playwright/test';
import {
    assertSecurityAndWcag,
    attachErrorListeners,
    BASE_URL,
    createUniqueUser,
    registerUser,
    selectMockExchange,
} from './helpers';

const NAV_HREFS = ['/dashboard', '/chart', '/signals', '/trades', '/market-data', '/risk', '/credentials', '/profile'];

const AUDIT_ROUTES = ['/dashboard', '/credentials', '/risk', '/signals', '/trades', '/market-data'];

test.describe('CryptoRust M5 Full-Stack E2E & WCAG 2.2 AA Audit', () => {
    test('completes auth, dashboard, credentials, signals, trades, risk, market-data, and security/WCAG checks', async ({
        page,
    }) => {
        const { pageErrors, consoleErrors } = attachErrorListeners(page);
        const user = createUniqueUser('m5');

        // 1. Auth & Dashboard (/register -> /dashboard)
        await registerUser(page, user);
        await expect(page.getByRole('heading', { level: 1, name: 'Dashboard' })).toBeVisible();

        // Verify AppShell nav links
        const primaryNav = page.getByRole('navigation', { name: 'Primary' });
        for (const href of NAV_HREFS) {
            await expect(primaryNav.locator(`a[href="${href}"]`)).toBeVisible();
        }

        // Verify Dashboard sections
        await expect(page.getByRole('heading', { name: /Live Exchange Balance & PnL/i })).toBeVisible();
        await expect(page.getByRole('link', { name: /Connect Exchange API/i })).toBeVisible();
        await expect(page.getByRole('heading', { name: /Portfolio Equity/i })).toBeVisible();
        await expect(page.getByRole('heading', { name: /Active Positions/i })).toBeVisible();
        await expect(page.getByText('Autopilot Worker', { exact: true })).toBeVisible();
        await expect(page.getByText('Market Ingest', { exact: true })).toBeVisible();

        // 2. Credentials (/credentials)
        await page.goto(`${BASE_URL}/credentials`, { waitUntil: 'load' });
        await expect(page.getByRole('heading', { level: 1, name: 'Credentials' })).toBeVisible();

        // 2a. Submit MOCK key with WITHDRAW -> expect rejection, 0 rows saved
        await selectMockExchange(page);
        await page.locator('#label').fill('Mock Withdraw Test');
        await page.locator('#api_key').fill('mock_WITHDRAW_key_123456');
        await page.locator('#api_secret').fill('mock_secret_1234567890');
        await page.getByRole('button', { name: /Verify & Connect Account/i }).click();

        await expect(page.getByText(/WITHDRAWAL_PERMISSION_NOT_ALLOWED/i)).toBeVisible({ timeout: 10000 });
        await expect(page.getByRole('button', { name: /Shred Key/i })).toHaveCount(0);

        // 2b. Submit valid MOCK key -> expect masked key (...) and then shred it
        await selectMockExchange(page);
        await page.locator('#label').fill('Mock Valid Key');
        await page.locator('#api_key').fill('mockValidKey12345678');
        await page.locator('#api_secret').fill('mockValidSecret12345678');
        await page.getByRole('button', { name: /Verify & Connect Account/i }).click();

        await expect(page.getByText('Mock Valid Key')).toBeVisible({ timeout: 10000 });
        await expect(page.getByText(/\.\.\./).first()).toBeVisible();
        await expect(page.getByRole('button', { name: /Shred Key/i })).toHaveCount(1);

        // Shred / delete the key
        await page.getByRole('button', { name: /Shred Key/i }).click();
        await expect(page.getByRole('dialog')).toBeVisible();
        await page.getByRole('button', { name: /Confirm Shred Key/i }).click();
        await expect(page.getByRole('button', { name: /Shred Key/i })).toHaveCount(0, { timeout: 10000 });

        // Re-connect a MOCK key so Signals validation runs deterministically against MockConnector (BTCUSDT=64000)
        await selectMockExchange(page);
        await page.locator('#label').fill('Mock Signal Runner');
        await page.locator('#api_key').fill('mockSignalKey12345678');
        await page.locator('#api_secret').fill('mockSignalSecret12345678');
        await page.getByRole('button', { name: /Verify & Connect Account/i }).click();
        await expect(page.getByText('Mock Signal Runner')).toBeVisible({ timeout: 10000 });

        // 3. Signals & Trades (/signals, /trades)
        await page.goto(`${BASE_URL}/signals`, { waitUntil: 'load' });
        await expect(page.getByRole('heading', { level: 1, name: 'Signals' })).toBeVisible();

        // 3a. Invalid signal -> REJECTED badge & reason
        await page.locator('#signal-raw-text').fill('INVALID SIGNAL WITHOUT SYMBOL OR PRICES');
        await page.getByRole('button', { name: /Parse Signal/i }).click();
        await expect(page.locator('tbody').getByText('REJECTED', { exact: true }).first()).toBeVisible({
            timeout: 10000,
        });

        // 3b. Valid signal -> VALID badge & targets
        const validSignal = [
            'LONG BTCUSDT 10x',
            'Entry: 63800 - 64200',
            'SL: 62000',
            'TP1: 65500',
            'TP2: 67000',
            'TP3: 69000',
        ].join('\n');
        await page.locator('#signal-raw-text').fill(validSignal);
        await page.getByRole('button', { name: /Parse Signal/i }).click();
        await expect(page.locator('tbody').getByText('VALID', { exact: true }).first()).toBeVisible({ timeout: 10000 });
        await expect(page.getByText(/TP1:/i).first()).toBeVisible();

        // 3c. Trades (/trades)
        await page.goto(`${BASE_URL}/trades`, { waitUntil: 'load' });
        await expect(page.getByRole('heading', { level: 1, name: 'Trades' })).toBeVisible();
        await expect(page.getByRole('tablist', { name: /Filter trades by status/i })).toBeVisible();
        await expect(page.getByRole('heading', { name: /Trade Execution Ledger/i })).toBeVisible();

        // 4. Risk (/risk) & Market Data (/market-data)
        await page.goto(`${BASE_URL}/risk`, { waitUntil: 'load' });
        await expect(page.getByRole('heading', { level: 1, name: 'Risk & Settings' })).toBeVisible();
        await expect(page.getByRole('heading', { name: /Trading Preferences & Risk Settings/i })).toBeVisible();
        await expect(page.locator('#risk_per_trade_pct')).toBeVisible();
        await expect(page.locator('#daily_loss_limit_pct')).toBeVisible();

        await page.goto(`${BASE_URL}/market-data`, { waitUntil: 'load' });
        await expect(page.getByRole('heading', { level: 1, name: 'Market Data' })).toBeVisible();
        await expect(page.getByRole('heading', { name: 'Funding Rates' })).toBeVisible();
        await expect(page.getByRole('heading', { name: 'Open Interest' })).toBeVisible();
        await expect(page.getByRole('heading', { name: /Market Data Quality Log/i })).toBeVisible();
        await expect(page.locator('a[href^="/chart"]').first()).toBeVisible();

        // 5. Security & WCAG 2.2 AA sweep across all routes
        for (const route of AUDIT_ROUTES) {
            await page.goto(`${BASE_URL}${route}`, { waitUntil: 'load' });
            await assertSecurityAndWcag(page, route);
        }

        expect(pageErrors).toEqual([]);
        expect(consoleErrors).toEqual([]);
    });
});
