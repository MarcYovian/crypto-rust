import { useEffect, useState } from 'react';
import { formatCompactVolume } from '@/lib/chart/transforms';
import type { InstrumentDto, InstrumentStatsDto, TickerSnapshotDto } from '@/types';

function formatPrice(raw: string | number | null | undefined, priceScale = 2): string {
    if (raw === null || raw === undefined) return '-';
    const num = Number(raw);
    if (!Number.isFinite(num)) return '-';
    const decimals = Math.min(Math.max(priceScale, 0), 8);
    return num.toLocaleString('en-US', {
        minimumFractionDigits: decimals,
        maximumFractionDigits: decimals,
    });
}

function formatFundingRate(raw: string | null | undefined): { text: string; tone: 'pos' | 'neg' | 'neutral' } {
    if (raw === null || raw === undefined) return { text: '-', tone: 'neutral' };
    const num = Number(raw);
    if (!Number.isFinite(num)) return { text: '-', tone: 'neutral' };
    const pct = num * 100;
    const sign = pct > 0 ? '+' : '';
    return {
        text: `${sign}${pct.toFixed(4)}%`,
        tone: pct > 0 ? 'pos' : pct < 0 ? 'neg' : 'neutral',
    };
}

function formatFundingCountdown(nextFundingTime: number | null | undefined, nowMs: number): string {
    if (!nextFundingTime || !Number.isFinite(nextFundingTime)) return '--:--:--';
    const targetMs = nextFundingTime > 1_000_000_000_000 ? nextFundingTime : nextFundingTime * 1000;
    const diffSec = Math.max(0, Math.floor((targetMs - nowMs) / 1000));
    const hours = Math.floor(diffSec / 3600);
    const minutes = Math.floor((diffSec % 3600) / 60);
    const seconds = diffSec % 60;
    return `${String(hours).padStart(2, '0')}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
}

function computePositionPct(current: number, low: number, high: number): number {
    if (!Number.isFinite(current) || !Number.isFinite(low) || !Number.isFinite(high)) return 50;
    const span = high - low;
    if (span <= 0) return 50;
    return Math.min(100, Math.max(0, ((current - low) / span) * 100));
}

export interface SymbolDetailsCardProps {
    instrument: InstrumentDto | null;
    stats: InstrumentStatsDto | null;
    liveTicker: TickerSnapshotDto | null;
    loading?: boolean;
}

export default function SymbolDetailsCard({ instrument, stats, liveTicker, loading = false }: SymbolDetailsCardProps) {
    const [nowMs, setNowMs] = useState<number>(() => Date.now());

    const ticker = liveTicker ?? stats?.ticker_snapshot ?? null;
    const nextFundingTime = ticker?.next_funding_time ?? null;

    useEffect(() => {
        if (!nextFundingTime) return;
        setNowMs(Date.now());
        const id = window.setInterval(() => {
            setNowMs(Date.now());
        }, 1000);
        return () => window.clearInterval(id);
    }, [nextFundingTime]);

    if (!instrument) {
        return (
            <section className="border-t border-white/[0.06] bg-surface p-3">
                <p className="text-xs text-fg-muted">Select an instrument to view market stats.</p>
            </section>
        );
    }

    const scale = instrument.price_scale;
    const lastPrice = ticker ? Number(ticker.last_price) : NaN;
    const priceChange = ticker ? Number(ticker.price_change) : NaN;
    const priceChangePct = ticker ? Number(ticker.price_change_pct) : NaN;
    const isPositive = Number.isFinite(priceChangePct) && priceChangePct > 0;
    const isNegative = Number.isFinite(priceChangePct) && priceChangePct < 0;

    const high24h = ticker ? Number(ticker.high_24h) : NaN;
    const low24h = ticker ? Number(ticker.low_24h) : NaN;
    const dayPosPct = computePositionPct(lastPrice, low24h, high24h);

    const high52w = stats?.high_52w !== null && stats?.high_52w !== undefined ? Number(stats.high_52w) : NaN;
    const low52w = stats?.low_52w !== null && stats?.low_52w !== undefined ? Number(stats.low_52w) : NaN;
    const has52w = Number.isFinite(high52w) && Number.isFinite(low52w) && high52w > 0;
    const week52PosPct = computePositionPct(lastPrice, low52w, high52w);

    const vol24h = ticker ? Number(ticker.volume_24h) : NaN;
    const avgVol30d =
        stats?.avg_volume_30d !== null && stats?.avg_volume_30d !== undefined ? Number(stats.avg_volume_30d) : NaN;
    const maxVol = Math.max(Number.isFinite(vol24h) ? vol24h : 0, Number.isFinite(avgVol30d) ? avgVol30d : 0, 1);
    const vol24hRatio = Number.isFinite(vol24h) ? Math.min(100, Math.round((vol24h / maxVol) * 100)) : 0;
    const avgVolRatio = Number.isFinite(avgVol30d) ? Math.min(100, Math.round((avgVol30d / maxVol) * 100)) : 0;

    const funding = formatFundingRate(ticker?.funding_rate);

    return (
        <section className="shrink-0 border-t border-white/[0.06] bg-surface p-3">
            {/* Symbol Header & Venue Badge */}
            <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                        <h2 className="truncate text-sm font-semibold tracking-tight text-fg-primary">
                            {instrument.ticker}
                        </h2>
                        <span className="rounded bg-accent-500/15 px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wider text-accent-300 ring-1 ring-accent-400/25">
                            {instrument.base_currency}/{instrument.quote_currency}
                        </span>
                    </div>
                    <p className="truncate text-[11px] text-fg-muted">{instrument.name}</p>
                </div>
            </div>

            <div className="mt-1.5 inline-flex items-center gap-1.5 rounded-md border border-white/[0.06] bg-surface-alt px-2 py-0.5 text-[10px] font-medium tracking-wide text-fg-secondary">
                <span className="h-1.5 w-1.5 rounded-full bg-success" aria-hidden="true" />
                <span>BINANCE FUTURES · Perpetual 24/7</span>
            </div>

            {/* Large Live Price & Delta */}
            <div className="mt-2.5 flex items-baseline justify-between gap-2">
                <span className="font-mono text-xl font-bold tracking-tight tabular-nums text-fg-primary">
                    {loading && !ticker ? (
                        <span className="inline-block h-6 w-28 animate-pulse rounded bg-white/[0.06]" />
                    ) : (
                        formatPrice(ticker?.last_price, scale)
                    )}
                </span>
                {ticker && (
                    <span
                        className={[
                            'font-mono text-xs font-semibold tabular-nums',
                            isPositive ? 'text-[#22E58B]' : isNegative ? 'text-[#F43F5E]' : 'text-fg-secondary',
                        ].join(' ')}
                    >
                        {Number.isFinite(priceChange)
                            ? `${priceChange > 0 ? '+' : ''}${formatPrice(priceChange, scale)}`
                            : '-'}{' '}
                        (
                        {Number.isFinite(priceChangePct)
                            ? `${priceChangePct > 0 ? '+' : ''}${priceChangePct.toFixed(2)}%`
                            : '-'}
                        )
                    </span>
                )}
            </div>

            {/* 24h Volume vs Avg 30D */}
            <div className="mt-3 space-y-1.5 border-t border-white/[0.06] pt-2.5">
                <div className="flex items-center justify-between text-[10px]">
                    <span className="font-medium uppercase tracking-wider text-fg-muted">24h Vol vs Avg 30D</span>
                    <span className="font-mono tabular-nums text-fg-secondary">
                        {Number.isFinite(vol24h) ? formatCompactVolume(vol24h) : '-'} /{' '}
                        {Number.isFinite(avgVol30d) ? formatCompactVolume(avgVol30d) : '-'}
                    </span>
                </div>
                <div className="space-y-1">
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.06]">
                        <div
                            className="h-full rounded-full bg-accent-500 transition-all duration-300"
                            style={{ width: `${vol24hRatio}%` }}
                        />
                    </div>
                    <div className="h-1 w-full overflow-hidden rounded-full bg-white/[0.04]">
                        <div
                            className="h-full rounded-full bg-fg-muted/60 transition-all duration-300"
                            style={{ width: `${avgVolRatio}%` }}
                        />
                    </div>
                </div>
            </div>

            {/* Day's Range (24h Low - 24h High) */}
            <div className="mt-3 space-y-1">
                <div className="flex items-center justify-between text-[10px]">
                    <span className="font-medium uppercase tracking-wider text-fg-muted">Day&apos;s Range</span>
                </div>
                <div className="relative h-1.5 w-full rounded-full bg-white/[0.08]">
                    <div
                        className="absolute inset-y-0 left-0 rounded-full bg-gradient-to-r from-[#f43f5e]/70 via-accent-400/80 to-[#22e58b]/80"
                        style={{ width: '100%', opacity: 0.45 }}
                    />
                    {Number.isFinite(lastPrice) && Number.isFinite(low24h) && Number.isFinite(high24h) && (
                        <span
                            className="absolute top-1/2 h-2.5 w-2.5 -translate-x-1/2 -translate-y-1/2 rounded-full border border-white bg-accent-400 shadow-[0_0_8px_rgba(155,130,255,0.85)] transition-all duration-200"
                            style={{ left: `${dayPosPct}%` }}
                        />
                    )}
                </div>
                <div className="flex items-center justify-between font-mono text-[10px] tabular-nums text-fg-secondary">
                    <span>{formatPrice(ticker?.low_24h, scale)}</span>
                    <span>{formatPrice(ticker?.high_24h, scale)}</span>
                </div>
            </div>

            {/* 52-Week Range (52w Low - 52w High) */}
            <div className="mt-2.5 space-y-1">
                <div className="flex items-center justify-between text-[10px]">
                    <span className="font-medium uppercase tracking-wider text-fg-muted">52-Week Range</span>
                </div>
                <div className="relative h-1.5 w-full rounded-full bg-white/[0.08]">
                    <div className="absolute inset-y-0 left-0 rounded-full bg-white/[0.14]" style={{ width: '100%' }} />
                    {has52w && Number.isFinite(lastPrice) && (
                        <span
                            className="absolute top-1/2 h-2.5 w-2.5 -translate-x-1/2 -translate-y-1/2 rounded-full border border-white bg-accent-300 shadow-[0_0_8px_rgba(184,169,255,0.8)] transition-all duration-200"
                            style={{ left: `${week52PosPct}%` }}
                        />
                    )}
                </div>
                <div className="flex items-center justify-between font-mono text-[10px] tabular-nums text-fg-secondary">
                    <span>{has52w ? formatPrice(stats?.low_52w, scale) : '-'}</span>
                    <span>{has52w ? formatPrice(stats?.high_52w, scale) : '-'}</span>
                </div>
            </div>

            {/* Crypto Futures Strip */}
            <div className="mt-3 grid grid-cols-3 gap-1.5 rounded-lg border border-white/[0.06] bg-surface-alt/80 p-2">
                <div className="min-w-0">
                    <p className="truncate text-[9px] font-semibold uppercase tracking-wider text-fg-muted">
                        Mark Price
                    </p>
                    <p className="mt-0.5 truncate font-mono text-[11px] font-semibold tabular-nums text-fg-primary">
                        {formatPrice(ticker?.mark_price, scale)}
                    </p>
                </div>
                <div className="min-w-0">
                    <p className="truncate text-[9px] font-semibold uppercase tracking-wider text-fg-muted">Funding</p>
                    <p
                        className={[
                            'mt-0.5 truncate font-mono text-[11px] font-semibold tabular-nums',
                            funding.tone === 'pos'
                                ? 'text-[#22E58B]'
                                : funding.tone === 'neg'
                                  ? 'text-[#F43F5E]'
                                  : 'text-fg-secondary',
                        ].join(' ')}
                    >
                        {funding.text}
                    </p>
                </div>
                <div className="min-w-0 text-right">
                    <p className="truncate text-[9px] font-semibold uppercase tracking-wider text-fg-muted">
                        Next Funding
                    </p>
                    <p className="mt-0.5 truncate font-mono text-[11px] font-semibold tabular-nums text-fg-primary">
                        {formatFundingCountdown(nextFundingTime, nowMs)}
                    </p>
                </div>
            </div>
        </section>
    );
}
