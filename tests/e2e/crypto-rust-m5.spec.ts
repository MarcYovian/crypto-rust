import { expect, test, type Page } from '@playwright/test';

const BASE_URL = 'http://127.0.0.1:8095';

const NAV_HREFS = ['/dashboard', '/chart', '/signals', '/trades', '/market-data', '/risk', '/credentials', '/profile'];

const AUDIT_ROUTES = ['/dashboard', '/credentials', '/risk', '/signals', '/trades', '/market-data'];

async function selectMockExchange(page: Page) {
    const select = page.locator('#exchange_code');
    await expect(select).toBeVisible();
    const mockOptionValue = await select.evaluate((el) => {
        const selectEl = el as HTMLSelectElement;
        const opt = Array.from(selectEl.options).find(
            (o) => o.value.toLowerCase() === 'mock' || o.text.toLowerCase().includes('mock'),
        );
        return opt ? opt.value : '';
    });
    expect(mockOptionValue).toBeTruthy();
    await select.selectOption(mockOptionValue);
}

async function assertSecurityAndWcag(page: Page, route: string) {
    // 1. WCAG 2.2 AA landmarks & heading
    await expect(page.locator('main')).toBeVisible();
    await expect(page.locator('h1')).toBeVisible();

    // 2. Security: Inertia data-page JSON must never leak encrypted/secret fields
    const scriptDataPage = await page.locator('script[data-page="app"]').textContent();
    const attrDataPage = await page.locator('#app').getAttribute('data-page');
    const dataPage = scriptDataPage ?? attrDataPage;
    expect(dataPage).toBeTruthy();
    expect(dataPage).not.toContain('encrypted_api_key');
    expect(dataPage).not.toContain('encrypted_api_secret');
    expect(dataPage).not.toContain('api_secret');

    // 3. Security: DOM must never contain encrypted_api_key or encrypted_api_secret
    const bodyHtml = await page.locator('body').innerHTML();
    expect(bodyHtml).not.toContain('encrypted_api_key');
    expect(bodyHtml).not.toContain('encrypted_api_secret');
    if (route !== '/credentials') {
        expect(bodyHtml).not.toContain('api_secret');
    }
}

test.describe('CryptoRust M5 Full-Stack E2E & WCAG 2.2 AA Audit', () => {
    test('completes auth, dashboard, credentials, signals, trades, risk, market-data, and security/WCAG checks', async ({
        page,
    }) => {
        const pageErrors: string[] = [];
        const consoleErrors: string[] = [];

        page.on('pageerror', (err) => {
            pageErrors.push(err.message);
        });
        page.on('console', (msg) => {
            if (msg.type() === 'error') {
                consoleErrors.push(msg.text());
            }
        });

        const uniqueId = `${Date.now()}-${Math.floor(Math.random() * 10000)}`;
        const email = `e2e-m5-${uniqueId}@example.com`;
        const password = 'Password123!';

        // 1. Auth & Dashboard (/register -> /dashboard)
        await page.goto(`${BASE_URL}/register`, { waitUntil: 'load' });
        await page.getByLabel('Display name').fill(`E2E Trader ${uniqueId}`);
        await page.getByLabel('Email address').fill(email);
        await page.getByLabel('Password', { exact: true }).fill(password);
        await page.getByLabel('Confirm password').fill(password);
        await page.getByRole('button', { name: /create account/i }).click();

        await page.waitForURL('**/dashboard', { timeout: 15000 });
        await expect(page.getByRole('heading', { level: 1, name: 'Dashboard' })).toBeVisible();

        // Verify AppShell nav links
        const primaryNav = page.getByRole('navigation', { name: 'Primary' });
        for (const href of NAV_HREFS) {
            await expect(primaryNav.locator(`a[href="${href}"]`)).toBeVisible();
        }

        // Verify Dashboard sections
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
