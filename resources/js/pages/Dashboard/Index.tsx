import { Head, Link, usePage } from '@inertiajs/react';
import ExchangeBalancePanel from '@/components/dashboard/ExchangeBalancePanel';
import {
    ActivityIcon,
    AlertTriangleIcon,
    ArrowRightIcon,
    CandlestickChartIcon,
    CheckCircleIcon,
    KeyIcon,
    LayersIcon,
    LockIcon,
    PauseCircleIcon,
    PercentIcon,
    ShieldIcon,
    UserIcon,
    ZapIcon,
} from '@/components/Icons';
import { useUserRealtimeSync } from '@/hooks/useUserRealtimeSync';
import AppShell from '@/layouts/AppShell';
import {
    formatDecimal,
    formatPrice,
    formatRelativeAge,
    formatSignedPct,
    formatSignedUsdt,
    getSideBadgeClasses,
    getTradeStatusBadgeClasses,
} from '@/lib/tradingFormat';
import type {
    ExchangeAccountSummary,
    RiskAccountStatus,
    SharedPageProps,
    TelegramIdentitySummary,
    TradeSummaryDto,
    WorkerHealthDto,
} from '@/types';

interface DashboardProps {
    exchange_accounts?: ExchangeAccountSummary[];
    telegram_identity?: TelegramIdentitySummary | null;
    active_trades?: TradeSummaryDto[];
    risk_statuses?: RiskAccountStatus[];
    worker_health?: WorkerHealthDto;
}

function formatPercent(value: string | number | undefined, fallback: string): string {
    if (value === undefined || value === null || value === '') return fallback;
    const parsed = Number(value);
    if (Number.isNaN(parsed)) return `${value}%`;
    return `${parsed.toFixed(2)}%`;
}

export default function DashboardIndex({
    exchange_accounts = [],
    telegram_identity: propTelegramIdentity,
    active_trades = [],
    risk_statuses = [],
    worker_health,
}: DashboardProps) {
    const { props } = usePage<SharedPageProps>();
    const user = props.auth?.user ?? null;
    const profile = props.trading_profile ?? null;
    const telegram = propTelegramIdentity ?? props.telegram_identity ?? null;

    const { connected: wsConnected } = useUserRealtimeSync({
        only: ['active_trades', 'risk_statuses', 'worker_health', 'risk_banner'],
        eventTypes: ['trade_update', 'risk_update'],
    });

    const isAccountActive = user?.is_active ?? true;
    const isBotPaused = profile?.is_bot_paused ?? false;
    const riskPerTradeBase = formatPercent(profile?.risk_per_trade_pct, '1.00%');
    const isStepMode = profile?.risk_sizing_mode === 'STEP' && profile?.risk_balance_step != null;
    const riskPerTradeStepLabel = isStepMode
        ? `step $${Number(profile.risk_balance_step).toLocaleString('en-US', { maximumFractionDigits: 2 })}`
        : null;
    const riskPerTrade = riskPerTradeBase;
    const dailyLossLimit = formatPercent(profile?.daily_loss_limit_pct, '5.00%');
    const defaultLeverage = profile?.default_leverage ?? 10;
    const maxConcurrent = profile?.max_concurrent_trades ?? 3;
    const maxFomo = formatPercent(profile?.max_fomo_deviation_pct, '1.50%');

    const verifiedExchanges = exchange_accounts.filter((acc) => acc.permissions_verified).length;
    const totalCurrentEquity = risk_statuses.reduce((sum, item) => sum + (Number(item.current_equity) || 0), 0);
    const totalStartingEquity = risk_statuses.reduce((sum, item) => sum + (Number(item.starting_equity) || 0), 0);
    const totalRealizedLoss = risk_statuses.reduce(
        (sum, item) => sum + (Number(item.cumulative_realized_loss) || 0),
        0,
    );
    const equityDelta = totalCurrentEquity - totalStartingEquity;

    return (
        <AppShell title="Dashboard">
            <Head title="Dashboard" />

            <div className="space-y-6">
                {/* 4-Card Bento KPI Row */}
                <section aria-label="Account and Risk Overview">
                    <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-4 xl:gap-5">
                        {/* 1. Account Status */}
                        <article className="obsidian-card relative overflow-hidden p-5">
                            <div
                                aria-hidden="true"
                                className="pointer-events-none absolute inset-0"
                                style={{
                                    background: isAccountActive
                                        ? 'radial-gradient(circle at 12% 18%, rgba(34, 229, 139, 0.14) 0%, transparent 55%)'
                                        : 'radial-gradient(circle at 12% 18%, rgba(244, 63, 94, 0.14) 0%, transparent 55%)',
                                }}
                            />
                            <div className="relative">
                                <div className="flex items-center justify-between gap-2">
                                    <div className="flex items-center gap-3">
                                        <span
                                            className={[
                                                'flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] text-fg-inverse',
                                                isAccountActive ? 'bg-success' : 'bg-danger',
                                            ].join(' ')}
                                        >
                                            <UserIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                                        </span>
                                        <h2 className="text-sm font-medium text-fg-primary">Account Status</h2>
                                    </div>
                                    <span
                                        className={[
                                            'inline-flex h-6 items-center gap-1 rounded-full border px-2.5 text-xs font-medium',
                                            isAccountActive
                                                ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text'
                                                : 'border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.13)] text-danger-text',
                                        ].join(' ')}
                                    >
                                        <CheckCircleIcon className="h-3.5 w-3.5" />
                                        <span>{isAccountActive ? 'Active' : 'Suspended'}</span>
                                    </span>
                                </div>

                                <div className="mt-5 flex items-end justify-between gap-2">
                                    <div>
                                        <p className="tabular-metric text-[28px] leading-[1.2] font-semibold text-fg-primary">
                                            {telegram ? 'Linked' : 'Web Only'}
                                        </p>
                                        <p className="mt-1 text-xs text-fg-muted">
                                            {telegram
                                                ? telegram.telegram_username
                                                    ? `Telegram @${telegram.telegram_username}`
                                                    : `Telegram #${telegram.telegram_user_id}`
                                                : 'Telegram identity not linked'}
                                        </p>
                                    </div>
                                    <span
                                        className={[
                                            'inline-flex h-6 shrink-0 items-center rounded-full border px-2.5 text-xs font-medium',
                                            telegram
                                                ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text'
                                                : 'border-[rgba(255,255,255,0.09)] bg-surface-alt text-fg-muted',
                                        ].join(' ')}
                                    >
                                        {telegram ? 'Linked' : 'Not Linked'}
                                    </span>
                                </div>
                            </div>
                        </article>

                        {/* 2. Risk Per Trade % */}
                        <article className="obsidian-card relative overflow-hidden p-5">
                            <div
                                aria-hidden="true"
                                className="pointer-events-none absolute inset-0"
                                style={{
                                    background:
                                        'radial-gradient(circle at 12% 18%, rgba(124, 92, 255, 0.16) 0%, transparent 55%)',
                                }}
                            />
                            <div className="relative">
                                <div className="flex items-center justify-between gap-2">
                                    <div className="flex items-center gap-3">
                                        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] bg-accent-300 text-fg-inverse">
                                            <PercentIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                                        </span>
                                        <h2 className="text-sm font-medium text-fg-primary">Risk Per Trade</h2>
                                    </div>
                                    <span className="tabular-metric inline-flex h-6 items-center rounded-full border border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.14)] px-2.5 text-xs font-medium text-accent-200">
                                        {defaultLeverage}x Lev
                                    </span>
                                </div>

                                <div className="mt-5 flex items-end justify-between">
                                    <div>
                                        <p className="tabular-metric text-[28px] leading-[1.2] font-semibold text-fg-primary">
                                            {riskPerTrade}
                                        </p>
                                        <p className="mt-1 text-xs text-fg-muted">
                                            {riskPerTradeStepLabel
                                                ? `${riskPerTradeStepLabel} · Max ${maxConcurrent} concurrent`
                                                : `Max ${maxConcurrent} concurrent positions`}
                                        </p>
                                    </div>
                                </div>
                            </div>
                        </article>

                        {/* 3. Daily Loss Limit % */}
                        <article className="obsidian-card relative overflow-hidden p-5">
                            <div
                                aria-hidden="true"
                                className="pointer-events-none absolute inset-0"
                                style={{
                                    background:
                                        'radial-gradient(circle at 12% 18%, rgba(56, 189, 248, 0.13) 0%, transparent 55%)',
                                }}
                            />
                            <div className="relative">
                                <div className="flex items-center justify-between gap-2">
                                    <div className="flex items-center gap-3">
                                        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] bg-info text-fg-inverse">
                                            <AlertTriangleIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                                        </span>
                                        <h2 className="text-sm font-medium text-fg-primary">Daily Loss Limit</h2>
                                    </div>
                                    <span className="tabular-metric inline-flex h-6 items-center rounded-full border border-[rgba(56,189,248,0.28)] bg-[rgba(56,189,248,0.12)] px-2.5 text-xs font-medium text-info-text">
                                        FOMO {maxFomo}
                                    </span>
                                </div>

                                <div className="mt-5 flex items-end justify-between">
                                    <div>
                                        <p className="tabular-metric text-[28px] leading-[1.2] font-semibold text-fg-primary">
                                            {dailyLossLimit}
                                        </p>
                                        <p className="mt-1 text-xs text-fg-muted">
                                            Circuit breaker threshold per account
                                        </p>
                                    </div>
                                </div>
                            </div>
                        </article>

                        {/* 4. Bot Status */}
                        <article className="obsidian-card relative overflow-hidden p-5">
                            <div
                                aria-hidden="true"
                                className="pointer-events-none absolute inset-0"
                                style={{
                                    background: isBotPaused
                                        ? 'radial-gradient(circle at 12% 18%, rgba(250, 204, 21, 0.13) 0%, transparent 55%)'
                                        : 'radial-gradient(circle at 12% 18%, rgba(34, 229, 139, 0.14) 0%, transparent 55%)',
                                }}
                            />
                            <div className="relative">
                                <div className="flex items-center justify-between gap-2">
                                    <div className="flex items-center gap-3">
                                        <span
                                            className={[
                                                'flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] text-fg-inverse',
                                                isBotPaused ? 'bg-warning' : 'bg-success',
                                            ].join(' ')}
                                        >
                                            <ActivityIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                                        </span>
                                        <h2 className="text-sm font-medium text-fg-primary">Bot Status</h2>
                                    </div>
                                    <span
                                        className={[
                                            'inline-flex h-6 items-center gap-1 rounded-full border px-2.5 text-xs font-medium',
                                            isBotPaused
                                                ? 'border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.12)] text-warning-text'
                                                : 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text',
                                        ].join(' ')}
                                    >
                                        {isBotPaused ? (
                                            <PauseCircleIcon className="h-3.5 w-3.5" />
                                        ) : (
                                            <CheckCircleIcon className="h-3.5 w-3.5" />
                                        )}
                                        <span>{isBotPaused ? 'Paused' : 'Active'}</span>
                                    </span>
                                </div>

                                <div className="mt-5 flex items-end justify-between">
                                    <div>
                                        <p className="tabular-metric text-[28px] leading-[1.2] font-semibold text-fg-primary">
                                            {isBotPaused ? 'Paused' : 'Running'}
                                        </p>
                                        <p className="mt-1 text-xs text-fg-muted">
                                            {isBotPaused
                                                ? 'New signal execution is halted'
                                                : 'Ready for signal approvals'}
                                        </p>
                                    </div>
                                </div>
                            </div>
                        </article>
                    </div>
                </section>

                {/* Live Exchange Balance, Unrealized PnL & Realized PnL */}
                <ExchangeBalancePanel exchangeAccounts={exchange_accounts} />

                {/* Live Equity, 24h Risk Gauge & Worker Health */}
                <section
                    aria-label="Live Equity and Worker Health"
                    className="grid grid-cols-1 gap-4 xl:grid-cols-12 xl:gap-5"
                >
                    <article className="nebula-card relative overflow-hidden p-5 sm:p-6 xl:col-span-8">
                        <div className="flex flex-wrap items-start justify-between gap-4">
                            <div>
                                <div className="flex items-center gap-2.5">
                                    <h2 className="text-base font-semibold tracking-[-0.015em] text-fg-primary">
                                        Portfolio Equity &amp; 24h Risk Gauge
                                    </h2>
                                    <span
                                        className={[
                                            'inline-flex h-5 items-center gap-1.5 rounded-full border px-2 text-[11px] font-medium',
                                            wsConnected
                                                ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.10)] text-success-text'
                                                : 'border-[rgba(255,255,255,0.09)] bg-surface-alt text-fg-muted',
                                        ].join(' ')}
                                    >
                                        <span
                                            className={[
                                                'h-1.5 w-1.5 rounded-full',
                                                wsConnected ? 'bg-success' : 'bg-fg-muted',
                                            ].join(' ')}
                                        />
                                        <span>{wsConnected ? 'Live WS' : 'Syncing'}</span>
                                    </span>
                                </div>
                                <p className="mt-1 text-xs text-fg-muted">
                                    Aggregated balance and daily drawdown utilization across active exchange accounts.
                                </p>
                            </div>

                            <div className="text-left sm:text-right">
                                <p className="tabular-metric text-[28px] leading-tight font-semibold text-fg-primary">
                                    ${formatDecimal(totalCurrentEquity, 2)}
                                    <span className="ml-1.5 text-xs font-medium text-fg-muted">USDT</span>
                                </p>
                                <p
                                    className={[
                                        'tabular-metric mt-0.5 text-xs font-medium',
                                        equityDelta >= 0 ? 'text-success-text' : 'text-danger-text',
                                    ].join(' ')}
                                >
                                    {formatSignedUsdt(equityDelta)} today (24h loss: $
                                    {formatDecimal(totalRealizedLoss, 2)})
                                </p>
                            </div>
                        </div>

                        {risk_statuses.length === 0 ? (
                            <div className="mt-5 rounded-[12px] border border-[rgba(255,255,255,0.06)] bg-surface-alt/60 px-4 py-4 text-sm text-fg-secondary">
                                No active exchange accounts connected yet.{' '}
                                <Link href="/credentials" className="font-medium text-accent-300 hover:text-accent-200">
                                    Connect an API key
                                </Link>{' '}
                                to track live equity and daily drawdown limits.
                            </div>
                        ) : (
                            <div className="mt-5 grid grid-cols-1 gap-3 md:grid-cols-2">
                                {risk_statuses.map((acct) => {
                                    const lossPct = Math.max(0, Number(acct.cumulative_loss_pct) || 0);
                                    const limitPct = Math.max(0.01, Number(acct.daily_loss_limit_pct) || 5);
                                    const ratio = Math.min(100, (lossPct / limitPct) * 100);
                                    const isLocked = acct.circuit_breaker_status === 'LOCKED';

                                    return (
                                        <div
                                            key={acct.exchange_account_id}
                                            className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-3.5"
                                        >
                                            <div className="flex items-center justify-between gap-2">
                                                <div className="min-w-0">
                                                    <p className="truncate text-sm font-medium text-fg-primary">
                                                        {acct.label}
                                                    </p>
                                                    <p className="font-mono text-[11px] uppercase text-fg-muted">
                                                        {acct.exchange_code}
                                                    </p>
                                                </div>
                                                <span
                                                    className={[
                                                        'inline-flex h-6 shrink-0 items-center gap-1 rounded-full border px-2 text-[11px] font-medium',
                                                        isLocked
                                                            ? 'border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.13)] text-danger-text'
                                                            : 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text',
                                                    ].join(' ')}
                                                >
                                                    {isLocked && <LockIcon className="h-3 w-3" />}
                                                    <span>{acct.circuit_breaker_status}</span>
                                                </span>
                                            </div>

                                            <div className="mt-3 flex items-baseline justify-between gap-2 text-xs">
                                                <span className="tabular-metric font-semibold text-fg-primary">
                                                    ${formatDecimal(acct.current_equity, 2)}
                                                </span>
                                                <span className="tabular-metric text-fg-muted">
                                                    Loss {lossPct.toFixed(2)}% / {limitPct.toFixed(2)}%
                                                </span>
                                            </div>

                                            <div
                                                className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-white/[0.06]"
                                                role="progressbar"
                                                aria-label={`Daily loss usage for ${acct.label}`}
                                                aria-valuenow={Math.round(ratio)}
                                                aria-valuemin={0}
                                                aria-valuemax={100}
                                            >
                                                <div
                                                    className={[
                                                        'h-full rounded-full transition-all duration-300',
                                                        isLocked || ratio >= 85
                                                            ? 'bg-danger'
                                                            : ratio >= 50
                                                              ? 'bg-warning'
                                                              : 'bg-accent-500',
                                                    ].join(' ')}
                                                    style={{ width: `${ratio}%` }}
                                                />
                                            </div>
                                        </div>
                                    );
                                })}
                            </div>
                        )}
                    </article>

                    {/* Worker Health Badges */}
                    <article className="obsidian-card flex flex-col justify-between p-5 sm:p-6 xl:col-span-4">
                        <div>
                            <h2 className="text-base font-semibold tracking-[-0.015em] text-fg-primary">
                                Worker Health
                            </h2>
                            <p className="mt-1 text-xs text-fg-muted">
                                Redis heartbeat status for autonomous execution and market ingestion.
                            </p>

                            <div className="mt-4 space-y-3">
                                {[
                                    {
                                        key: 'autopilot',
                                        label: 'Autopilot Worker',
                                        desc: 'SL/TP & trailing execution loop',
                                        status: worker_health?.autopilot,
                                    },
                                    {
                                        key: 'market_ingest',
                                        label: 'Market Ingest',
                                        desc: 'Binance mark price & kline stream',
                                        status: worker_health?.market_ingest,
                                    },
                                ].map((worker) => {
                                    const online = worker.status?.online ?? false;
                                    return (
                                        <div
                                            key={worker.key}
                                            className="flex items-center justify-between gap-3 rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 px-3.5 py-3"
                                        >
                                            <div className="min-w-0">
                                                <p className="text-sm font-medium text-fg-primary">{worker.label}</p>
                                                <p className="truncate text-xs text-fg-muted">{worker.desc}</p>
                                            </div>
                                            <div className="text-right">
                                                <span
                                                    className={[
                                                        'inline-flex h-6 items-center gap-1.5 rounded-full border px-2.5 text-xs font-medium',
                                                        online
                                                            ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text'
                                                            : 'border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.13)] text-danger-text',
                                                    ].join(' ')}
                                                >
                                                    <span
                                                        className={[
                                                            'h-1.5 w-1.5 rounded-full',
                                                            online ? 'bg-success' : 'bg-danger',
                                                        ].join(' ')}
                                                    />
                                                    <span>{online ? 'Online' : 'Offline'}</span>
                                                </span>
                                                <p className="tabular-metric mt-1 text-[11px] text-fg-muted">
                                                    {formatRelativeAge(worker.status?.age_seconds)}
                                                </p>
                                            </div>
                                        </div>
                                    );
                                })}
                            </div>
                        </div>

                        <div className="mt-4 flex flex-wrap gap-2 pt-2">
                            <Link
                                href="/signals"
                                className="btn-nebula-primary inline-flex h-9 flex-1 items-center justify-center gap-1.5 rounded-[10px] px-3 text-xs font-medium"
                            >
                                <ZapIcon className="h-3.5 w-3.5" />
                                <span>Parse Signal</span>
                            </Link>
                            <Link
                                href="/trades"
                                className="inline-flex h-9 flex-1 items-center justify-center gap-1.5 rounded-[10px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-3 text-xs font-medium text-fg-primary transition-colors hover:bg-elevated"
                            >
                                <LayersIcon className="h-3.5 w-3.5" />
                                <span>All Trades</span>
                            </Link>
                        </div>
                    </article>
                </section>

                {/* Active Positions / Trades Table */}
                <section aria-labelledby="active-trades-heading" className="obsidian-card p-5 sm:p-6">
                    <div className="flex flex-wrap items-center justify-between gap-3">
                        <div>
                            <h2
                                id="active-trades-heading"
                                className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                            >
                                Active Positions &amp; Pending Approvals
                            </h2>
                            <p className="mt-0.5 text-xs text-fg-muted">
                                Real-time positions synced over WebSocket. Click any trade to inspect orders &amp;
                                fills.
                            </p>
                        </div>
                        <Link
                            href="/trades"
                            className="inline-flex items-center gap-1.5 text-xs font-medium text-accent-300 transition-colors hover:text-accent-200"
                        >
                            <span>View full history</span>
                            <ArrowRightIcon className="h-3.5 w-3.5" />
                        </Link>
                    </div>

                    {active_trades.length === 0 ? (
                        <div className="mt-4 flex flex-col items-center justify-center rounded-[14px] border border-dashed border-[rgba(255,255,255,0.09)] bg-surface-alt/40 px-6 py-10 text-center">
                            <LayersIcon className="h-8 w-8 text-fg-muted" />
                            <p className="mt-3 text-sm font-medium text-fg-primary">No active trades right now</p>
                            <p className="mt-1 max-w-md text-xs text-fg-muted">
                                Paste a trading signal in Signals or via Telegram to queue a new position.
                            </p>
                            <Link
                                href="/signals"
                                className="btn-nebula-primary mt-4 inline-flex h-9 items-center gap-2 rounded-[10px] px-4 text-xs font-medium"
                            >
                                <ZapIcon className="h-3.5 w-3.5" />
                                <span>Go to Signals</span>
                            </Link>
                        </div>
                    ) : (
                        <div className="mt-4 overflow-x-auto">
                            <table className="w-full min-w-[780px] border-collapse text-left text-sm">
                                <thead>
                                    <tr className="border-b border-[rgba(255,255,255,0.08)] bg-surface-alt/80 text-xs font-medium text-fg-muted">
                                        <th className="rounded-l-[8px] px-3.5 py-2.5">Instrument</th>
                                        <th className="px-3.5 py-2.5">Side / Lev</th>
                                        <th className="px-3.5 py-2.5">Status</th>
                                        <th className="px-3.5 py-2.5 text-right">Entry</th>
                                        <th className="px-3.5 py-2.5 text-right">Current SL</th>
                                        <th className="px-3.5 py-2.5 text-right">Remaining / Size</th>
                                        <th className="px-3.5 py-2.5 text-right">Realized PnL</th>
                                        <th className="rounded-r-[8px] px-3.5 py-2.5 text-right">Actions</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                    {active_trades.map((trade) => {
                                        const pnlNum = Number(trade.realized_pnl) || 0;
                                        return (
                                            <tr key={trade.id} className="transition-colors hover:bg-white/[0.025]">
                                                <td className="px-3.5 py-3">
                                                    <Link
                                                        href={`/trades/${trade.id}`}
                                                        className="font-semibold text-fg-primary hover:text-accent-300"
                                                    >
                                                        {trade.instrument.symbol}
                                                    </Link>
                                                    <p className="font-mono text-[11px] uppercase text-fg-muted">
                                                        {trade.instrument.exchange_code}
                                                    </p>
                                                </td>
                                                <td className="px-3.5 py-3">
                                                    <div className="flex items-center gap-1.5">
                                                        <span
                                                            className={[
                                                                'inline-flex h-5 items-center rounded-full border px-2 text-[11px] font-medium',
                                                                getSideBadgeClasses(trade.side),
                                                            ].join(' ')}
                                                        >
                                                            {trade.side}
                                                        </span>
                                                        <span className="tabular-metric text-xs font-medium text-fg-secondary">
                                                            {trade.leverage}x
                                                        </span>
                                                    </div>
                                                </td>
                                                <td className="px-3.5 py-3">
                                                    <span
                                                        className={[
                                                            'inline-flex h-6 items-center rounded-full border px-2.5 text-xs font-medium',
                                                            getTradeStatusBadgeClasses(trade.status),
                                                        ].join(' ')}
                                                    >
                                                        {trade.status}
                                                    </span>
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-fg-primary">
                                                    {formatPrice(trade.executed_entry ?? trade.planned_entry)}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-fg-secondary">
                                                    {formatPrice(trade.current_stop_loss)}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-fg-secondary">
                                                    {formatDecimal(trade.remaining_qty, 4)} /{' '}
                                                    {formatDecimal(trade.lot_size, 4)}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right">
                                                    <span
                                                        className={[
                                                            'text-xs font-semibold',
                                                            pnlNum >= 0 ? 'text-success-text' : 'text-danger-text',
                                                        ].join(' ')}
                                                    >
                                                        {formatSignedUsdt(trade.realized_pnl)}
                                                    </span>
                                                    <p className="text-[11px] text-fg-muted">
                                                        {formatSignedPct(trade.net_roi_pct)}
                                                    </p>
                                                </td>
                                                <td className="px-3.5 py-3 text-right">
                                                    <div className="inline-flex items-center justify-end gap-1.5">
                                                        <Link
                                                            href={`/trades/${trade.id}`}
                                                            className="inline-flex h-8 items-center rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-2.5 text-xs font-medium text-fg-primary transition-colors hover:bg-elevated"
                                                        >
                                                            Detail
                                                        </Link>
                                                        <Link
                                                            href={`/chart?symbol=${encodeURIComponent(trade.instrument.symbol)}`}
                                                            aria-label={`Open ${trade.instrument.symbol} in chart`}
                                                            className="inline-flex h-8 w-8 items-center justify-center rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt text-fg-secondary transition-colors hover:bg-elevated hover:text-fg-primary"
                                                        >
                                                            <CandlestickChartIcon className="h-3.5 w-3.5" />
                                                        </Link>
                                                    </div>
                                                </td>
                                            </tr>
                                        );
                                    })}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>

                {/* Quick Navigation & Setup Bento Row */}
                <section aria-label="Quick Actions" className="grid grid-cols-1 gap-4 lg:grid-cols-2 lg:gap-5">
                    <Link
                        href="/risk"
                        className="nebula-card group flex flex-col justify-between p-6 transition-colors hover:border-[rgba(167,139,250,0.38)]"
                    >
                        <div className="flex items-start justify-between gap-4">
                            <div className="flex items-center gap-3.5">
                                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-accent-300 text-fg-inverse">
                                    <ShieldIcon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h3 className="text-[15px] font-medium text-fg-primary">
                                        Risk &amp; Trading Settings
                                    </h3>
                                    <p className="mt-0.5 text-[13px] text-fg-secondary">
                                        Tune position sizing, daily loss circuit breaker, and bot pause state.
                                    </p>
                                </div>
                            </div>
                            <ArrowRightIcon className="h-5 w-5 shrink-0 text-fg-muted transition-transform group-hover:translate-x-0.5 group-hover:text-fg-primary" />
                        </div>

                        <div className="mt-5 flex flex-wrap items-center gap-2">
                            <span className="tabular-metric rounded-[8px] border border-[rgba(255,255,255,0.08)] bg-surface-alt px-2.5 py-1 text-xs text-fg-secondary">
                                Risk {riskPerTrade}
                            </span>
                            <span className="tabular-metric rounded-[8px] border border-[rgba(255,255,255,0.08)] bg-surface-alt px-2.5 py-1 text-xs text-fg-secondary">
                                Daily Cap {dailyLossLimit}
                            </span>
                            <span className="tabular-metric rounded-[8px] border border-[rgba(255,255,255,0.08)] bg-surface-alt px-2.5 py-1 text-xs text-fg-secondary">
                                Leverage {defaultLeverage}x
                            </span>
                        </div>
                    </Link>

                    <Link
                        href="/credentials"
                        className="obsidian-card group flex flex-col justify-between p-6 transition-colors hover:border-[rgba(255,255,255,0.16)]"
                    >
                        <div className="flex items-start justify-between gap-4">
                            <div className="flex items-center gap-3.5">
                                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-white text-fg-inverse">
                                    <KeyIcon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h3 className="text-[15px] font-medium text-fg-primary">
                                        Exchange Credentials Vault
                                    </h3>
                                    <p className="mt-0.5 text-[13px] text-fg-secondary">
                                        Connect non-custodial Binance, Bybit, or OKX API keys with AES-256-GCM
                                        encryption.
                                    </p>
                                </div>
                            </div>
                            <ArrowRightIcon className="h-5 w-5 shrink-0 text-fg-muted transition-transform group-hover:translate-x-0.5 group-hover:text-fg-primary" />
                        </div>

                        <div className="mt-5 flex flex-wrap items-center gap-2">
                            <span className="tabular-metric rounded-[8px] border border-[rgba(255,255,255,0.08)] bg-surface-alt px-2.5 py-1 text-xs text-fg-secondary">
                                {exchange_accounts.length} Connected{' '}
                                {exchange_accounts.length === 1 ? 'Account' : 'Accounts'}
                            </span>
                            <span className="tabular-metric rounded-[8px] border border-[rgba(255,255,255,0.08)] bg-surface-alt px-2.5 py-1 text-xs text-fg-secondary">
                                {verifiedExchanges} Verified
                            </span>
                        </div>
                    </Link>
                </section>
            </div>
        </AppShell>
    );
}
