import { useEffect, useState } from 'react';
import { Head, Link, router } from '@inertiajs/react';
import {
    AlertTriangleIcon,
    CandlestickChartIcon,
    CheckCircleIcon,
    CloseIcon,
    LayersIcon,
    ShieldIcon,
} from '@/components/Icons';
import { useUserRealtimeSync } from '@/hooks/useUserRealtimeSync';
import AppShell from '@/layouts/AppShell';
import {
    formatDecimal,
    formatPrice,
    formatSignedPct,
    formatSignedUsdt,
    formatTimestamp,
    getSideBadgeClasses,
    getTradeStatusBadgeClasses,
} from '@/lib/tradingFormat';
import type { ExchangeAccountSummary, TradeDetailDto, TradeOrderFillDto } from '@/types';

interface TradeShowProps {
    trade: TradeDetailDto;
    exchange_account: ExchangeAccountSummary;
}

type ConfirmAction = 'approve' | 'reject' | 'emergency-close' | null;

interface FlattenedFill extends TradeOrderFillDto {
    orderPurpose: string;
    orderType: string;
}

const EMERGENCY_CLOSEABLE_STATUSES = new Set(['OPEN', 'PARTIALLY_CLOSED', 'SL_MOVED_TO_BE', 'TRAILING_ACTIVE']);

export default function TradesShow({ trade, exchange_account }: TradeShowProps) {
    const [confirmAction, setConfirmAction] = useState<ConfirmAction>(null);
    const [submitting, setSubmitting] = useState(false);

    useUserRealtimeSync({
        only: ['trade', 'exchange_account', 'risk_banner'],
        eventTypes: ['trade_update', 'risk_update'],
    });

    useEffect(() => {
        if (!confirmAction) return;
        const onKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape' && !submitting) {
                setConfirmAction(null);
            }
        };
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    }, [confirmAction, submitting]);

    const handleConfirmAction = () => {
        if (!confirmAction || submitting) return;
        const endpoint = `/trades/${trade.id}/${confirmAction}`;
        router.post(
            endpoint,
            {},
            {
                preserveScroll: true,
                onStart: () => setSubmitting(true),
                onFinish: () => {
                    setSubmitting(false);
                    setConfirmAction(null);
                },
            },
        );
    };

    const canApproveOrReject = trade.status === 'PENDING_APPROVAL';
    const canEmergencyClose = EMERGENCY_CLOSEABLE_STATUSES.has(trade.status);

    const pnlNum = Number(trade.realized_pnl) || 0;
    const roiNum = Number(trade.net_roi_pct) || 0;

    const allFills: FlattenedFill[] = trade.orders.flatMap((order) =>
        order.fills.map((fill) => ({
            ...fill,
            orderPurpose: order.purpose,
            orderType: order.order_type,
        })),
    );

    const modalMeta =
        confirmAction === 'approve'
            ? {
                  title: 'Approve & Execute Trade',
                  description: `Submit market/limit entry and initial stop-loss orders for ${trade.instrument.symbol} (${trade.side} ${trade.leverage}x) on ${exchange_account.label}.`,
                  confirmLabel: 'Approve & Execute',
                  confirmClasses: 'btn-nebula-primary',
                  iconBg: 'bg-success text-fg-inverse',
                  Icon: CheckCircleIcon,
              }
            : confirmAction === 'reject'
              ? {
                    title: 'Reject Pending Trade',
                    description: `Cancel this pending ${trade.instrument.symbol} trade proposal without placing any orders on ${exchange_account.label}.`,
                    confirmLabel: 'Reject Trade',
                    confirmClasses:
                        'border border-[rgba(244,63,94,0.40)] bg-[rgba(244,63,94,0.18)] text-danger-text hover:bg-[rgba(244,63,94,0.28)]',
                    iconBg: 'bg-danger text-fg-inverse',
                    Icon: AlertTriangleIcon,
                }
              : confirmAction === 'emergency-close'
                ? {
                      title: 'Emergency Close Position',
                      description: `Immediately cancel remaining conditional/regular orders and close ${formatDecimal(trade.remaining_qty, 4)} ${trade.instrument.symbol} at market price on ${exchange_account.label}.`,
                      confirmLabel: 'Confirm Emergency Close',
                      confirmClasses: 'bg-danger text-fg-inverse hover:opacity-90',
                      iconBg: 'bg-danger text-fg-inverse',
                      Icon: AlertTriangleIcon,
                  }
                : null;

    return (
        <AppShell
            title={`${trade.instrument.symbol} · ${trade.side}`}
            headerActions={
                <div className="flex items-center gap-2">
                    <Link
                        href="/trades"
                        className="inline-flex h-9 items-center rounded-[10px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-3 text-xs font-medium text-fg-secondary transition-colors hover:bg-elevated hover:text-fg-primary"
                    >
                        All Trades
                    </Link>
                    <Link
                        href={`/chart?symbol=${encodeURIComponent(trade.instrument.symbol)}`}
                        className="btn-nebula-primary inline-flex h-9 items-center gap-1.5 rounded-[10px] px-3.5 text-xs font-medium"
                    >
                        <CandlestickChartIcon className="h-3.5 w-3.5" />
                        <span>Open in /chart</span>
                    </Link>
                </div>
            }
        >
            <Head title={`Trade ${trade.instrument.symbol}`} />

            <div className="space-y-6">
                {/* Trade Summary & Action Controls */}
                <section aria-label="Trade Summary" className="nebula-card p-5 sm:p-6">
                    <div className="flex flex-wrap items-start justify-between gap-4">
                        <div className="space-y-2">
                            <div className="flex flex-wrap items-center gap-2">
                                <span
                                    className={[
                                        'inline-flex h-6 items-center rounded-full border px-2.5 text-xs font-semibold',
                                        getSideBadgeClasses(trade.side),
                                    ].join(' ')}
                                >
                                    {trade.side} {trade.leverage}x
                                </span>
                                <span
                                    className={[
                                        'inline-flex h-6 items-center rounded-full border px-2.5 text-xs font-medium',
                                        getTradeStatusBadgeClasses(trade.status),
                                    ].join(' ')}
                                >
                                    {trade.status}
                                </span>
                                <span className="rounded-full border border-[rgba(255,255,255,0.09)] bg-surface-alt px-2.5 py-0.5 font-mono text-xs text-fg-secondary">
                                    {exchange_account.label} ({exchange_account.exchange_code.toUpperCase()}
                                    {exchange_account.is_testnet ? ' Testnet' : ''})
                                </span>
                            </div>

                            <p className="text-xs text-fg-muted">
                                Trade ID: <span className="font-mono text-fg-secondary">{trade.id}</span> ·{' '}
                                {trade.margin_mode} / {trade.position_mode}
                                {trade.exit_reason ? ` · Exit: ${trade.exit_reason}` : ''}
                            </p>
                        </div>

                        <div className="flex flex-wrap items-center gap-2.5">
                            {canApproveOrReject && (
                                <>
                                    <button
                                        type="button"
                                        onClick={() => setConfirmAction('approve')}
                                        className="btn-nebula-primary inline-flex h-10 items-center gap-2 rounded-[10px] px-4 text-xs font-semibold"
                                    >
                                        <CheckCircleIcon className="h-4 w-4" />
                                        <span>Approve &amp; Execute</span>
                                    </button>
                                    <button
                                        type="button"
                                        onClick={() => setConfirmAction('reject')}
                                        className="inline-flex h-10 items-center gap-2 rounded-[10px] border border-[rgba(244,63,94,0.34)] bg-[rgba(244,63,94,0.12)] px-4 text-xs font-semibold text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.20)]"
                                    >
                                        <CloseIcon className="h-4 w-4" />
                                        <span>Reject</span>
                                    </button>
                                </>
                            )}

                            {canEmergencyClose && (
                                <button
                                    type="button"
                                    onClick={() => setConfirmAction('emergency-close')}
                                    className="inline-flex h-10 items-center gap-2 rounded-[10px] border border-[rgba(244,63,94,0.40)] bg-[rgba(244,63,94,0.16)] px-4 text-xs font-semibold text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.25)]"
                                >
                                    <AlertTriangleIcon className="h-4 w-4" />
                                    <span>Emergency Close</span>
                                </button>
                            )}
                        </div>
                    </div>

                    {/* Key Metrics Grid */}
                    <div className="mt-5 grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
                        <div className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-3">
                            <p className="text-[11px] font-medium text-fg-muted">Entry Price</p>
                            <p className="tabular-metric mt-1 font-mono text-sm font-semibold text-fg-primary">
                                {formatPrice(trade.executed_entry ?? trade.planned_entry)}
                            </p>
                            {trade.executed_entry && (
                                <p className="tabular-metric text-[11px] text-fg-muted">
                                    Plan {formatPrice(trade.planned_entry)}
                                </p>
                            )}
                        </div>

                        <div className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-3">
                            <p className="text-[11px] font-medium text-fg-muted">Current Stop Loss</p>
                            <p className="tabular-metric mt-1 font-mono text-sm font-semibold text-danger-text">
                                {formatPrice(trade.current_stop_loss)}
                            </p>
                            <p className="tabular-metric text-[11px] text-fg-muted">
                                Init {formatPrice(trade.stop_loss)}
                            </p>
                        </div>

                        <div className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-3">
                            <p className="text-[11px] font-medium text-fg-muted">Size (Rem / Lot)</p>
                            <p className="tabular-metric mt-1 font-mono text-sm font-semibold text-fg-primary">
                                {formatDecimal(trade.remaining_qty, 4)}
                            </p>
                            <p className="tabular-metric text-[11px] text-fg-muted">
                                of {formatDecimal(trade.lot_size, 4)}
                            </p>
                        </div>

                        <div className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-3">
                            <p className="text-[11px] font-medium text-fg-muted">Risk / Margin</p>
                            <p className="tabular-metric mt-1 font-mono text-sm font-semibold text-fg-primary">
                                ${formatDecimal(trade.risk_amount_usdt, 2)}
                            </p>
                            <p className="tabular-metric text-[11px] text-fg-muted">
                                Margin ${formatDecimal(trade.initial_margin, 2)}
                            </p>
                        </div>

                        <div className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-3">
                            <p className="text-[11px] font-medium text-fg-muted">Realized PnL</p>
                            <p
                                className={[
                                    'tabular-metric mt-1 font-mono text-sm font-semibold',
                                    pnlNum >= 0 ? 'text-success-text' : 'text-danger-text',
                                ].join(' ')}
                            >
                                {formatSignedUsdt(trade.realized_pnl)}
                            </p>
                            <p className="tabular-metric text-[11px] text-fg-muted">
                                Fees ${formatDecimal(trade.total_fee_usdt, 4)}
                            </p>
                        </div>

                        <div className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-3">
                            <p className="text-[11px] font-medium text-fg-muted">Net ROI</p>
                            <p
                                className={[
                                    'tabular-metric mt-1 font-mono text-sm font-semibold',
                                    roiNum >= 0 ? 'text-success-text' : 'text-danger-text',
                                ].join(' ')}
                            >
                                {formatSignedPct(trade.net_roi_pct)}
                            </p>
                            <p className="text-[11px] text-fg-muted">
                                {trade.opened_at ? `Opened ${formatTimestamp(trade.opened_at)}` : 'Not opened yet'}
                            </p>
                        </div>
                    </div>
                </section>

                {/* TP1 / TP2 / TP3 Allocation Progress */}
                <section aria-labelledby="tp-targets-heading" className="obsidian-card p-5 sm:p-6">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <div>
                            <h2
                                id="tp-targets-heading"
                                className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                            >
                                Take-Profit Targets &amp; Allocation
                            </h2>
                            <p className="mt-0.5 text-xs text-fg-muted">
                                Partial exit allocation (
                                {trade.targets.map((t) => `${Number(t.allocation_pct)}%`).join(' / ') || 'None'}) and
                                stop-loss automation triggers.
                            </p>
                        </div>
                    </div>

                    {trade.targets.length === 0 ? (
                        <p className="mt-4 text-xs text-fg-muted">No take-profit targets configured for this trade.</p>
                    ) : (
                        <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-3">
                            {trade.targets.map((target) => {
                                const planned = Number(target.planned_qty) || 0;
                                const executed = Number(target.executed_qty) || 0;
                                const fillPct = planned > 0 ? Math.min(100, (executed / planned) * 100) : 0;

                                return (
                                    <div
                                        key={target.id}
                                        className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-4"
                                    >
                                        <div className="flex items-center justify-between gap-2">
                                            <div className="flex items-center gap-2">
                                                <span className="font-mono text-sm font-semibold text-fg-primary">
                                                    TP{target.target_index}
                                                </span>
                                                <span className="tabular-metric rounded-[6px] border border-[rgba(167,139,250,0.3)] bg-accent-600/15 px-2 py-0.5 text-[11px] font-medium text-accent-200">
                                                    {Number(target.allocation_pct)}%
                                                </span>
                                            </div>
                                            <span
                                                className={[
                                                    'inline-flex h-5 items-center rounded-full border px-2 text-[11px] font-medium',
                                                    getTradeStatusBadgeClasses(target.status),
                                                ].join(' ')}
                                            >
                                                {target.status}
                                            </span>
                                        </div>

                                        <div className="mt-3 flex items-baseline justify-between">
                                            <span className="text-xs text-fg-muted">Target Price</span>
                                            <span className="tabular-metric font-mono text-sm font-semibold text-fg-primary">
                                                {formatPrice(target.target_price)}
                                            </span>
                                        </div>

                                        <div className="mt-1.5 flex items-baseline justify-between text-xs">
                                            <span className="text-fg-muted">Filled Qty</span>
                                            <span className="tabular-metric font-mono text-fg-secondary">
                                                {formatDecimal(target.executed_qty, 4)} /{' '}
                                                {formatDecimal(target.planned_qty, 4)}
                                            </span>
                                        </div>

                                        <div
                                            className="mt-2.5 h-1.5 w-full overflow-hidden rounded-full bg-white/[0.06]"
                                            role="progressbar"
                                            aria-label={`TP${target.target_index} fill progress`}
                                            aria-valuenow={Math.round(fillPct)}
                                            aria-valuemin={0}
                                            aria-valuemax={100}
                                        >
                                            <div
                                                className="h-full rounded-full bg-success transition-all duration-300"
                                                style={{ width: `${fillPct}%` }}
                                            />
                                        </div>

                                        <div className="mt-2.5 flex items-center justify-between text-[11px] text-fg-muted">
                                            <span>SL Action: {target.sl_action_on_hit}</span>
                                            {target.avg_fill_price && (
                                                <span className="tabular-metric font-mono text-fg-secondary">
                                                    Avg {formatPrice(target.avg_fill_price)}
                                                </span>
                                            )}
                                        </div>
                                    </div>
                                );
                            })}
                        </div>
                    )}
                </section>

                {/* Orders Table (REGULAR vs ALGO_CONDITIONAL) */}
                <section aria-labelledby="orders-heading" className="obsidian-card p-5 sm:p-6">
                    <div>
                        <h2 id="orders-heading" className="text-base font-semibold tracking-[-0.015em] text-fg-primary">
                            Exchange Orders
                        </h2>
                        <p className="mt-0.5 text-xs text-fg-muted">
                            Distinguishes <span className="font-mono text-fg-secondary">REGULAR</span> orders from{' '}
                            <span className="font-mono text-accent-300">ALGO_CONDITIONAL</span> trigger orders.
                        </p>
                    </div>

                    {trade.orders.length === 0 ? (
                        <p className="mt-4 text-xs text-fg-muted">No exchange orders placed for this trade yet.</p>
                    ) : (
                        <div className="mt-4 overflow-x-auto">
                            <table className="w-full min-w-[980px] border-collapse text-left text-sm">
                                <thead>
                                    <tr className="border-b border-[rgba(255,255,255,0.08)] bg-surface-alt/80 text-xs font-medium text-fg-muted">
                                        <th className="rounded-l-[8px] px-3.5 py-2.5">Purpose / Type</th>
                                        <th className="px-3.5 py-2.5">Category</th>
                                        <th className="px-3.5 py-2.5">Exchange ID</th>
                                        <th className="px-3.5 py-2.5 text-right">Price / Trigger</th>
                                        <th className="px-3.5 py-2.5 text-right">Exec / Qty</th>
                                        <th className="px-3.5 py-2.5">Status</th>
                                        <th className="rounded-r-[8px] px-3.5 py-2.5 text-right">Created</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                    {trade.orders.map((order) => {
                                        const isAlgo = order.order_category === 'ALGO_CONDITIONAL';
                                        return (
                                            <tr
                                                key={order.id}
                                                className="align-top transition-colors hover:bg-white/[0.025]"
                                            >
                                                <td className="px-3.5 py-3">
                                                    <div className="flex items-center gap-2">
                                                        <span className="font-semibold text-fg-primary">
                                                            {order.purpose}
                                                        </span>
                                                        <span
                                                            className={[
                                                                'inline-flex h-5 items-center rounded-full border px-2 text-[11px] font-medium',
                                                                getSideBadgeClasses(order.side),
                                                            ].join(' ')}
                                                        >
                                                            {order.side}
                                                        </span>
                                                    </div>
                                                    <p className="mt-0.5 font-mono text-[11px] text-fg-muted">
                                                        {order.order_type}
                                                        {order.reduce_only ? ' · reduceOnly' : ''}
                                                        {order.close_position ? ' · closePos' : ''}
                                                    </p>
                                                </td>
                                                <td className="px-3.5 py-3">
                                                    <span
                                                        className={[
                                                            'inline-flex h-6 items-center rounded-full border px-2.5 font-mono text-[11px] font-medium',
                                                            isAlgo
                                                                ? 'border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.16)] text-accent-200'
                                                                : 'border-[rgba(56,189,248,0.28)] bg-[rgba(56,189,248,0.12)] text-info-text',
                                                        ].join(' ')}
                                                    >
                                                        {order.order_category}
                                                    </span>
                                                </td>
                                                <td className="px-3.5 py-3 font-mono text-xs text-fg-secondary">
                                                    {isAlgo ? (
                                                        <div>
                                                            <p>
                                                                <span className="text-fg-muted">Algo:</span>{' '}
                                                                {order.exchange_algo_id ?? '—'}
                                                            </p>
                                                            {order.exchange_order_id && (
                                                                <p className="text-[11px] text-fg-muted">
                                                                    Ord: {order.exchange_order_id}
                                                                </p>
                                                            )}
                                                        </div>
                                                    ) : (
                                                        <p>
                                                            <span className="text-fg-muted">Ord:</span>{' '}
                                                            {order.exchange_order_id ?? '—'}
                                                        </p>
                                                    )}
                                                    <p className="mt-0.5 text-[11px] text-fg-muted">
                                                        CID: {order.client_order_id}
                                                    </p>
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs">
                                                    <p className="text-fg-primary">
                                                        {order.avg_fill_price
                                                            ? `Avg ${formatPrice(order.avg_fill_price)}`
                                                            : order.price
                                                              ? formatPrice(order.price)
                                                              : 'Market'}
                                                    </p>
                                                    {order.trigger_price && (
                                                        <p className="mt-0.5 text-warning-text">
                                                            Trig {formatPrice(order.trigger_price)}
                                                        </p>
                                                    )}
                                                    {order.activate_price && (
                                                        <p className="text-[11px] text-fg-muted">
                                                            Act {formatPrice(order.activate_price)}
                                                            {order.callback_rate ? ` (${order.callback_rate}%)` : ''}
                                                        </p>
                                                    )}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-fg-secondary">
                                                    {formatDecimal(order.executed_quantity, 4)} /{' '}
                                                    {formatDecimal(order.quantity, 4)}
                                                </td>
                                                <td className="px-3.5 py-3">
                                                    <span
                                                        className={[
                                                            'inline-flex h-6 items-center rounded-full border px-2.5 text-xs font-medium',
                                                            getTradeStatusBadgeClasses(order.status),
                                                        ].join(' ')}
                                                    >
                                                        {order.status}
                                                    </span>
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right text-xs text-fg-muted">
                                                    {formatTimestamp(order.created_at)}
                                                </td>
                                            </tr>
                                        );
                                    })}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>

                {/* Order Fills & Trade Events Timeline */}
                <div className="grid grid-cols-1 gap-6 xl:grid-cols-12">
                    {/* Order Fills */}
                    <section aria-labelledby="fills-heading" className="obsidian-card p-5 sm:p-6 xl:col-span-7">
                        <div className="flex items-center gap-2.5">
                            <LayersIcon className="h-4 w-4 text-accent-300" />
                            <h2
                                id="fills-heading"
                                className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                            >
                                Order Fills ({allFills.length})
                            </h2>
                        </div>

                        {allFills.length === 0 ? (
                            <p className="mt-4 text-xs text-fg-muted">No execution fills recorded yet.</p>
                        ) : (
                            <div className="mt-4 overflow-x-auto">
                                <table className="w-full min-w-[600px] border-collapse text-left text-xs">
                                    <thead>
                                        <tr className="border-b border-[rgba(255,255,255,0.08)] bg-surface-alt/80 font-medium text-fg-muted">
                                            <th className="rounded-l-[8px] px-3 py-2">Order / Trade ID</th>
                                            <th className="px-3 py-2 text-right">Price</th>
                                            <th className="px-3 py-2 text-right">Qty</th>
                                            <th className="px-3 py-2 text-right">Fee</th>
                                            <th className="px-3 py-2 text-right">PnL</th>
                                            <th className="rounded-r-[8px] px-3 py-2 text-right">Filled At</th>
                                        </tr>
                                    </thead>
                                    <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                        {allFills.map((fill) => {
                                            const fillPnl = Number(fill.realized_pnl) || 0;
                                            return (
                                                <tr key={fill.id} className="hover:bg-white/[0.025]">
                                                    <td className="px-3 py-2.5">
                                                        <p className="font-medium text-fg-primary">
                                                            {fill.orderPurpose}{' '}
                                                            <span className="text-fg-muted">
                                                                ({fill.is_maker ? 'Maker' : 'Taker'})
                                                            </span>
                                                        </p>
                                                        <p className="font-mono text-[11px] text-fg-muted">
                                                            #{fill.exchange_trade_id}
                                                        </p>
                                                    </td>
                                                    <td className="tabular-metric px-3 py-2.5 text-right font-mono text-fg-primary">
                                                        {formatPrice(fill.price)}
                                                    </td>
                                                    <td className="tabular-metric px-3 py-2.5 text-right font-mono text-fg-secondary">
                                                        {formatDecimal(fill.quantity, 4)}
                                                    </td>
                                                    <td className="tabular-metric px-3 py-2.5 text-right font-mono text-fg-muted">
                                                        ${formatDecimal(fill.commission_usdt, 4)}
                                                    </td>
                                                    <td
                                                        className={[
                                                            'tabular-metric px-3 py-2.5 text-right font-mono font-semibold',
                                                            fillPnl >= 0 ? 'text-success-text' : 'text-danger-text',
                                                        ].join(' ')}
                                                    >
                                                        {formatSignedUsdt(fill.realized_pnl)}
                                                    </td>
                                                    <td className="tabular-metric px-3 py-2.5 text-right text-fg-muted">
                                                        {formatTimestamp(fill.filled_at)}
                                                    </td>
                                                </tr>
                                            );
                                        })}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </section>

                    {/* Trade Events Timeline */}
                    <section aria-labelledby="events-heading" className="obsidian-card p-5 sm:p-6 xl:col-span-5">
                        <div className="flex items-center gap-2.5">
                            <ShieldIcon className="h-4 w-4 text-accent-300" />
                            <h2
                                id="events-heading"
                                className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                            >
                                Trade Events Timeline
                            </h2>
                        </div>

                        {trade.events.length === 0 ? (
                            <p className="mt-4 text-xs text-fg-muted">No lifecycle events recorded yet.</p>
                        ) : (
                            <ol className="mt-4 max-h-[420px] space-y-3 overflow-y-auto pr-1">
                                {trade.events.map((ev) => (
                                    <li
                                        key={ev.id}
                                        className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/70 p-3"
                                    >
                                        <div className="flex items-center justify-between gap-2">
                                            <span className="font-mono text-xs font-semibold text-fg-primary">
                                                {ev.event_type}
                                            </span>
                                            <span className="tabular-metric text-[11px] text-fg-muted">
                                                {formatTimestamp(ev.created_at)}
                                            </span>
                                        </div>
                                        {Object.keys(ev.payload ?? {}).length > 0 && (
                                            <pre className="mt-2 overflow-x-auto rounded-[8px] bg-void/70 p-2 font-mono text-[11px] text-fg-secondary">
                                                {JSON.stringify(ev.payload, null, 2)}
                                            </pre>
                                        )}
                                    </li>
                                ))}
                            </ol>
                        )}
                    </section>
                </div>
            </div>

            {/* Confirmation Modal (Approve / Reject / Emergency Close) */}
            {confirmAction && modalMeta && (
                <div
                    className="fixed inset-0 z-50 flex items-center justify-center p-4"
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="trade-confirm-modal-title"
                    aria-describedby="trade-confirm-modal-description"
                >
                    <div
                        className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                        onClick={() => {
                            if (!submitting) setConfirmAction(null);
                        }}
                        aria-hidden="true"
                    />

                    <div className="glass-overlay relative z-10 w-full max-w-[480px] rounded-[20px] p-6">
                        <div className="flex items-start justify-between gap-4">
                            <div className="flex items-center gap-3.5">
                                <span
                                    className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] ${modalMeta.iconBg}`}
                                >
                                    <modalMeta.Icon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="trade-confirm-modal-title"
                                        className="text-lg font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        {modalMeta.title}
                                    </h2>
                                    <p className="text-xs text-fg-secondary">{trade.instrument.symbol}</p>
                                </div>
                            </div>

                            <button
                                type="button"
                                onClick={() => setConfirmAction(null)}
                                disabled={submitting}
                                aria-label="Close confirmation dialog"
                                className="inline-flex h-9 w-9 items-center justify-center rounded-[10px] text-fg-muted transition-colors hover:bg-white/[0.06] hover:text-fg-primary disabled:opacity-45"
                            >
                                <CloseIcon className="h-4 w-4" />
                            </button>
                        </div>

                        <p
                            id="trade-confirm-modal-description"
                            className="mt-4 text-sm leading-relaxed text-fg-secondary"
                        >
                            {modalMeta.description}
                        </p>

                        <div className="mt-6 flex items-center justify-end gap-2.5">
                            <button
                                type="button"
                                onClick={() => setConfirmAction(null)}
                                disabled={submitting}
                                className="inline-flex h-10 items-center rounded-[10px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-4 text-xs font-medium text-fg-secondary transition-colors hover:bg-elevated hover:text-fg-primary disabled:opacity-45"
                            >
                                Cancel
                            </button>
                            <button
                                type="button"
                                onClick={handleConfirmAction}
                                disabled={submitting}
                                className={`inline-flex h-10 items-center rounded-[10px] px-4 text-xs font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-45 ${modalMeta.confirmClasses}`}
                            >
                                {submitting ? 'Processing...' : modalMeta.confirmLabel}
                            </button>
                        </div>
                    </div>
                </div>
            )}
        </AppShell>
    );
}
