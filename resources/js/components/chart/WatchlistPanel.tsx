import { useEffect, useRef, useState } from 'react';
import { CheckIcon, ChevronDownIcon, CloseIcon, PlusIcon, TrashIcon } from '@/components/Icons';
import type { InstrumentDto, TickerSnapshotDto, WatchlistColor, WatchlistDto } from '@/types';

const WATCHLIST_COLORS: ReadonlyArray<{ value: WatchlistColor; dotClass: string; label: string }> = [
    { value: 'violet', dotClass: 'bg-[#9b82ff]', label: 'Violet' },
    { value: 'emerald', dotClass: 'bg-[#22e58b]', label: 'Emerald' },
    { value: 'rose', dotClass: 'bg-[#f43f5e]', label: 'Rose' },
    { value: 'amber', dotClass: 'bg-[#facc15]', label: 'Amber' },
    { value: 'sky', dotClass: 'bg-[#38bdf8]', label: 'Sky' },
];

function getColorDotClass(color: string | undefined): string {
    return WATCHLIST_COLORS.find((c) => c.value === color)?.dotClass ?? 'bg-[#9b82ff]';
}

function formatPrice(raw: string | number | undefined, priceScale = 2): string {
    if (raw === undefined || raw === null) return '-';
    const num = Number(raw);
    if (!Number.isFinite(num)) return '-';
    const decimals = Math.min(Math.max(priceScale, 0), 8);
    return num.toLocaleString('en-US', {
        minimumFractionDigits: decimals,
        maximumFractionDigits: decimals,
    });
}

function formatSignedChange(raw: string | number | undefined, priceScale = 2): string {
    if (raw === undefined || raw === null) return '-';
    const num = Number(raw);
    if (!Number.isFinite(num)) return '-';
    const decimals = Math.min(Math.max(priceScale, 0), 8);
    const sign = num > 0 ? '+' : '';
    return `${sign}${num.toLocaleString('en-US', {
        minimumFractionDigits: decimals,
        maximumFractionDigits: decimals,
    })}`;
}

function formatPct(raw: string | number | undefined): string {
    if (raw === undefined || raw === null) return '-';
    const num = Number(raw);
    if (!Number.isFinite(num)) return '-';
    const sign = num > 0 ? '+' : '';
    return `${sign}${num.toFixed(2)}%`;
}

export interface WatchlistPanelProps {
    watchlists: WatchlistDto[];
    activeWatchlist: WatchlistDto | null;
    selectedInstrumentId: number | null;
    tickerMap: Record<string, TickerSnapshotDto>;
    loading?: boolean;
    onSelectWatchlist: (id: string) => void;
    onCreateWatchlist: (name: string, color: WatchlistColor) => Promise<void>;
    onDeleteWatchlist: (id: string) => Promise<void>;
    onOpenAddSymbol: () => void;
    onSelectInstrument: (instrument: InstrumentDto) => void;
    onRemoveItem: (watchlistId: string, instrumentId: number) => void;
}

export default function WatchlistPanel({
    watchlists,
    activeWatchlist,
    selectedInstrumentId,
    tickerMap,
    loading = false,
    onSelectWatchlist,
    onCreateWatchlist,
    onDeleteWatchlist,
    onOpenAddSymbol,
    onSelectInstrument,
    onRemoveItem,
}: WatchlistPanelProps) {
    const [switcherOpen, setSwitcherOpen] = useState(false);
    const [creatingNew, setCreatingNew] = useState(false);
    const [newName, setNewName] = useState('');
    const [newColor, setNewColor] = useState<WatchlistColor>('violet');
    const [submittingNew, setSubmittingNew] = useState(false);

    const [flashMap, setFlashMap] = useState<Record<string, 'up' | 'down'>>({});
    const prevPricesRef = useRef<Record<string, number>>({});
    const switcherRef = useRef<HTMLDivElement | null>(null);

    useEffect(() => {
        if (!switcherOpen) return;
        const handleOutside = (event: MouseEvent) => {
            if (switcherRef.current && !switcherRef.current.contains(event.target as Node)) {
                setSwitcherOpen(false);
            }
        };
        document.addEventListener('mousedown', handleOutside);
        return () => document.removeEventListener('mousedown', handleOutside);
    }, [switcherOpen]);

    // Detect live price updates to trigger brief row flash
    useEffect(() => {
        if (!activeWatchlist) return;
        const changed: Record<string, 'up' | 'down'> = {};

        for (const item of activeWatchlist.items) {
            const key = item.instrument.ticker.toUpperCase();
            const live = tickerMap[key] ?? item.ticker_snapshot;
            if (!live) continue;

            const nextPrice = Number(live.last_price);
            if (!Number.isFinite(nextPrice)) continue;

            const prevPrice = prevPricesRef.current[key];
            if (prevPrice !== undefined && prevPrice !== nextPrice) {
                changed[key] = nextPrice > prevPrice ? 'up' : 'down';
            }
            prevPricesRef.current[key] = nextPrice;
        }

        if (Object.keys(changed).length === 0) return;

        setFlashMap((prev) => ({ ...prev, ...changed }));
        const timer = window.setTimeout(() => {
            setFlashMap((prev) => {
                const next = { ...prev };
                for (const key of Object.keys(changed)) {
                    delete next[key];
                }
                return next;
            });
        }, 360);

        return () => window.clearTimeout(timer);
    }, [tickerMap, activeWatchlist]);

    const handleCreateSubmit = async (e: React.FormEvent) => {
        e.preventDefault();
        const trimmed = newName.trim();
        if (!trimmed || submittingNew) return;
        setSubmittingNew(true);
        try {
            await onCreateWatchlist(trimmed, newColor);
            setNewName('');
            setNewColor('violet');
            setCreatingNew(false);
        } finally {
            setSubmittingNew(false);
        }
    };

    const items = activeWatchlist?.items ?? [];

    return (
        <section className="flex min-h-0 flex-1 flex-col bg-surface">
            {/* Header */}
            <div className="flex h-10 shrink-0 items-center justify-between gap-1.5 border-b border-white/[0.06] px-2.5">
                <div ref={switcherRef} className="relative min-w-0 flex-1">
                    <button
                        type="button"
                        onClick={() => setSwitcherOpen((prev) => !prev)}
                        aria-expanded={switcherOpen}
                        className="inline-flex h-7 max-w-full items-center gap-1.5 rounded-md px-1.5 text-xs font-semibold text-fg-primary transition-colors hover:bg-white/[0.05]"
                    >
                        <span
                            className={`h-2 w-2 shrink-0 rounded-full ${getColorDotClass(activeWatchlist?.color)}`}
                            aria-hidden="true"
                        />
                        <span className="truncate">{activeWatchlist ? activeWatchlist.name : 'Watchlist'}</span>
                        <span className="font-mono text-[10px] font-medium text-fg-muted">({items.length})</span>
                        <ChevronDownIcon className="h-3 w-3 shrink-0 text-fg-muted" />
                    </button>

                    {switcherOpen && (
                        <div className="glass-overlay absolute left-0 top-full z-40 mt-1 w-56 overflow-hidden rounded-xl p-1.5">
                            <p className="px-2 pb-1 pt-0.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                Watchlists
                            </p>
                            <div className="max-h-48 space-y-0.5 overflow-y-auto">
                                {watchlists.map((wl) => {
                                    const active = wl.id === activeWatchlist?.id;
                                    return (
                                        <button
                                            key={wl.id}
                                            type="button"
                                            onClick={() => {
                                                onSelectWatchlist(wl.id);
                                                setSwitcherOpen(false);
                                            }}
                                            className={[
                                                'flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs transition-colors',
                                                active
                                                    ? 'bg-accent-500/15 font-semibold text-fg-primary'
                                                    : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
                                            ].join(' ')}
                                        >
                                            <span className="flex min-w-0 items-center gap-2">
                                                <span
                                                    className={`h-2 w-2 shrink-0 rounded-full ${getColorDotClass(wl.color)}`}
                                                />
                                                <span className="truncate">{wl.name}</span>
                                            </span>
                                            <span className="flex shrink-0 items-center gap-1.5">
                                                <span className="font-mono text-[10px] text-fg-muted">
                                                    {wl.items.length}
                                                </span>
                                                {active && <CheckIcon className="h-3 w-3 text-accent-300" />}
                                            </span>
                                        </button>
                                    );
                                })}
                            </div>
                            <div className="my-1 border-t border-white/[0.06]" />
                            <button
                                type="button"
                                onClick={() => {
                                    setCreatingNew(true);
                                    setSwitcherOpen(false);
                                }}
                                className="flex w-full items-center gap-1.5 rounded-lg px-2 py-1.5 text-xs font-medium text-accent-300 transition-colors hover:bg-white/[0.06]"
                            >
                                <PlusIcon className="h-3.5 w-3.5" />
                                <span>New List</span>
                            </button>
                        </div>
                    )}
                </div>

                <div className="flex shrink-0 items-center gap-1">
                    {activeWatchlist && !activeWatchlist.is_default && (
                        <button
                            type="button"
                            onClick={() => void onDeleteWatchlist(activeWatchlist.id)}
                            aria-label={`Delete watchlist ${activeWatchlist.name}`}
                            title="Delete Watchlist"
                            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-fg-muted transition-colors hover:bg-[rgba(244,63,94,0.14)] hover:text-danger-text"
                        >
                            <TrashIcon className="h-3.5 w-3.5" />
                        </button>
                    )}

                    <button
                        type="button"
                        onClick={onOpenAddSymbol}
                        disabled={!activeWatchlist}
                        aria-label="Add symbol to watchlist"
                        title="Add Symbol"
                        className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-white/[0.08] bg-surface-alt text-fg-secondary transition-colors hover:border-accent-400/40 hover:text-accent-300 disabled:cursor-not-allowed disabled:opacity-40"
                    >
                        <PlusIcon className="h-3.5 w-3.5" />
                    </button>
                </div>
            </div>

            {/* Inline New Watchlist Form */}
            {creatingNew && (
                <form
                    onSubmit={(e) => void handleCreateSubmit(e)}
                    className="shrink-0 space-y-2 border-b border-white/[0.06] bg-surface-alt/70 p-2.5"
                >
                    <div className="flex items-center justify-between gap-2">
                        <span className="text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                            Create Watchlist
                        </span>
                        <button
                            type="button"
                            onClick={() => setCreatingNew(false)}
                            aria-label="Cancel new watchlist"
                            className="text-fg-muted hover:text-fg-primary"
                        >
                            <CloseIcon className="h-3.5 w-3.5" />
                        </button>
                    </div>
                    <input
                        type="text"
                        autoFocus
                        value={newName}
                        onChange={(e) => setNewName(e.target.value)}
                        placeholder="e.g. DeFi Perps"
                        maxLength={40}
                        className="h-7 w-full rounded-md border border-white/[0.08] bg-input px-2 text-xs text-fg-primary placeholder:text-fg-muted focus:border-accent-400 focus:outline-none"
                    />
                    <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-1.5" role="radiogroup" aria-label="Watchlist color">
                            {WATCHLIST_COLORS.map((c) => (
                                <button
                                    key={c.value}
                                    type="button"
                                    onClick={() => setNewColor(c.value)}
                                    aria-label={c.label}
                                    aria-checked={newColor === c.value}
                                    role="radio"
                                    className={[
                                        'h-4 w-4 rounded-full transition-transform',
                                        c.dotClass,
                                        newColor === c.value
                                            ? 'scale-110 ring-2 ring-white/80 ring-offset-1 ring-offset-surface'
                                            : 'opacity-65 hover:opacity-100',
                                    ].join(' ')}
                                />
                            ))}
                        </div>
                        <button
                            type="submit"
                            disabled={!newName.trim() || submittingNew}
                            className="btn-nebula-primary h-7 rounded-md px-2.5 text-[11px] font-semibold disabled:cursor-not-allowed disabled:opacity-50"
                        >
                            {submittingNew ? 'Saving...' : 'Create'}
                        </button>
                    </div>
                </form>
            )}

            {/* Column Header */}
            <div className="grid shrink-0 grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)_minmax(0,0.85fr)_minmax(0,0.85fr)_20px] items-center gap-1 border-b border-white/[0.06] px-2.5 py-1.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                <span>Symbol</span>
                <span className="text-right">Last</span>
                <span className="text-right">Chg</span>
                <span className="text-right">Chg%</span>
                <span aria-hidden="true" />
            </div>

            {/* Watchlist Rows */}
            <div className="min-h-0 flex-1 overflow-y-auto">
                {loading && items.length === 0 ? (
                    <div className="space-y-1.5 p-2.5">
                        {[0, 1, 2, 3].map((i) => (
                            <div key={i} className="h-8 animate-pulse rounded-md bg-white/[0.04]" />
                        ))}
                    </div>
                ) : items.length === 0 ? (
                    <div className="flex flex-col items-center justify-center px-4 py-8 text-center">
                        <p className="text-xs font-medium text-fg-secondary">Watchlist is empty</p>
                        <button
                            type="button"
                            onClick={onOpenAddSymbol}
                            className="mt-2 inline-flex items-center gap-1 rounded-md border border-accent-400/30 bg-accent-500/15 px-2.5 py-1 text-[11px] font-semibold text-accent-200 transition-colors hover:bg-accent-500/25"
                        >
                            <PlusIcon className="h-3 w-3" />
                            <span>Add Symbol</span>
                        </button>
                    </div>
                ) : (
                    <ul className="divide-y divide-white/[0.04]">
                        {items.map((item) => {
                            const inst = item.instrument;
                            const symKey = inst.ticker.toUpperCase();
                            const snap = tickerMap[symKey] ?? item.ticker_snapshot;
                            const isSelected = inst.id === selectedInstrumentId;
                            const pctNum = snap ? Number(snap.price_change_pct) : 0;
                            const isPositive = Number.isFinite(pctNum) && pctNum > 0;
                            const isNegative = Number.isFinite(pctNum) && pctNum < 0;
                            const flash = flashMap[symKey];

                            return (
                                <li
                                    key={item.id}
                                    className={[
                                        'group grid grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)_minmax(0,0.85fr)_minmax(0,0.85fr)_20px] items-center gap-1 px-2.5 py-1.5 transition-colors duration-200',
                                        flash === 'up'
                                            ? 'bg-[rgba(34,229,139,0.14)]'
                                            : flash === 'down'
                                              ? 'bg-[rgba(244,63,94,0.14)]'
                                              : isSelected
                                                ? 'bg-accent-500/12'
                                                : 'hover:bg-white/[0.04]',
                                    ].join(' ')}
                                >
                                    <button
                                        type="button"
                                        onClick={() => onSelectInstrument(inst)}
                                        className="min-w-0 text-left focus:outline-none"
                                    >
                                        <span className="block truncate text-xs font-semibold text-fg-primary">
                                            {inst.ticker}
                                        </span>
                                        <span className="block truncate text-[10px] text-fg-muted">
                                            {inst.base_currency}/{inst.quote_currency}
                                        </span>
                                    </button>

                                    <button
                                        type="button"
                                        onClick={() => onSelectInstrument(inst)}
                                        className="truncate text-right font-mono text-[11px] font-medium tabular-nums text-fg-primary focus:outline-none"
                                    >
                                        {formatPrice(snap?.last_price, inst.price_scale)}
                                    </button>

                                    <button
                                        type="button"
                                        onClick={() => onSelectInstrument(inst)}
                                        className={[
                                            'truncate text-right font-mono text-[11px] tabular-nums focus:outline-none',
                                            isPositive
                                                ? 'text-[#22E58B]'
                                                : isNegative
                                                  ? 'text-[#F43F5E]'
                                                  : 'text-fg-secondary',
                                        ].join(' ')}
                                    >
                                        {formatSignedChange(snap?.price_change, inst.price_scale)}
                                    </button>

                                    <button
                                        type="button"
                                        onClick={() => onSelectInstrument(inst)}
                                        className={[
                                            'truncate text-right font-mono text-[11px] font-semibold tabular-nums focus:outline-none',
                                            isPositive
                                                ? 'text-[#22E58B]'
                                                : isNegative
                                                  ? 'text-[#F43F5E]'
                                                  : 'text-fg-secondary',
                                        ].join(' ')}
                                    >
                                        {formatPct(snap?.price_change_pct)}
                                    </button>

                                    <button
                                        type="button"
                                        onClick={() => {
                                            if (activeWatchlist) {
                                                onRemoveItem(activeWatchlist.id, inst.id);
                                            }
                                        }}
                                        aria-label={`Remove ${inst.ticker} from watchlist`}
                                        title="Remove"
                                        className="inline-flex h-5 w-5 items-center justify-center rounded text-fg-muted opacity-0 transition-opacity hover:bg-[rgba(244,63,94,0.16)] hover:text-danger-text focus:opacity-100 group-hover:opacity-100"
                                    >
                                        <CloseIcon className="h-3 w-3" />
                                    </button>
                                </li>
                            );
                        })}
                    </ul>
                )}
            </div>
        </section>
    );
}
