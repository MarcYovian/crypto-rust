import { Head, Link, router } from '@inertiajs/react';
import { AlertTriangleIcon, CandlestickChartIcon, CheckCircleIcon, DatabaseIcon } from '@/components/Icons';
import AppShell from '@/layouts/AppShell';
import { formatDecimal, formatPrice, formatTimestamp, getTradeStatusBadgeClasses } from '@/lib/tradingFormat';
import type { FundingRateDto, InstrumentItem, MarketDataIssueDto, OpenInterestDto } from '@/types';

interface MarketDataPageProps {
    instruments: InstrumentItem[];
    funding_rates: FundingRateDto[];
    open_interest: OpenInterestDto[];
    issues: MarketDataIssueDto[];
    filters: {
        instrument_id: number | null;
        symbol: string | null;
    };
}

export default function MarketDataIndex({
    instruments,
    funding_rates,
    open_interest,
    issues,
    filters,
}: MarketDataPageProps) {
    const selectedInstrument =
        instruments.find((inst) => inst.id === filters?.instrument_id) ??
        (filters?.symbol
            ? instruments.find((inst) => inst.ticker.toUpperCase() === filters.symbol?.toUpperCase())
            : undefined);

    const chartHref = selectedInstrument
        ? `/chart?symbol=${encodeURIComponent(selectedInstrument.ticker)}`
        : filters?.symbol
          ? `/chart?symbol=${encodeURIComponent(filters.symbol)}`
          : '/chart';

    const handleInstrumentChange = (instrumentIdRaw: string) => {
        if (!instrumentIdRaw) {
            router.get('/market-data', {}, { preserveState: true, preserveScroll: true });
            return;
        }
        const idNum = Number(instrumentIdRaw);
        const inst = instruments.find((item) => item.id === idNum);
        router.get('/market-data', inst ? { instrument_id: inst.id, symbol: inst.ticker } : { instrument_id: idNum }, {
            preserveState: true,
            preserveScroll: true,
        });
    };

    return (
        <AppShell
            title="Market Data"
            headerActions={
                <Link
                    href={chartHref}
                    className="btn-nebula-primary inline-flex h-9 items-center gap-2 rounded-[10px] px-3.5 text-xs font-medium"
                >
                    <CandlestickChartIcon className="h-3.5 w-3.5" />
                    <span>Open in /chart</span>
                </Link>
            }
        >
            <Head title="Market Data" />

            <div className="space-y-6">
                {/* Instrument Filter Bar */}
                <section aria-label="Market Data Filter" className="nebula-card p-5">
                    <div className="flex flex-wrap items-end justify-between gap-4">
                        <div className="flex items-center gap-3.5">
                            <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-accent-300 text-fg-inverse">
                                <DatabaseIcon className="h-5 w-5" strokeWidth={1.75} />
                            </span>
                            <div>
                                <h2 className="text-base font-semibold tracking-[-0.015em] text-fg-primary">
                                    Derivatives Telemetry &amp; Data Quality
                                </h2>
                                <p className="mt-0.5 text-xs text-fg-secondary">
                                    Inspect funding rates, open interest snapshots, and gap-detection audit logs.
                                </p>
                            </div>
                        </div>

                        <div className="flex flex-wrap items-end gap-3">
                            <div className="min-w-[240px]">
                                <label
                                    htmlFor="market-data-instrument"
                                    className="mb-1.5 block text-xs font-medium text-fg-secondary"
                                >
                                    Filter by Instrument
                                </label>
                                <select
                                    id="market-data-instrument"
                                    value={selectedInstrument ? String(selectedInstrument.id) : ''}
                                    onChange={(e) => handleInstrumentChange(e.target.value)}
                                    className="h-10 w-full rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-input px-3 text-sm text-fg-primary focus:border-accent-400 focus:outline-none"
                                >
                                    <option value="">All Instruments ({instruments.length})</option>
                                    {instruments.map((inst) => (
                                        <option key={inst.id} value={String(inst.id)}>
                                            {inst.ticker} ({inst.exchange_code.toUpperCase()})
                                        </option>
                                    ))}
                                </select>
                            </div>

                            <Link
                                href={chartHref}
                                className="inline-flex h-10 items-center gap-2 rounded-[10px] border border-[rgba(255,255,255,0.12)] bg-surface-alt px-4 text-xs font-medium text-fg-primary transition-colors hover:bg-elevated"
                            >
                                <CandlestickChartIcon className="h-4 w-4 text-accent-300" />
                                <span>{selectedInstrument ? `Chart ${selectedInstrument.ticker}` : 'Open /chart'}</span>
                            </Link>
                        </div>
                    </div>
                </section>

                {/* Funding Rates & Open Interest Grid */}
                <div className="grid grid-cols-1 gap-6 xl:grid-cols-2">
                    {/* Funding Rates Table */}
                    <section aria-labelledby="funding-rates-heading" className="obsidian-card p-5 sm:p-6">
                        <div className="flex items-center justify-between gap-2">
                            <div>
                                <h2
                                    id="funding-rates-heading"
                                    className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                                >
                                    Funding Rates
                                </h2>
                                <p className="mt-0.5 text-xs text-fg-muted">
                                    Recent 8h perpetual funding snapshots ({funding_rates.length} rows)
                                </p>
                            </div>
                        </div>

                        {funding_rates.length === 0 ? (
                            <div className="mt-4 rounded-[12px] border border-dashed border-[rgba(255,255,255,0.09)] bg-surface-alt/40 px-4 py-8 text-center text-xs text-fg-muted">
                                No funding rate snapshots recorded for the current filter.
                            </div>
                        ) : (
                            <div className="mt-4 max-h-[420px] overflow-auto">
                                <table className="w-full border-collapse text-left text-sm">
                                    <thead className="sticky top-0 bg-surface-alt">
                                        <tr className="border-b border-[rgba(255,255,255,0.08)] text-xs font-medium text-fg-muted">
                                            <th className="px-3 py-2.5">Ticker</th>
                                            <th className="px-3 py-2.5 text-right">Funding Rate</th>
                                            <th className="px-3 py-2.5 text-right">Mark Price</th>
                                            <th className="px-3 py-2.5 text-right">Funding Time</th>
                                        </tr>
                                    </thead>
                                    <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                        {funding_rates.map((row) => {
                                            const ratePct = (Number(row.funding_rate) || 0) * 100;
                                            return (
                                                <tr
                                                    key={`${row.instrument_id}-${row.funding_time_ms}`}
                                                    className="transition-colors hover:bg-white/[0.025]"
                                                >
                                                    <td className="px-3 py-2.5">
                                                        <Link
                                                            href={`/chart?symbol=${encodeURIComponent(row.ticker)}`}
                                                            className="font-semibold text-fg-primary hover:text-accent-300"
                                                        >
                                                            {row.ticker}
                                                        </Link>
                                                    </td>
                                                    <td
                                                        className={[
                                                            'tabular-metric px-3 py-2.5 text-right font-mono text-xs font-medium',
                                                            ratePct >= 0 ? 'text-success-text' : 'text-danger-text',
                                                        ].join(' ')}
                                                    >
                                                        {ratePct >= 0 ? '+' : ''}
                                                        {ratePct.toFixed(4)}%
                                                    </td>
                                                    <td className="tabular-metric px-3 py-2.5 text-right font-mono text-xs text-fg-primary">
                                                        {formatPrice(row.mark_price)}
                                                    </td>
                                                    <td className="tabular-metric px-3 py-2.5 text-right text-xs text-fg-muted">
                                                        {formatTimestamp(row.funding_time_ms)}
                                                    </td>
                                                </tr>
                                            );
                                        })}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </section>

                    {/* Open Interest Table */}
                    <section aria-labelledby="open-interest-heading" className="obsidian-card p-5 sm:p-6">
                        <div className="flex items-center justify-between gap-2">
                            <div>
                                <h2
                                    id="open-interest-heading"
                                    className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                                >
                                    Open Interest
                                </h2>
                                <p className="mt-0.5 text-xs text-fg-muted">
                                    Aggregated open interest contracts &amp; notional value ({open_interest.length}{' '}
                                    rows)
                                </p>
                            </div>
                        </div>

                        {open_interest.length === 0 ? (
                            <div className="mt-4 rounded-[12px] border border-dashed border-[rgba(255,255,255,0.09)] bg-surface-alt/40 px-4 py-8 text-center text-xs text-fg-muted">
                                No open interest snapshots recorded for the current filter.
                            </div>
                        ) : (
                            <div className="mt-4 max-h-[420px] overflow-auto">
                                <table className="w-full border-collapse text-left text-sm">
                                    <thead className="sticky top-0 bg-surface-alt">
                                        <tr className="border-b border-[rgba(255,255,255,0.08)] text-xs font-medium text-fg-muted">
                                            <th className="px-3 py-2.5">Ticker</th>
                                            <th className="px-3 py-2.5 text-right">OI (Contracts)</th>
                                            <th className="px-3 py-2.5 text-right">OI Value (USDT)</th>
                                            <th className="px-3 py-2.5 text-right">Sampled At</th>
                                        </tr>
                                    </thead>
                                    <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                        {open_interest.map((row) => (
                                            <tr
                                                key={`${row.instrument_id}-${row.sampled_at_ms}`}
                                                className="transition-colors hover:bg-white/[0.025]"
                                            >
                                                <td className="px-3 py-2.5">
                                                    <Link
                                                        href={`/chart?symbol=${encodeURIComponent(row.ticker)}`}
                                                        className="font-semibold text-fg-primary hover:text-accent-300"
                                                    >
                                                        {row.ticker}
                                                    </Link>
                                                </td>
                                                <td className="tabular-metric px-3 py-2.5 text-right font-mono text-xs text-fg-primary">
                                                    {formatDecimal(row.sum_open_interest, 2)}
                                                </td>
                                                <td className="tabular-metric px-3 py-2.5 text-right font-mono text-xs text-fg-secondary">
                                                    ${formatDecimal(row.sum_open_interest_val, 0)}
                                                </td>
                                                <td className="tabular-metric px-3 py-2.5 text-right text-xs text-fg-muted">
                                                    {formatTimestamp(row.sampled_at_ms)}
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </section>
                </div>

                {/* Market Data Issues Quality Log */}
                <section aria-labelledby="market-issues-heading" className="obsidian-card p-5 sm:p-6">
                    <div>
                        <h2
                            id="market-issues-heading"
                            className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                        >
                            Market Data Quality Log
                        </h2>
                        <p className="mt-0.5 text-xs text-fg-muted">
                            Detected OHLCV gaps, stale feeds, and automated backfill resolutions ({issues.length}{' '}
                            {issues.length === 1 ? 'entry' : 'entries'})
                        </p>
                    </div>

                    {issues.length === 0 ? (
                        <div className="mt-4 flex items-center gap-2.5 rounded-[12px] border border-[rgba(34,229,139,0.22)] bg-[rgba(34,229,139,0.07)] px-4 py-3 text-xs text-success-text">
                            <CheckCircleIcon className="h-4 w-4 shrink-0" />
                            <span>No market data quality issues detected for the selected filter.</span>
                        </div>
                    ) : (
                        <div className="mt-4 overflow-x-auto">
                            <table className="w-full min-w-[820px] border-collapse text-left text-sm">
                                <thead>
                                    <tr className="border-b border-[rgba(255,255,255,0.08)] bg-surface-alt/80 text-xs font-medium text-fg-muted">
                                        <th className="rounded-l-[8px] px-3.5 py-2.5">Ticker / TF</th>
                                        <th className="px-3.5 py-2.5">Issue Type</th>
                                        <th className="px-3.5 py-2.5">Detail</th>
                                        <th className="px-3.5 py-2.5">Window</th>
                                        <th className="px-3.5 py-2.5">Detected</th>
                                        <th className="rounded-r-[8px] px-3.5 py-2.5 text-right">Status</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-[rgba(255,255,255,0.06)]">
                                    {issues.map((issue) => {
                                        const isResolved = issue.resolved_at_ms !== null;
                                        return (
                                            <tr key={issue.id} className="transition-colors hover:bg-white/[0.025]">
                                                <td className="px-3.5 py-3">
                                                    <Link
                                                        href={`/chart?symbol=${encodeURIComponent(issue.ticker)}`}
                                                        className="font-semibold text-fg-primary hover:text-accent-300"
                                                    >
                                                        {issue.ticker}
                                                    </Link>
                                                    <span className="ml-2 rounded-[6px] border border-[rgba(255,255,255,0.08)] bg-surface-alt px-1.5 py-0.5 font-mono text-[11px] text-fg-secondary">
                                                        {issue.tf}
                                                    </span>
                                                </td>
                                                <td className="px-3.5 py-3 font-mono text-xs text-fg-primary">
                                                    {issue.issue_type}
                                                </td>
                                                <td className="max-w-[280px] truncate px-3.5 py-3 text-xs text-fg-secondary">
                                                    {issue.detail ?? '—'}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-xs text-fg-muted">
                                                    {issue.start_time_ms ? formatTimestamp(issue.start_time_ms) : '—'}
                                                    {issue.end_time_ms
                                                        ? ` -> ${formatTimestamp(issue.end_time_ms)}`
                                                        : ''}
                                                </td>
                                                <td className="tabular-metric px-3.5 py-3 text-xs text-fg-muted">
                                                    {formatTimestamp(issue.detected_at_ms)}
                                                </td>
                                                <td className="px-3.5 py-3 text-right">
                                                    <span
                                                        className={[
                                                            'inline-flex h-6 items-center gap-1 rounded-full border px-2.5 text-xs font-medium',
                                                            getTradeStatusBadgeClasses(
                                                                isResolved ? 'RESOLVED' : 'PENDING',
                                                            ),
                                                        ].join(' ')}
                                                    >
                                                        {isResolved ? (
                                                            <CheckCircleIcon className="h-3.5 w-3.5" />
                                                        ) : (
                                                            <AlertTriangleIcon className="h-3.5 w-3.5" />
                                                        )}
                                                        <span>{isResolved ? 'Resolved' : 'Open'}</span>
                                                    </span>
                                                </td>
                                            </tr>
                                        );
                                    })}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>
            </div>
        </AppShell>
    );
}
