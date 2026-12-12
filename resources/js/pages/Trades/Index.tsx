import { Head, Link, router } from '@inertiajs/react';
import { CandlestickChartIcon, LayersIcon, ZapIcon } from '@/components/Icons';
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
import type { ExchangeAccountSummary, PaginationMeta, TradeSummaryDto } from '@/types';

interface TradesIndexProps {
    trades: TradeSummaryDto[];
    pagination: PaginationMeta;
    exchange_accounts: ExchangeAccountSummary[];
    filters: {
        status: string | null;
    };
}

const TRADE_STATUS_TABS = [
    'ALL',
    'ACTIVE',
    'PENDING_APPROVAL',
    'OPEN',
    'PARTIALLY_CLOSED',
    'CLOSED',
    'SL_HIT',
] as const;

export default function TradesIndex({
    trades = [],
    pagination,
    exchange_accounts = [],
    filters,
}: TradesIndexProps) {
    useUserRealtimeSync({
        only: ['trades', 'risk_banner'],
        eventTypes: ['trade_update', 'risk_update'],
    });

    const activeStatus = filters?.status?.toUpperCase() ?? 'ALL';
    const accountLabelById = new Map(exchange_accounts.map((acc) => [acc.id, acc.label]));

    const handleStatusChange = (status: string) => {
        router.get(
            '/trades',
            status === 'ALL' ? {} : { status },
            { preserveState: true, preserveScroll: true },
        );
    };

    const handlePageChange = (nextPage: number) => {
        if (nextPage < 1 || nextPage > pagination.pages) return;
        router.get(
            '/trades',
            {
                ...(activeStatus !== 'ALL' ? { status: activeStatus } : {}),
                page: nextPage,
            },
            { preserveState: true, preserveScroll: true },
        );
    };

    return (
        <AppShell
            title="Trades"
            headerActions={
                <Link
                    href="/signals"
                    className="btn-nebula-primary inline-flex h-9 items-center gap-2 rounded-[10px] px-3.5 text-xs font-medium"
                >
                    <ZapIcon className="h-3.5 w-3.5" />
                    <span>New Signal</span>
                </Link>
            }
        >
            <Head title="Trades" />

            <div className="space-y-5">
                {/* Status Filter Tabs */}
                <div className="obsidian-card p-3">
                    <div
                        role="tablist"
                        aria-label="Filter trades by status"
                        className="flex flex-wrap items-center gap-1.5"
                    >
                        {TRADE_STATUS_TABS.map((status) => {
                            const selected = activeStatus === status;
                            return (
                                <button
                                    key={status}
                                    type="button"
                                    role="tab"
                                    aria-selected={selected}
                                    onClick={() => handleStatusChange(status)}
                                    className={[
                                        'h-8 rounded-[8px] px-3 text-xs font-medium transition-colors',
                                        selected
                                            ? 'bg-accent-600 text-white'
                                            : 'border border-transparent text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                                    ].join(' ')}
                                >
                                    {status.replace(/_/g, ' ')}
                                </button>
                            );
                        })}
                    </div>
                </div>

                {/* Trades Table */}
                <section aria-labelledby="trades-table-heading" className="obsidian-card p-5 sm:p-6">
                    <div className="flex flex-wrap items-center justify-between gap-3">
                        <div>
                            <h2
                                id="trades-table-heading"
                                className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                            >
                                Trade Execution Ledger
                            </h2>
                            <p className="mt-0.5 text-xs text-fg-muted">
                                {pagination.total} total {pagination.total === 1 ? 'trade' : 'trades'}
                            </p>
                        </div>
                    </div>

                    {trades.length === 0 ? (
                        <div className="mt-5 flex flex-col items-center justify-center rounded-[14px] border border-dashed border-[rgba(255,255,255,0.09)] bg-surface-alt/40 px-6 py-12 text-center">
                            <LayersIcon className="h-8 w-8 text-fg-muted" />
                            <p className="mt-3 text-sm font-medium text-fg-primary">
                                No trades match the {activeStatus.replace(/_/g, ' ')} filter
                            </p>
                            <p className="mt-1 text-xs text-fg-muted">
                                Parse a signal or switch status tabs to inspect historical executions.
                            </p>
                        </div>
                    ) : (
                        <div className="mt-4 overflow-x-auto">
                            <table className="w-full min-w-[960px] border-collapse text-left text-sm">
                                <thead>
                                    <tr className="border-b border-[rgba(255,255,255,0.08)] bg-surface-alt/80 text-xs font-medium text-fg-muted">
                                        <th className="rounded-l-[8px] px-3.5 py-2.5">Instrument / Account</th>
                                        <th className="px-3.5 py-2.5">Side / Lev</th>
                                        <th className="px-3.5 py-2.5">Status</th>
                                        <th className="px-3.5 py-2.5 text-right">Entry</th>
                                        <th className="px-3.5 py-2.5 text-right">Current SL</th>
                                        <th className="px-3.5 py-2.5 text-right">Qty (Rem / Lot)</th>
                                        <th className="px-3.5 py-2.5 text-right">Realized PnL / ROI</th>
                                        <th className="px-3.5 py-2.5">Created</th>
                                        <th className="rounded-r-[8px] px-3.5 py-2.5 text-right">Actions</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                    {trades.map((trade) => {
                                        const pnlNum = Number(trade.realized_pnl) || 0;
                                        const roiNum = Number(trade.net_roi_pct) || 0;
                                        const accountLabel = accountLabelById.get(trade.exchange_account_id);

                                        return (
                                            <tr key={trade.id} className="transition-colors hover:bg-white/[0.025]">
                                                <td className="px-3.5 py-3">
                                                    <Link
                                                        href={`/trades/${trade.id}`}
                                                        className="font-semibold text-fg-primary hover:text-accent-300"
                                                    >
                                                        {trade.instrument.symbol}
                                                    </Link>
                                                    <p className="mt-0.5 text-[11px] text-fg-muted">
                                                        <span className="font-mono uppercase">
                                                            {trade.instrument.exchange_code}
                                                        </span>
                                                        {accountLabel ? ` · ${accountLabel}` : ''}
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
                                                    <p className="mt-1 text-[11px] text-fg-muted">
                                                        {trade.margin_mode} · {trade.position_mode}
                                                    </p>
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
                                                    <p>{formatPrice(trade.executed_entry ?? trade.planned_entry)}</p>
                                                    {trade.executed_entry && (
                                                        <p className="text-[11px] text-fg-muted">
                                                            Plan {formatPrice(trade.planned_entry)}
                                                        </p>
                                                    )}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-fg-secondary">
                                                    {formatPrice(trade.current_stop_loss)}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs text-fg-secondary">
                                                    {formatDecimal(trade.remaining_qty, 4)} / {formatDecimal(trade.lot_size, 4)}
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
                                                    <p
                                                        className={[
                                                            'text-[11px]',
                                                            roiNum >= 0 ? 'text-success-text' : 'text-danger-text',
                                                        ].join(' ')}
                                                    >
                                                        {formatSignedPct(trade.net_roi_pct)}
                                                    </p>
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-xs text-fg-muted">
                                                    {formatTimestamp(trade.created_at)}
                                                </td>
                                                <td className="px-3.5 py-3 text-right">
                                                    <div className="inline-flex items-center justify-end gap-1.5">
                                                        <Link
                                                            href={`/trades/${trade.id}`}
                                                            className="inline-flex h-8 items-center rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-2.5 text-xs font-medium text-fg-primary transition-colors hover:bg-elevated"
                                                        >
                                                            Inspect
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

                    {pagination.pages > 1 && (
                        <div className="mt-4 flex items-center justify-between border-t border-[rgba(255,255,255,0.06)] pt-4 text-xs text-fg-secondary">
                            <span className="tabular-metric">
                                Page {pagination.page} of {pagination.pages}
                            </span>
                            <div className="flex items-center gap-2">
                                <button
                                    type="button"
                                    disabled={pagination.page <= 1}
                                    onClick={() => handlePageChange(pagination.page - 1)}
                                    className="h-8 rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-3 font-medium text-fg-primary transition-colors hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-40"
                                >
                                    Previous
                                </button>
                                <button
                                    type="button"
                                    disabled={pagination.page >= pagination.pages}
                                    onClick={() => handlePageChange(pagination.page + 1)}
                                    className="h-8 rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-3 font-medium text-fg-primary transition-colors hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-40"
                                >
                                    Next
                                </button>
                            </div>
                        </div>
                    )}
                </section>
            </div>
        </AppShell>
    );
}
