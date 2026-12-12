import type { FormEvent } from 'react';
import { Head, Link, router, useForm } from '@inertiajs/react';
import {
    AlertTriangleIcon,
    CandlestickChartIcon,
    CheckCircleIcon,
    ExternalLinkIcon,
    ZapIcon,
} from '@/components/Icons';
import AppShell from '@/layouts/AppShell';
import {
    formatPrice,
    formatSignedPct,
    formatTimestamp,
    getSideBadgeClasses,
    getTradeStatusBadgeClasses,
} from '@/lib/tradingFormat';
import type { ExchangeAccountSummary, PaginationMeta, SignalDto } from '@/types';

interface SignalsPageProps {
    signals: SignalDto[];
    pagination: PaginationMeta;
    exchange_accounts: ExchangeAccountSummary[];
    filters: {
        validation_status: string | null;
    };
}

const VALIDATION_FILTERS = ['ALL', 'VALID', 'REJECTED'] as const;

export default function SignalsIndex({ signals, pagination, exchange_accounts, filters }: SignalsPageProps) {
    const defaultAccount =
        exchange_accounts.find((acc) => acc.is_default && acc.is_active) ??
        exchange_accounts.find((acc) => acc.is_active) ??
        null;

    const { data, setData, post, processing, errors, reset } = useForm({
        raw_text: '',
        exchange_account_id: defaultAccount?.id ?? '',
        channel_source: 'manual-web',
        create_trade: true,
    });

    const activeFilter = filters?.validation_status?.toUpperCase() ?? 'ALL';

    const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        post('/signals', {
            preserveScroll: true,
            onSuccess: () => {
                reset('raw_text');
            },
        });
    };

    const handleFilterChange = (status: string) => {
        router.get('/signals', status === 'ALL' ? {} : { validation_status: status }, {
            preserveState: true,
            preserveScroll: true,
        });
    };

    const handlePageChange = (nextPage: number) => {
        if (nextPage < 1 || nextPage > pagination.pages) return;
        router.get(
            '/signals',
            {
                ...(activeFilter !== 'ALL' ? { validation_status: activeFilter } : {}),
                page: nextPage,
            },
            { preserveState: true, preserveScroll: true },
        );
    };

    return (
        <AppShell title="Signals">
            <Head title="Signals" />

            <div className="space-y-6">
                {/* Signal Paste / Parse Form */}
                <section aria-labelledby="parse-signal-heading" className="nebula-card p-5 sm:p-6">
                    <div className="flex flex-wrap items-start justify-between gap-4">
                        <div className="flex items-center gap-3.5">
                            <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-accent-300 text-fg-inverse">
                                <ZapIcon className="h-5 w-5" strokeWidth={1.75} />
                            </span>
                            <div>
                                <h2
                                    id="parse-signal-heading"
                                    className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                                >
                                    Parse &amp; Validate Signal
                                </h2>
                                <p className="mt-0.5 text-xs text-fg-secondary">
                                    Paste raw Telegram/channel signal text to run FOMO guardrails, symbol resolution,
                                    and optional trade queuing.
                                </p>
                            </div>
                        </div>
                    </div>

                    <form onSubmit={handleSubmit} className="mt-5 space-y-4">
                        <div>
                            <label
                                htmlFor="signal-raw-text"
                                className="mb-1.5 block text-xs font-medium text-fg-secondary"
                            >
                                Raw Signal Text
                            </label>
                            <textarea
                                id="signal-raw-text"
                                rows={5}
                                value={data.raw_text}
                                onChange={(e) => setData('raw_text', e.target.value)}
                                placeholder={`LONG BTCUSDT 10x\nEntry: 94500 - 95000\nSL: 92800\nTP1: 96500\nTP2: 98000\nTP3: 100000`}
                                aria-invalid={Boolean(errors.raw_text)}
                                aria-describedby={errors.raw_text ? 'signal-raw-text-error' : undefined}
                                className="w-full rounded-[12px] border border-[rgba(255,255,255,0.09)] bg-input px-3.5 py-2.5 font-mono text-sm text-fg-primary placeholder:text-fg-muted focus:border-accent-400 focus:outline-none"
                                required
                            />
                            {errors.raw_text && (
                                <p id="signal-raw-text-error" className="mt-1.5 text-xs text-danger-text">
                                    {errors.raw_text}
                                </p>
                            )}
                        </div>

                        <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
                            <div>
                                <label
                                    htmlFor="signal-exchange-account"
                                    className="mb-1.5 block text-xs font-medium text-fg-secondary"
                                >
                                    Target Exchange Account
                                </label>
                                <select
                                    id="signal-exchange-account"
                                    value={data.exchange_account_id}
                                    onChange={(e) => setData('exchange_account_id', e.target.value)}
                                    className="h-10 w-full rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-input px-3 text-sm text-fg-primary focus:border-accent-400 focus:outline-none"
                                >
                                    <option value="">Default Active Account</option>
                                    {exchange_accounts.map((account) => (
                                        <option key={account.id} value={account.id}>
                                            {account.label} ({account.exchange_code.toUpperCase()}
                                            {account.is_testnet ? ' Testnet' : ''})
                                        </option>
                                    ))}
                                </select>
                            </div>

                            <div>
                                <label
                                    htmlFor="signal-channel-source"
                                    className="mb-1.5 block text-xs font-medium text-fg-secondary"
                                >
                                    Channel Source
                                </label>
                                <input
                                    id="signal-channel-source"
                                    type="text"
                                    maxLength={128}
                                    value={data.channel_source}
                                    onChange={(e) => setData('channel_source', e.target.value)}
                                    placeholder="manual-web"
                                    className="h-10 w-full rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-input px-3 text-sm text-fg-primary placeholder:text-fg-muted focus:border-accent-400 focus:outline-none"
                                />
                            </div>

                            <div className="flex items-end pb-1">
                                <label
                                    htmlFor="signal-create-trade"
                                    className="flex cursor-pointer items-center gap-2.5 rounded-[10px] border border-[rgba(255,255,255,0.08)] bg-surface-alt/70 px-3.5 py-2 text-sm text-fg-primary"
                                >
                                    <input
                                        id="signal-create-trade"
                                        type="checkbox"
                                        checked={data.create_trade}
                                        onChange={(e) => setData('create_trade', e.target.checked)}
                                        className="h-4 w-4 rounded border-[rgba(255,255,255,0.2)] bg-input accent-accent-500"
                                    />
                                    <span>Queue trade for approval if valid</span>
                                </label>
                            </div>
                        </div>

                        <div className="flex items-center justify-end gap-3 pt-1">
                            <button
                                type="submit"
                                disabled={processing || data.raw_text.trim().length === 0}
                                className="btn-nebula-primary inline-flex h-10 items-center justify-center gap-2 rounded-[10px] px-5 text-sm font-medium disabled:cursor-not-allowed disabled:opacity-45"
                            >
                                <ZapIcon className="h-4 w-4" />
                                <span>{processing ? 'Parsing Signal...' : 'Parse Signal'}</span>
                            </button>
                        </div>
                    </form>
                </section>

                {/* Signal History Table */}
                <section aria-labelledby="signal-history-heading" className="obsidian-card p-5 sm:p-6">
                    <div className="flex flex-wrap items-center justify-between gap-4">
                        <div>
                            <h2
                                id="signal-history-heading"
                                className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                            >
                                Signal History
                            </h2>
                            <p className="mt-0.5 text-xs text-fg-muted">
                                {pagination.total} total parsed {pagination.total === 1 ? 'signal' : 'signals'}
                            </p>
                        </div>

                        <div
                            role="tablist"
                            aria-label="Filter signals by validation status"
                            className="flex items-center gap-1.5 rounded-[10px] border border-[rgba(255,255,255,0.08)] bg-surface-alt p-1"
                        >
                            {VALIDATION_FILTERS.map((status) => {
                                const selected = activeFilter === status;
                                return (
                                    <button
                                        key={status}
                                        type="button"
                                        role="tab"
                                        aria-selected={selected}
                                        onClick={() => handleFilterChange(status)}
                                        className={[
                                            'h-8 rounded-[8px] px-3 text-xs font-medium transition-colors',
                                            selected
                                                ? 'bg-accent-600 text-white'
                                                : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                                        ].join(' ')}
                                    >
                                        {status}
                                    </button>
                                );
                            })}
                        </div>
                    </div>

                    {signals.length === 0 ? (
                        <div className="mt-5 rounded-[12px] border border-dashed border-[rgba(255,255,255,0.09)] bg-surface-alt/40 px-6 py-10 text-center">
                            <p className="text-sm font-medium text-fg-primary">No signals found</p>
                            <p className="mt-1 text-xs text-fg-muted">
                                Paste a signal above or switch the validation filter.
                            </p>
                        </div>
                    ) : (
                        <div className="mt-4 overflow-x-auto">
                            <table className="w-full min-w-[920px] border-collapse text-left text-sm">
                                <thead>
                                    <tr className="border-b border-[rgba(255,255,255,0.08)] bg-surface-alt/80 text-xs font-medium text-fg-muted">
                                        <th className="rounded-l-[8px] px-3.5 py-2.5">Symbol &amp; Source</th>
                                        <th className="px-3.5 py-2.5">Side / Lev</th>
                                        <th className="px-3.5 py-2.5 text-right">Entry / SL</th>
                                        <th className="px-3.5 py-2.5 text-right">Live / Dev</th>
                                        <th className="px-3.5 py-2.5">Take Profits</th>
                                        <th className="px-3.5 py-2.5">Validation</th>
                                        <th className="px-3.5 py-2.5">Parsed At</th>
                                        <th className="rounded-r-[8px] px-3.5 py-2.5 text-right">Links</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                    {signals.map((signal) => {
                                        const displaySymbol = signal.symbol ?? signal.raw_symbol;
                                        const isValid = signal.validation_status.toUpperCase() === 'VALID';
                                        return (
                                            <tr
                                                key={signal.id}
                                                className="align-top transition-colors hover:bg-white/[0.025]"
                                            >
                                                <td className="px-3.5 py-3">
                                                    <p className="font-semibold text-fg-primary">{displaySymbol}</p>
                                                    <p className="mt-0.5 font-mono text-[11px] uppercase text-fg-muted">
                                                        {signal.exchange_code}
                                                        {signal.channel_source ? ` · ${signal.channel_source}` : ''}
                                                    </p>
                                                </td>
                                                <td className="px-3.5 py-3">
                                                    <div className="flex items-center gap-1.5">
                                                        <span
                                                            className={[
                                                                'inline-flex h-5 items-center rounded-full border px-2 text-[11px] font-medium',
                                                                getSideBadgeClasses(signal.side),
                                                            ].join(' ')}
                                                        >
                                                            {signal.side}
                                                        </span>
                                                        <span className="tabular-metric text-xs font-medium text-fg-secondary">
                                                            {signal.leverage}x
                                                        </span>
                                                    </div>
                                                    <p className="mt-1 text-[11px] text-fg-muted">
                                                        {signal.proposed_order_type} · {signal.confidence_score}% conf
                                                    </p>
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs">
                                                    <p className="text-fg-primary">
                                                        {signal.entry_min && signal.entry_max
                                                            ? `${formatPrice(signal.entry_min)} - ${formatPrice(signal.entry_max)}`
                                                            : formatPrice(signal.entry_target)}
                                                    </p>
                                                    <p className="mt-0.5 text-danger-text">
                                                        SL {formatPrice(signal.stop_loss)}
                                                    </p>
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-right font-mono text-xs">
                                                    <p className="text-fg-secondary">
                                                        {formatPrice(signal.live_price_at_parse)}
                                                    </p>
                                                    <p className="mt-0.5 text-fg-muted">
                                                        {signal.price_deviation_pct !== null
                                                            ? formatSignedPct(signal.price_deviation_pct)
                                                            : '—'}
                                                    </p>
                                                </td>
                                                <td className="px-3.5 py-3">
                                                    <div className="flex max-w-[220px] flex-wrap gap-1">
                                                        {signal.targets.map((tp) => (
                                                            <span
                                                                key={tp.id}
                                                                className="tabular-metric rounded-[6px] border border-[rgba(255,255,255,0.08)] bg-surface-alt px-1.5 py-0.5 font-mono text-[11px] text-fg-secondary"
                                                            >
                                                                TP{tp.target_index}: {formatPrice(tp.target_price)}
                                                            </span>
                                                        ))}
                                                    </div>
                                                </td>
                                                <td className="px-3.5 py-3">
                                                    <span
                                                        className={[
                                                            'inline-flex h-6 items-center gap-1 rounded-full border px-2.5 text-xs font-medium',
                                                            getTradeStatusBadgeClasses(signal.validation_status),
                                                        ].join(' ')}
                                                    >
                                                        {isValid ? (
                                                            <CheckCircleIcon className="h-3.5 w-3.5" />
                                                        ) : (
                                                            <AlertTriangleIcon className="h-3.5 w-3.5" />
                                                        )}
                                                        <span>{signal.validation_status}</span>
                                                    </span>
                                                    {signal.rejection_reason && (
                                                        <p className="mt-1 max-w-[220px] text-xs leading-snug text-danger-text">
                                                            {signal.rejection_reason}
                                                        </p>
                                                    )}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-xs text-fg-muted">
                                                    {formatTimestamp(signal.created_at)}
                                                </td>
                                                <td className="px-3.5 py-3 text-right">
                                                    <div className="inline-flex items-center justify-end gap-1.5">
                                                        {signal.trade_id && (
                                                            <Link
                                                                href={`/trades/${signal.trade_id}`}
                                                                className="inline-flex h-8 items-center gap-1 rounded-[8px] border border-[rgba(167,139,250,0.34)] bg-accent-600/20 px-2.5 text-xs font-medium text-accent-200 transition-colors hover:bg-accent-600/30"
                                                            >
                                                                <span>Trade</span>
                                                                <ExternalLinkIcon className="h-3 w-3" />
                                                            </Link>
                                                        )}
                                                        {signal.symbol && (
                                                            <Link
                                                                href={`/chart?symbol=${encodeURIComponent(signal.symbol)}`}
                                                                aria-label={`Open ${signal.symbol} in chart`}
                                                                className="inline-flex h-8 w-8 items-center justify-center rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface-alt text-fg-secondary transition-colors hover:bg-elevated hover:text-fg-primary"
                                                            >
                                                                <CandlestickChartIcon className="h-3.5 w-3.5" />
                                                            </Link>
                                                        )}
                                                    </div>
                                                </td>
                                            </tr>
                                        );
                                    })}
                                </tbody>
                            </table>
                        </div>
                    )}

                    {/* Pagination */}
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
