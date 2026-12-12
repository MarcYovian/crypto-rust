import { expect, type Page } from '@playwright/test';

const env = (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env ?? {};

export const BASE_URL = env.E2E_BASE_URL ?? 'http://127.0.0.1:8095';

export interface TestUser {
    uniqueId: string;
    name: string;
    email: string;
    password: string;
}

export function createUniqueUser(prefix: string): TestUser {
    const uniqueId = `${Date.now()}-${Math.floor(Math.random() * 10000)}`;
    return {
        uniqueId,
        name: `E2E ${prefix} ${uniqueId}`,
        email: `e2e-${prefix}-${uniqueId}@example.com`,
        password: 'Password123!',
    };
}

export function attachErrorListeners(page: Page) {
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

    return { pageErrors, consoleErrors };
}

export async function registerUser(page: Page, user: TestUser) {
    await page.goto(`${BASE_URL}/register`, { waitUntil: 'load' });
    await page.getByLabel('Display name').fill(user.name);
    await page.getByLabel('Email address').fill(user.email);
    await page.getByLabel('Password', { exact: true }).fill(user.password);
    await page.getByLabel('Confirm password').fill(user.password);
    await page.getByRole('button', { name: /create account/i }).click();
    await page.waitForURL('**/dashboard', { timeout: 15000 });
}

export async function loginUser(page: Page, email: string, password: string) {
    await page.goto(`${BASE_URL}/login`, { waitUntil: 'load' });
    await page.getByLabel('Email address').fill(email);
    await page.getByLabel('Password', { exact: true }).fill(password);
    await page.getByRole('button', { name: /^sign in$/i }).click();
}

export async function selectMockExchange(page: Page) {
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

export async function connectMockCredential(page: Page, options: { label: string; apiKey: string; apiSecret: string }) {
    await page.goto(`${BASE_URL}/credentials`, { waitUntil: 'load' });
    await expect(page.getByRole('heading', { level: 1, name: 'Credentials' })).toBeVisible();
    await selectMockExchange(page);
    await page.locator('#label').fill(options.label);
    await page.locator('#api_key').fill(options.apiKey);
    await page.locator('#api_secret').fill(options.apiSecret);
    await page.getByRole('button', { name: /Verify & Connect Account/i }).click();
    await expect(page.getByText(options.label)).toBeVisible({ timeout: 10000 });
}

export async function assertSecurityAndWcag(page: Page, route: string) {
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
