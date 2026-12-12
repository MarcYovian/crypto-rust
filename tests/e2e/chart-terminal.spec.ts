import { expect, test } from '@playwright/test';
import { assertSecurityAndWcag, attachErrorListeners, BASE_URL, createUniqueUser, registerUser } from './helpers';

test.describe('Chart Terminal Interactions & WCAG/Security Audit', () => {
    test('loads query symbol, searches 1000PEPEUSDT, switches timeframes, toggles indicators, and passes audit', async ({
        page,
    }) => {
        const { pageErrors, consoleErrors } = attachErrorListeners(page);
        const user = createUniqueUser('chart');

        await registerUser(page, user);

        // 1. Open /chart?symbol=SOLUSDT -> verify SOLUSDT is active (not BTCUSDT)
        await page.goto(`${BASE_URL}/chart?symbol=SOLUSDT`, { waitUntil: 'load' });

        const symbolButton = page.locator('button[title="Search symbol (Press /)"]');
        await expect(symbolButton).toBeVisible({ timeout: 10000 });
        await expect(symbolButton).toContainText('SOLUSDT');
        await expect(symbolButton).not.toContainText('BTCUSDT');

        // 2. Open symbol search modal, search lowercase "pepe", select 1000PEPEUSDT (migration-seeded & offline-safe)
        await symbolButton.click();
        const searchDialog = page.getByRole('dialog');
        await expect(searchDialog).toBeVisible();

        const searchInput = searchDialog.getByLabel('Search trading instruments');
        await searchInput.fill('pepe');

        const pepeOption = searchDialog.getByRole('button', { name: /1000PEPEUSDT/i }).first();
        await expect(pepeOption).toBeVisible({ timeout: 10000 });
        await pepeOption.click();

        await expect(searchDialog).toBeHidden();
        await expect(symbolButton).toContainText('1000PEPEUSDT');

        // 3. Switch timeframe (1m -> 1d)
        const tfGroup = page.getByRole('group', { name: 'Chart timeframe' });
        const btn1m = tfGroup.getByRole('button', { name: '1m', exact: true });
        const btn1d = tfGroup.getByRole('button', { name: '1d', exact: true });

        await btn1m.click();
        await expect(btn1m).toHaveAttribute('aria-pressed', 'true');

        await btn1d.click();
        await expect(btn1d).toHaveAttribute('aria-pressed', 'true');
        await expect(btn1m).toHaveAttribute('aria-pressed', 'false');

        // 4. Add and toggle an indicator (EMA)
        await page.locator('button[title="Indicators"]:visible').first().click();
        const indicatorDialog = page.getByRole('dialog');
        await expect(indicatorDialog).toBeVisible();
        await expect(indicatorDialog.getByRole('heading', { name: /Indicators & Studies/i })).toBeVisible();

        await indicatorDialog.getByRole('button', { name: /EMA/i }).first().click();
        await expect(indicatorDialog.getByText('Active on Chart (1)')).toBeVisible();

        const hideEmaButton = indicatorDialog.getByRole('button', { name: 'Hide EMA' });
        await expect(hideEmaButton).toBeVisible();
        await hideEmaButton.click();
        await expect(indicatorDialog.getByRole('button', { name: 'Show EMA' })).toBeVisible();

        await indicatorDialog.getByRole('button', { name: 'Close indicators modal' }).click();
        await expect(indicatorDialog).toBeHidden();

        // 5. Security & WCAG check on /chart
        await assertSecurityAndWcag(page, '/chart');

        expect(pageErrors).toEqual([]);
        expect(consoleErrors).toEqual([]);
    });
});
