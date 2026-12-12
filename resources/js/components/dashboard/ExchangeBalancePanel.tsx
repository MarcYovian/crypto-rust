import { Link } from '@inertiajs/react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
    AlertCircleIcon,
    CandlestickChartIcon,
    ClockIcon,
    InfoIcon,
    KeyIcon,
    LayersIcon,
    RefreshCwIcon,
} from '@/components/Icons';
import {
    formatDecimal,
    formatPrice,
    formatSignedPct,
    formatSignedUsdt,
    formatTimestamp,
    getSideBadgeClasses,
} from '@/lib/tradingFormat';
import type { ApiSuccessEnvelope, ExchangeAccountSummary, ExchangeBalanceDataDto, PnlPeriod } from '@/types';

interface ExchangeBalancePanelProps {
    exchangeAccounts: ExchangeAccountSummary[];
}

interface ApiErrorEnvelope {
    success: false;
    error?: {
        code?: string;
        message?: string;
    };
}

type ExchangeBalanceApiResponse = ApiSuccessEnvelope<ExchangeBalanceDataDto> | ApiErrorEnvelope;

const PERIOD_OPTIONS: readonly PnlPeriod[] = ['24h', '7d', '30d'];

function getSignedColorClass(value: string | number | null | undefined): string {
    const parsed = Number(value);
    if (!Number.isFinite(parsed) || parsed === 0) return 'text-fg-primary';
    return parsed > 0 ? 'text-success-text' : 'text-danger-text';
}

function formatLiquidationPrice(value: string | null | undefined): string {
    if (!value) return '-';
    const parsed = Number(value);
    if (!Number.isFinite(parsed) || parsed <= 0) return '-';
    return formatPrice(value, '-');
}

export default function ExchangeBalancePanel({ exchangeAccounts }: ExchangeBalancePanelProps) {
    const activeAccounts = useMemo(() => exchangeAccounts.filter((account) => account.is_active), [exchangeAccounts]);

    const defaultAccountId = useMemo(
        () => activeAccounts.find((account) => account.is_default)?.id ?? activeAccounts[0]?.id ?? '',
        [activeAccounts],
    );

    const [selectedAccountId, setSelectedAccountId] = useState<string>(defaultAccountId);
    const [period, setPeriod] = useState<PnlPeriod>('24h');
    const [data, setData] = useState<ExchangeBalanceDataDto | null>(null);
    const [loading, setLoading] = useState<boolean>(activeAccounts.length > 0);
    const [refreshing, setRefreshing] = useState<boolean>(false);
    const [error, setError] = useState<string | null>(null);

    const abortControllerRef = useRef<AbortController | null>(null);
    const hasLoadedRef = useRef<boolean>(false);

    const effectiveAccountId = useMemo(() => {
        if (selectedAccountId && activeAccounts.some((account) => account.id === selectedAccountId)) {
            return selectedAccountId;
        }
        return defaultAccountId;
    }, [activeAccounts, defaultAccountId, selectedAccountId]);

    const selectedAccount = useMemo(
        () => activeAccounts.find((account) => account.id === effectiveAccountId) ?? null,
        [activeAccounts, effectiveAccountId],
    );

    const fetchBalance = useCallback(async (accountId: string, selectedPeriod: PnlPeriod, forceRefresh: boolean) => {
        if (!accountId) {
            setLoading(false);
            setRefreshing(false);
            return;
        }

        abortControllerRef.current?.abort();
        const controller = new AbortController();
        abortControllerRef.current = controller;

        if (hasLoadedRef.current || forceRefresh) {
            setRefreshing(true);
        } else {
            setLoading(true);
        }
        setError(null);

        try {
            const params = new URLSearchParams({
                period: selectedPeriod,
                exchange_account_id: accountId,
            });
            if (forceRefresh) {
                params.set('refresh', 'true');
            }

            const response = await fetch(`/api/v1/exchanges/balance?${params.toString()}`, {
                headers: { Accept: 'application/json' },
                credentials: 'same-origin',
                signal: controller.signal,
            });

            let payload: ExchangeBalanceApiResponse | null = null;
            try {
                payload = (await response.json()) as ExchangeBalanceApiResponse;
            } catch {
                payload = null;
            }

            if (!response.ok || !payload || !payload.success) {
                const message =
                    payload && !payload.success && payload.error?.message
                        ? payload.error.message
                        : `Failed to fetch exchange balance (HTTP ${response.status})`;
                setError(message);
                return;
            }

            setData(payload.data);
            hasLoadedRef.current = true;
        } catch (err) {
            if (err instanceof DOMException && err.name === 'AbortError') {
                return;
            }
            setError(err instanceof Error ? err.message : 'Unable to reach exchange balance endpoint.');
        } finally {
            if (abortControllerRef.current === controller) {
                setLoading(false);
                setRefreshing(false);
            }
        }
    }, []);

    useEffect(() => {
        if (activeAccounts.length === 0 || !effectiveAccountId) {
            setLoading(false);
            setRefreshing(false);
            return;
        }

        void fetchBalance(effectiveAccountId, period, false);

        return () => {
            abortControllerRef.current?.abort();
        };
    }, [activeAccounts.length, effectiveAccountId, fetchBalance, period]);

    const handleRefresh = () => {
        if (!effectiveAccountId) return;
        void fetchBalance(effectiveAccountId, period, true);
    };

    if (activeAccounts.length === 0) {
        return (
            <section aria-labelledby="exchange-balance-heading" className="obsidian-card p-5 sm:p-6">
                <div className="flex flex-col items-center justify-center rounded-[14px] border border-dashed border-[rgba(255,255,255,0.09)] bg-surface-alt/40 px-6 py-10 text-center">
                    <span className="flex h-11 w-11 items-center justify-center rounded-[12px] border border-[rgba(167,139,250,0.30)] bg-[rgba(124,92,255,0.14)] text-accent-200">
                        <KeyIcon className="h-5 w-5" />
                    </span>
                    <h2
                        id="exchange-balance-heading"
                        className="mt-3 text-base font-semibold tracking-[-0.015em] text-fg-primary"
                    >
                        Live Exchange Balance &amp; PnL
                    </h2>
                    <p className="mt-1 max-w-md text-xs text-fg-muted">
                        Connect an active exchange API key to inspect live USDT balances, unrealized PnL, realized PnL
                        breakdown, and open futures positions.
                    </p>
                    <Link
                        href="/credentials"
                        className="btn-nebula-primary mt-4 inline-flex h-9 items-center gap-2 rounded-[10px] px-4 text-xs font-medium"
                    >
                        <KeyIcon className="h-3.5 w-3.5" />
                        <span>Connect Exchange API</span>
                    </Link>
                </div>
            </section>
        );
    }

    const displayAccount = data?.account ?? selectedAccount;
    const isBusy = loading || refreshing;
    const currency = data?.currency || 'USDT';
    const positions = data?.positions ?? [];
    const realized = data?.realized_pnl;

    return (
        <section aria-labelledby="exchange-balance-heading" className="obsidian-card p-5 sm:p-6">
            {/* Header Bar */}
            <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                        <h2
                            id="exchange-balance-heading"
                            className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                        >
                            Live Exchange Balance &amp; PnL
                        </h2>

                        {displayAccount && (
                            <>
                                <span className="inline-flex h-6 items-center gap-1.5 rounded-full border border-[rgba(255,255,255,0.10)] bg-surface-alt px-2.5 text-xs font-medium text-fg-primary">
                                    <span className="max-w-[160px] truncate">{displayAccount.label}</span>
                                    <span className="font-mono text-[10px] uppercase text-fg-muted">
                                        {displayAccount.exchange_code}
                                    </span>
                                </span>

                                <span
                                    className={[
                                        'inline-flex h-6 items-center rounded-full border px-2 text-[11px] font-medium',
                                        displayAccount.is_testnet
                                            ? 'border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.12)] text-warning-text'
                                            : 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text',
                                    ].join(' ')}
                                >
                                    {displayAccount.is_testnet ? 'Testnet' : 'Mainnet'}
                                </span>

                                {displayAccount.is_default && (
                                    <span className="inline-flex h-6 items-center rounded-full border border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.14)] px-2 text-[11px] font-medium text-accent-200">
                                        Default
                                    </span>
                                )}
                            </>
                        )}
                    </div>

                    <div className="mt-1.5 flex flex-wrap items-center gap-2 text-xs text-fg-muted">
                        <span>Live futures wallet, margin utilization, unrealized PnL, and period realized PnL.</span>
                        {data?.fetched_at && (
                            <span className="inline-flex items-center gap-1 text-[11px] text-fg-secondary">
                                <ClockIcon className="h-3 w-3 text-fg-muted" />
                                <span className="tabular-metric">{formatTimestamp(data.fetched_at)}</span>
                                {data.cached && (
                                    <span className="rounded-full border border-[rgba(255,255,255,0.09)] bg-surface-alt px-1.5 py-0.5 text-[10px] font-medium text-fg-muted">
                                        Cached
                                    </span>
                                )}
                            </span>
                        )}
                    </div>
                </div>

                {/* Controls */}
                <div className="flex flex-wrap items-center gap-2">
                    {activeAccounts.length > 1 && (
                        <select
                            aria-label="Select exchange account"
                            value={effectiveAccountId}
                            onChange={(event) => setSelectedAccountId(event.target.value)}
                            className="h-8 rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-2.5 text-xs font-medium text-fg-primary outline-none transition-colors hover:bg-elevated focus:border-accent-300"
                        >
                            {activeAccounts.map((account) => (
                                <option key={account.id} value={account.id} className="bg-surface text-fg-primary">
                                    {account.label} ({account.is_testnet ? 'Testnet' : 'Mainnet'})
                                </option>
                            ))}
                        </select>
                    )}

                    <div
                        role="group"
                        aria-label="Realized PnL period"
                        className="inline-flex h-8 items-center rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt p-0.5"
                    >
                        {PERIOD_OPTIONS.map((option) => {
                            const active = period === option;
                            return (
                                <button
                                    key={option}
                                    type="button"
                                    aria-pressed={active}
                                    onClick={() => setPeriod(option)}
                                    className={[
                                        'h-7 rounded-[6px] px-2.5 text-xs font-medium transition-colors',
                                        active
                                            ? 'bg-accent-500/25 text-accent-200'
                                            : 'text-fg-muted hover:text-fg-primary',
                                    ].join(' ')}
                                >
                                    {option}
                                </button>
                            );
                        })}
                    </div>

                    <button
                        type="button"
                        onClick={handleRefresh}
                        disabled={isBusy}
                        aria-label="Refresh exchange balance"
                        className="inline-flex h-8 items-center gap-1.5 rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-2.5 text-xs font-medium text-fg-primary transition-colors hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-60"
                    >
                        <RefreshCwIcon className={['h-3.5 w-3.5', isBusy ? 'animate-spin' : ''].join(' ')} />
                        <span>{refreshing ? 'Syncing' : 'Refresh'}</span>
                    </button>
                </div>
            </div>

            {/* Non-blocking Error Alert */}
            {error && (
                <div
                    role="alert"
                    className="mt-4 flex flex-wrap items-center justify-between gap-3 rounded-[12px] border border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.10)] px-3.5 py-2.5 text-xs text-danger-text"
                >
                    <div className="flex items-center gap-2">
                        <AlertCircleIcon className="h-4 w-4 shrink-0" />
                        <span>{error}</span>
                    </div>
                    <button
                        type="button"
                        onClick={handleRefresh}
                        disabled={isBusy}
                        className="inline-flex h-7 items-center rounded-[7px] border border-[rgba(244,63,94,0.35)] bg-[rgba(244,63,94,0.14)] px-2.5 text-xs font-medium text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.22)] disabled:opacity-60"
                    >
                        Retry
                    </button>
                </div>
            )}

            {/* Loading Skeleton on Initial Load */}
            {loading && !data ? (
                <div className="mt-5 space-y-5" aria-busy="true" aria-label="Loading exchange balance">
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-4">
                        {[0, 1, 2, 3].map((idx) => (
                            <div
                                key={idx}
                                className="animate-pulse rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-4"
                            >
                                <div className="h-3.5 w-24 rounded bg-white/[0.08]" />
                                <div className="mt-3 h-7 w-36 rounded bg-white/[0.10]" />
                                <div className="mt-2.5 h-3 w-28 rounded bg-white/[0.06]" />
                            </div>
                        ))}
                    </div>
                    <div className="animate-pulse rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/50 p-4">
                        <div className="h-4 w-44 rounded bg-white/[0.08]" />
                        <div className="mt-3 space-y-2.5">
                            <div className="h-8 w-full rounded bg-white/[0.06]" />
                            <div className="h-8 w-full rounded bg-white/[0.05]" />
                        </div>
                    </div>
                </div>
            ) : data ? (
                <>
                    {/* 4-Card USDT Summary Grid */}
                    <div className="mt-5 grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-4">
                        {/* 1. Wallet Balance */}
                        <article className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-4">
                            <p className="text-xs font-medium text-fg-muted">Wallet Balance</p>
                            <p className="tabular-metric mt-2 text-2xl leading-tight font-semibold text-fg-primary">
                                ${formatDecimal(data.wallet_balance, 2, '-')}
                                <span className="ml-1.5 text-xs font-medium text-fg-muted">{currency}</span>
                            </p>
                            <p className="tabular-metric mt-1.5 text-xs text-fg-muted">
                                Margin Balance: ${formatDecimal(data.total_margin_balance, 2, '-')}
                            </p>
                        </article>

                        {/* 2. Available Balance */}
                        <article className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-4">
                            <p className="text-xs font-medium text-fg-muted">Available Balance</p>
                            <p className="tabular-metric mt-2 text-2xl leading-tight font-semibold text-fg-primary">
                                ${formatDecimal(data.available_balance, 2, '-')}
                                <span className="ml-1.5 text-xs font-medium text-fg-muted">{currency}</span>
                            </p>
                            <p className="tabular-metric mt-1.5 text-xs text-fg-muted">
                                Initial Margin: ${formatDecimal(data.total_initial_margin, 2, '-')}
                            </p>
                        </article>

                        {/* 3. Unrealized PnL */}
                        <article className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-4">
                            <div className="flex items-center justify-between gap-2">
                                <p className="text-xs font-medium text-fg-muted">Unrealized PnL</p>
                                <span className="tabular-metric inline-flex h-5 items-center rounded-full border border-[rgba(255,255,255,0.10)] bg-surface px-2 text-[11px] font-medium text-fg-secondary">
                                    {positions.length} Open
                                </span>
                            </div>
                            <p
                                className={[
                                    'tabular-metric mt-2 text-2xl leading-tight font-semibold',
                                    getSignedColorClass(data.unrealized_pnl),
                                ].join(' ')}
                            >
                                {formatSignedUsdt(data.unrealized_pnl)}
                            </p>
                            <p className="tabular-metric mt-1.5 text-xs text-fg-muted">
                                Maint. Margin: ${formatDecimal(data.total_maint_margin, 2, '-')}
                            </p>
                        </article>

                        {/* 4. Realized PnL (Dual Gross + Net) */}
                        <article className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-4">
                            <div className="flex flex-wrap items-center justify-between gap-1.5">
                                <p className="text-xs font-medium text-fg-muted">Realized PnL ({data.period})</p>
                                <div className="flex flex-wrap items-center gap-1">
                                    {realized && realized.non_usdt_fee_assets.length > 0 && (
                                        <span
                                            title={`Non-USDT fee assets excluded from USDT net PnL: ${realized.non_usdt_fee_assets.join(', ')}`}
                                            className="inline-flex h-5 items-center gap-1 rounded-full border border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.10)] px-1.5 text-[10px] font-medium text-warning-text"
                                        >
                                            <InfoIcon className="h-3 w-3" />
                                            <span>Excl. {realized.non_usdt_fee_assets.join(', ')} fees</span>
                                        </span>
                                    )}
                                    {realized?.truncated && (
                                        <span
                                            title="Exchange income history hit the 5,000-record safety cap for this window"
                                            className="inline-flex h-5 items-center gap-1 rounded-full border border-[rgba(56,189,248,0.28)] bg-[rgba(56,189,248,0.10)] px-1.5 text-[10px] font-medium text-info-text"
                                        >
                                            <span>5k+ records cap</span>
                                        </span>
                                    )}
                                </div>
                            </div>

                            {realized && (
                                <>
                                    <div className="mt-2 grid grid-cols-2 gap-2.5">
                                        <div>
                                            <p className="text-[11px] text-fg-muted">Gross (excl. fees)</p>
                                            <p
                                                className={[
                                                    'tabular-metric mt-0.5 text-base leading-snug font-semibold',
                                                    getSignedColorClass(realized.gross_realized_pnl),
                                                ].join(' ')}
                                            >
                                                {formatSignedUsdt(realized.gross_realized_pnl)}
                                            </p>
                                        </div>
                                        <div>
                                            <p className="text-[11px] text-fg-muted">Net (incl. comm + funding)</p>
                                            <p
                                                className={[
                                                    'tabular-metric mt-0.5 text-base leading-snug font-semibold',
                                                    getSignedColorClass(realized.net_realized_pnl),
                                                ].join(' ')}
                                            >
                                                {formatSignedUsdt(realized.net_realized_pnl)}
                                            </p>
                                        </div>
                                    </div>

                                    <p className="tabular-metric mt-2 text-[11px] text-fg-muted">
                                        Comm: {formatSignedUsdt(realized.commission)} · Funding:{' '}
                                        {formatSignedUsdt(realized.funding_fee)}
                                        {realized.trade_count > 0 ? ` · ${realized.trade_count} fills` : ''}
                                    </p>
                                </>
                            )}
                        </article>
                    </div>

                    {/* Active Exchange Positions Table */}
                    <div className="mt-5 border-t border-[rgba(255,255,255,0.06)] pt-5">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex items-center gap-2">
                                <h3 className="text-sm font-semibold text-fg-primary">Active Exchange Positions</h3>
                                <span className="tabular-metric inline-flex h-5 items-center rounded-full border border-[rgba(255,255,255,0.09)] bg-surface-alt px-2 text-[11px] font-medium text-fg-secondary">
                                    {positions.length}
                                </span>
                            </div>
                        </div>

                        {positions.length === 0 ? (
                            <div className="mt-3 flex items-center justify-center gap-2.5 rounded-[12px] border border-dashed border-[rgba(255,255,255,0.09)] bg-surface-alt/40 px-4 py-6 text-center text-xs text-fg-muted">
                                <LayersIcon className="h-4 w-4 text-fg-muted" />
                                <span>
                                    No open positions on {displayAccount?.label ?? 'selected exchange account'}.
                                </span>
                            </div>
                        ) : (
                            <div className="mt-3 overflow-x-auto">
                                <table className="w-full min-w-[760px] border-collapse text-left text-sm">
                                    <thead>
                                        <tr className="border-b border-[rgba(255,255,255,0.08)] bg-surface-alt/80 text-xs font-medium text-fg-muted">
                                            <th className="rounded-l-[8px] px-3.5 py-2.5">Symbol</th>
                                            <th className="px-3.5 py-2.5">Side</th>
                                            <th className="px-3.5 py-2.5 text-right">Size</th>
                                            <th className="px-3.5 py-2.5 text-right">Entry / Mark</th>
                                            <th className="px-3.5 py-2.5 text-right">Liq. Price</th>
                                            <th className="px-3.5 py-2.5 text-right">Notional</th>
                                            <th className="rounded-r-[8px] px-3.5 py-2.5 text-right">Unrealized PnL</th>
                                        </tr>
                                    </thead>
                                    <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                        {positions.map((position) => {
                                            const rowKey = `${position.symbol}-${position.position_side}`;
                                            const notionalAbs = Math.abs(Number(position.notional) || 0);

                                            return (
                                                <tr key={rowKey} className="transition-colors hover:bg-white/[0.025]">
                                                    <td className="px-3.5 py-3">
                                                        <div className="flex items-center gap-2">
                                                            <Link
                                                                href={`/chart?symbol=${encodeURIComponent(position.symbol)}`}
                                                                className="font-semibold text-fg-primary transition-colors hover:text-accent-300"
                                                            >
                                                                {position.symbol}
                                                            </Link>
                                                            <Link
                                                                href={`/chart?symbol=${encodeURIComponent(position.symbol)}`}
                                                                aria-label={`Open ${position.symbol} chart`}
                                                                className="text-fg-muted transition-colors hover:text-fg-primary"
                                                            >
                                                                <CandlestickChartIcon className="h-3.5 w-3.5" />
                                                            </Link>
                                                        </div>
                                                        <p className="font-mono text-[11px] uppercase text-fg-muted">
                                                            {position.margin_asset}
                                                        </p>
                                                    </td>
                                                    <td className="px-3.5 py-3">
                                                        <span
                                                            className={[
                                                                'inline-flex h-5 items-center rounded-full border px-2 text-[11px] font-medium',
                                                                getSideBadgeClasses(position.side_label),
                                                            ].join(' ')}
                                                        >
                                                            {position.side_label}
                                                        </span>
                                                    </td>
                                                    <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-fg-primary">
                                                        {formatDecimal(position.position_amt, 4, '-')}
                                                    </td>
                                                    <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs">
                                                        <p className="text-fg-primary">
                                                            {formatPrice(position.entry_price, '-')}
                                                        </p>
                                                        <p className="text-[11px] text-fg-muted">
                                                            {formatPrice(position.mark_price, '-')}
                                                        </p>
                                                    </td>
                                                    <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-warning-text">
                                                        {formatLiquidationPrice(position.liquidation_price)}
                                                    </td>
                                                    <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-fg-secondary">
                                                        ${formatDecimal(notionalAbs, 2, '-')}
                                                    </td>
                                                    <td className="tabular-metric px-3.5 py-3 text-right">
                                                        <span
                                                            className={[
                                                                'text-xs font-semibold',
                                                                getSignedColorClass(position.unrealized_pnl),
                                                            ].join(' ')}
                                                        >
                                                            {formatSignedUsdt(position.unrealized_pnl)}
                                                        </span>
                                                        {position.unrealized_roe_pct !== null && (
                                                            <p
                                                                className={[
                                                                    'text-[11px]',
                                                                    getSignedColorClass(position.unrealized_roe_pct),
                                                                ].join(' ')}
                                                            >
                                                                {formatSignedPct(position.unrealized_roe_pct)}
                                                            </p>
                                                        )}
                                                    </td>
                                                </tr>
                                            );
                                        })}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </div>
                </>
            ) : null}
        </section>
    );
}
