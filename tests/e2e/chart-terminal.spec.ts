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

    test('fetches active trades with targets and toggles Positions overlay visibility', async ({ page }) => {
        const { pageErrors, consoleErrors } = attachErrorListeners(page);
        const user = createUniqueUser('chartpos');

        await registerUser(page, user);

        let capturedQuery = '';
        await page.route('**/api/v1/trades*include_targets=true*', async (route) => {
            const url = new URL(route.request().url());
            capturedQuery = url.search;
            const instrumentId = Number(url.searchParams.get('instrument_id') ?? '1') || 1;
            const nowIso = new Date().toISOString();

            await route.fulfill({
                status: 200,
                contentType: 'application/json',
                body: JSON.stringify({
                    success: true,
                    data: [
                        {
                            id: '11111111-1111-4111-8111-111111111111',
                            signal_id: '22222222-2222-4222-8222-222222222222',
                            exchange_account_id: '33333333-3333-4333-8333-333333333333',
                            instrument: {
                                id: instrumentId,
                                exchange_code: 'BINANCE_FUTURES',
                                symbol: 'BTCUSDT',
                            },
                            status: 'OPEN',
                            side: 'LONG',
                            position_mode: 'ONE_WAY',
                            margin_mode: 'CROSSED',
                            leverage: 10,
                            planned_entry: '95000.00',
                            executed_entry: '95050.00',
                            stop_loss: '93000.00',
                            current_stop_loss: '95050.00',
                            lot_size: '0.100',
                            remaining_qty: '0.050',
                            initial_margin: '950.50',
                            risk_amount_usdt: '200.00',
                            risk_pct_snapshot: '2.00',
                            realized_pnl: '45.00',
                            total_fee_usdt: '1.90',
                            net_roi_pct: '4.53',
                            exit_reason: null,
                            approval_expires_at: nowIso,
                            opened_at: nowIso,
                            closed_at: null,
                            created_at: nowIso,
                            updated_at: nowIso,
                            targets: [
                                {
                                    id: '44444444-4444-4444-8444-444444444441',
                                    target_index: 1,
                                    target_price: '96500.00',
                                    allocation_pct: '50.00',
                                    planned_qty: '0.050',
                                    executed_qty: '0.050',
                                    avg_fill_price: '96500.00',
                                    status: 'HIT',
                                    sl_action_on_hit: 'MOVE_TO_BREAKEVEN',
                                    hit_at: nowIso,
                                },
                                {
                                    id: '44444444-4444-4444-8444-444444444442',
                                    target_index: 2,
                                    target_price: '98500.00',
                                    allocation_pct: '50.00',
                                    planned_qty: '0.050',
                                    executed_qty: '0.000',
                                    avg_fill_price: null,
                                    status: 'PENDING',
                                    sl_action_on_hit: 'NONE',
                                    hit_at: null,
                                },
                            ],
                        },
                    ],
                }),
            });
        });

        const tradesResponsePromise = page.waitForResponse(
            (res) => res.url().includes('/api/v1/trades') && res.url().includes('include_targets=true'),
        );

        await page.goto(`${BASE_URL}/chart?symbol=BTCUSDT`, { waitUntil: 'load' });
        await tradesResponsePromise;

        expect(capturedQuery).toContain('status=ACTIVE');
        expect(capturedQuery).toContain('include_targets=true');
        expect(capturedQuery).toMatch(/instrument_id=\d+/);

        const settingsButton = page.locator('button[aria-label="Chart settings"]:visible').first();
        await expect(settingsButton).toBeVisible({ timeout: 10000 });
        await settingsButton.click();

        const positionsToggle = page.getByRole('button', { name: /Positions/i });
        await expect(positionsToggle).toBeVisible();
        await expect(positionsToggle).toHaveAttribute('aria-pressed', 'true');
        await expect(positionsToggle).toContainText('1');

        await positionsToggle.click();
        await expect(positionsToggle).toHaveAttribute('aria-pressed', 'false');

        await positionsToggle.click();
        await expect(positionsToggle).toHaveAttribute('aria-pressed', 'true');

        expect(pageErrors).toEqual([]);
        expect(consoleErrors).toEqual([]);
    });
});
