import { useEffect, useState } from 'react';
import { CheckIcon, CloseIcon, SearchIcon } from '@/components/Icons';
import type { ApiSuccessEnvelope, InstrumentDto } from '@/types';

interface SymbolSearchModalProps {
    open: boolean;
    initialInstruments: InstrumentDto[];
    selectedInstrumentId: number | null;
    includeAll?: boolean;
    title?: string;
    actionLabel?: string;
    existingInstrumentIds?: ReadonlySet<number>;
    onClose: () => void;
    onSelect: (instrument: InstrumentDto) => void;
}

export default function SymbolSearchModal({
    open,
    initialInstruments,
    selectedInstrumentId,
    includeAll = false,
    title,
    actionLabel,
    existingInstrumentIds,
    onClose,
    onSelect,
}: SymbolSearchModalProps) {
    const [query, setQuery] = useState('');
    const [results, setResults] = useState<InstrumentDto[]>(initialInstruments);
    const [searching, setSearching] = useState(false);

    useEffect(() => {
        if (!open) {
            setQuery('');
            setResults(initialInstruments);
            return;
        }

        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                onClose();
            }
        };

        window.addEventListener('keydown', handleKeyDown);
        return () => window.removeEventListener('keydown', handleKeyDown);
    }, [open, initialInstruments, onClose]);

    useEffect(() => {
        if (!open) return;

        const trimmed = query.trim();
        if (trimmed.length === 0 && !includeAll) {
            setResults(initialInstruments);
            setSearching(false);
            return;
        }

        const controller = new AbortController();
        const delay = trimmed.length === 0 ? 0 : 180;
        const timer = window.setTimeout(async () => {
            setSearching(true);
            try {
                const params = new URLSearchParams();
                if (trimmed.length > 0) {
                    params.set('q', trimmed);
                }
                if (includeAll) {
                    params.set('all', 'true');
                }
                const res = await fetch(`/api/v1/instruments?${params.toString()}`, {
                    headers: { Accept: 'application/json' },
                    credentials: 'same-origin',
                    signal: controller.signal,
                });
                if (!res.ok) return;
                const payload = (await res.json()) as ApiSuccessEnvelope<{
                    instruments: InstrumentDto[];
                }>;
                if (payload.success && Array.isArray(payload.data?.instruments)) {
                    setResults(payload.data.instruments);
                }
            } catch {
                // Ignore abort or transient network errors during typing
            } finally {
                if (!controller.signal.aborted) {
                    setSearching(false);
                }
            }
        }, delay);

        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [open, query, initialInstruments, includeAll]);

    if (!open) return null;

    return (
        <div
            className="fixed inset-0 z-50 flex items-start justify-center p-4 pt-20"
            role="dialog"
            aria-modal="true"
            aria-labelledby="symbol-search-title"
        >
            <div
                className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                onClick={onClose}
                aria-hidden="true"
            />

            <div className="glass-overlay relative z-10 flex max-h-[75vh] w-full max-w-lg flex-col overflow-hidden rounded-[20px]">
                {title && (
                    <div className="flex items-center justify-between border-b border-[rgba(255,255,255,0.06)] bg-white/[0.02] px-4 py-2">
                        <span className="text-[11px] font-semibold uppercase tracking-wider text-accent-300">
                            {title}
                        </span>
                        {includeAll && <span className="text-[10px] text-fg-muted">All Binance Futures</span>}
                    </div>
                )}
                <div className="flex items-center gap-3 border-b border-[rgba(255,255,255,0.08)] px-4 py-3.5">
                    <SearchIcon className="h-4 w-4 shrink-0 text-fg-muted" />
                    <input
                        id="symbol-search-title"
                        type="text"
                        autoFocus
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        placeholder="Search symbol or pair (e.g. BTCUSDT, ETH)..."
                        aria-label="Search trading instruments"
                        className="w-full bg-transparent text-sm text-fg-primary placeholder:text-fg-muted focus:outline-none"
                    />
                    <button
                        type="button"
                        onClick={onClose}
                        aria-label="Close symbol search"
                        className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                    >
                        <CloseIcon className="h-4 w-4" />
                    </button>
                </div>

                <div className="flex-1 overflow-y-auto p-2">
                    {searching ? (
                        <div className="px-4 py-8 text-center text-sm text-fg-muted">Searching instruments...</div>
                    ) : results.length === 0 ? (
                        <div className="px-4 py-8 text-center text-sm text-fg-muted">
                            No active instruments match &ldquo;{query}&rdquo;.
                        </div>
                    ) : (
                        <ul className="space-y-1">
                            {results.map((inst) => {
                                const selected = inst.id === selectedInstrumentId;
                                const alreadyAdded = existingInstrumentIds?.has(inst.id) ?? false;
                                return (
                                    <li key={inst.id}>
                                        <button
                                            type="button"
                                            onClick={() => {
                                                onSelect(inst);
                                                onClose();
                                            }}
                                            className={[
                                                'flex w-full items-center justify-between rounded-[12px] px-3.5 py-2.5 text-left transition-colors',
                                                selected
                                                    ? 'bg-accent-500/15 text-fg-primary ring-1 ring-accent-400/40'
                                                    : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                                            ].join(' ')}
                                        >
                                            <div className="min-w-0">
                                                <div className="flex items-center gap-2">
                                                    <span className="text-sm font-semibold text-fg-primary">
                                                        {inst.ticker}
                                                    </span>
                                                    <span className="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] font-medium uppercase text-fg-secondary">
                                                        {inst.exchange_code}
                                                    </span>
                                                    <span className="text-[11px] text-fg-muted">{inst.asset_type}</span>
                                                    {inst.is_streaming === false && (
                                                        <span className="rounded bg-accent-500/15 px-1.5 py-0.5 text-[10px] font-medium text-accent-300">
                                                            On-demand
                                                        </span>
                                                    )}
                                                </div>
                                                <p className="truncate text-xs text-fg-muted">{inst.name}</p>
                                            </div>
                                            {alreadyAdded ? (
                                                <span className="inline-flex shrink-0 items-center gap-1 rounded-md bg-white/[0.06] px-2 py-0.5 text-[10px] font-semibold text-fg-secondary">
                                                    <CheckIcon className="h-3 w-3 text-success-text" />
                                                    <span>Added</span>
                                                </span>
                                            ) : actionLabel ? (
                                                <span className="shrink-0 rounded-md bg-accent-500/15 px-2 py-0.5 text-[11px] font-semibold text-accent-200 ring-1 ring-accent-400/30">
                                                    {actionLabel}
                                                </span>
                                            ) : (
                                                selected && <CheckIcon className="h-4 w-4 shrink-0 text-accent-300" />
                                            )}
                                        </button>
                                    </li>
                                );
                            })}
                        </ul>
                    )}
                </div>
            </div>
        </div>
    );
}
