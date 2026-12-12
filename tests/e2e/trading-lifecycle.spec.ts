import { expect, test } from '@playwright/test';
import {
    assertSecurityAndWcag,
    attachErrorListeners,
    BASE_URL,
    connectMockCredential,
    createUniqueUser,
    registerUser,
} from './helpers';

test.describe('End-to-End Trading Lifecycle & Risk Controls', () => {
    test('connects mock key, queues signal, approves trade, verifies orders & timeline, emergency closes, and updates risk', async ({
        page,
    }) => {
        const { pageErrors, consoleErrors } = attachErrorListeners(page);
        const user = createUniqueUser('trade');

        // 1. Register & connect Mock exchange credential
        await registerUser(page, user);
        await connectMockCredential(page, {
            label: 'Mock Lifecycle Account',
            apiKey: 'mockLifecycleKey123456',
            apiSecret: 'mockLifecycleSecret123456',
        });

        // 2. Submit valid signal on /signals with trade queuing enabled
        await page.goto(`${BASE_URL}/signals`, { waitUntil: 'load' });
        await expect(page.getByRole('heading', { level: 1, name: 'Signals' })).toBeVisible();

        const validSignal = [
            'LONG BTCUSDT 10x',
            'Entry: 63800 - 64200',
            'SL: 62000',
            'TP1: 65500',
            'TP2: 67000',
            'TP3: 69000',
        ].join('\n');

        await page.locator('#signal-raw-text').fill(validSignal);
        const queueCheckbox = page.locator('#signal-create-trade');
        if (!(await queueCheckbox.isChecked())) {
            await queueCheckbox.check();
        }
        await page.getByRole('button', { name: /Parse Signal/i }).click();

        await expect(page.locator('tbody').getByText('VALID', { exact: true }).first()).toBeVisible({ timeout: 10000 });

        // 3. Navigate to /trades/{id} via the generated Trade link
        const tradeLink = page.locator('tbody a[href^="/trades/"]').first();
        await expect(tradeLink).toBeVisible({ timeout: 10000 });
        await tradeLink.click();
        await page.waitForURL(/\/trades\/[^/]+$/, { timeout: 15000 });

        await assertSecurityAndWcag(page, '/trades/detail');
        await expect(page.getByText('PENDING_APPROVAL', { exact: true }).first()).toBeVisible();

        // 4. Approve trade via confirmation modal
        await page.getByRole('button', { name: /Approve & Execute/i }).click();
        const approveDialog = page.getByRole('dialog');
        await expect(approveDialog).toBeVisible();
        await approveDialog.getByRole('button', { name: /Approve & Execute/i }).click();

        // Wait for trade status to transition to OPEN
        await expect(page.getByText('OPEN', { exact: true }).first()).toBeVisible({ timeout: 15000 });

        // 5. Verify REGULAR & ALGO_CONDITIONAL order badges and trade_events timeline
        const ordersSection = page.locator('section[aria-labelledby="orders-heading"]');
        await expect(ordersSection.locator('tbody').getByText('REGULAR', { exact: true }).first()).toBeVisible({
            timeout: 10000,
        });
        await expect(ordersSection.locator('tbody').getByText('ALGO_CONDITIONAL', { exact: true }).first()).toBeVisible(
            { timeout: 10000 },
        );

        const eventsSection = page.locator('section[aria-labelledby="events-heading"]');
        await expect(eventsSection.locator('ol li').first()).toBeVisible({ timeout: 10000 });
        const eventCountAfterApprove = await eventsSection.locator('ol li').count();
        expect(eventCountAfterApprove).toBeGreaterThanOrEqual(2);

        // 6. Trigger Emergency Close modal and confirm state transition
        await page.getByRole('button', { name: /Emergency Close/i }).click();
        const emergencyDialog = page.getByRole('dialog');
        await expect(emergencyDialog).toBeVisible();
        await expect(emergencyDialog.getByRole('heading', { name: /Emergency Close Position/i })).toBeVisible();
        await emergencyDialog.getByRole('button', { name: /Confirm Emergency Close/i }).click();

        await expect(page.getByText('CLOSED', { exact: true }).first()).toBeVisible({ timeout: 15000 });
        await expect(page.getByRole('button', { name: /^Emergency Close$/i })).toHaveCount(0);

        // 7. Navigate to /risk and update risk settings, verify persistence
        await page.goto(`${BASE_URL}/risk`, { waitUntil: 'load' });
        await expect(page.getByRole('heading', { level: 1, name: 'Risk & Settings' })).toBeVisible();

        await page.locator('#risk_per_trade_pct').fill('1.50');
        await page.locator('#daily_loss_limit_pct').fill('6.00');
        await page.getByRole('button', { name: /Save Risk Settings/i }).click();

        await expect(page.getByText('Saved', { exact: true })).toBeVisible({ timeout: 10000 });

        await page.reload({ waitUntil: 'load' });
        await expect(page.locator('#risk_per_trade_pct')).toHaveValue('1.50');
        await expect(page.locator('#daily_loss_limit_pct')).toHaveValue('6.00');

        expect(pageErrors).toEqual([]);
        expect(consoleErrors).toEqual([]);
    });
});
