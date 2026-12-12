import { useEffect, useState } from 'react';
import { BellIcon, CloseIcon, InfoIcon, ListIcon } from '@/components/Icons';
import AlertsPanel from '@/components/chart/AlertsPanel';
import SymbolDetailsCard from '@/components/chart/SymbolDetailsCard';
import WatchlistPanel from '@/components/chart/WatchlistPanel';
import type {
    InstrumentDto,
    InstrumentStatsDto,
    PriceAlertDto,
    TickerSnapshotDto,
    WatchlistColor,
    WatchlistDto,
} from '@/types';

type RightPanelTab = 'watchlist' | 'details' | 'alerts';

export interface RightPanelProps {
    open: boolean;
    onToggleOpen: () => void;
    onClose: () => void;
    watchlists: WatchlistDto[];
    activeWatchlist: WatchlistDto | null;
    loadingWatchlists?: boolean;
    selectedInstrument: InstrumentDto | null;
    instrumentStats: InstrumentStatsDto | null;
    loadingStats?: boolean;
    tickerMap: Record<string, TickerSnapshotDto>;
    alerts: PriceAlertDto[];
    instruments: InstrumentDto[];
    loadingAlerts?: boolean;
    onSelectWatchlist: (id: string) => void;
    onCreateWatchlist: (name: string, color: WatchlistColor) => Promise<void>;
    onDeleteWatchlist: (id: string) => Promise<void>;
    onOpenAddSymbol: () => void;
    onSelectInstrument: (instrument: InstrumentDto) => void;
    onRemoveItem: (watchlistId: string, instrumentId: number) => void;
    onCreateAlert: () => void;
    onEditAlert: (alert: PriceAlertDto) => void;
    onToggleAlert: (alert: PriceAlertDto) => Promise<void>;
    onDeleteAlert: (id: string) => Promise<void>;
}

export default function RightPanel({
    open,
    onToggleOpen,
    onClose,
    watchlists,
    activeWatchlist,
    loadingWatchlists = false,
    selectedInstrument,
    instrumentStats,
    loadingStats = false,
    tickerMap,
    alerts,
    instruments,
    loadingAlerts = false,
    onSelectWatchlist,
    onCreateWatchlist,
    onDeleteWatchlist,
    onOpenAddSymbol,
    onSelectInstrument,
    onRemoveItem,
    onCreateAlert,
    onEditAlert,
    onToggleAlert,
    onDeleteAlert,
}: RightPanelProps) {
    const [activeTab, setActiveTab] = useState<RightPanelTab>('watchlist');

    const activeAlertCount = alerts.filter((a) => a.is_active).length;
    const liveSelectedTicker = selectedInstrument ? (tickerMap[selectedInstrument.ticker.toUpperCase()] ?? null) : null;

    useEffect(() => {
        if (!open) return;
        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape' && window.innerWidth < 768) {
                onClose();
            }
        };
        window.addEventListener('keydown', handleKeyDown);
        return () => window.removeEventListener('keydown', handleKeyDown);
    }, [open, onClose]);

    const handleDesktopRailClick = (tab: RightPanelTab) => {
        if (!open) {
            setActiveTab(tab);
            onToggleOpen();
            return;
        }
        if (activeTab === tab) {
            onToggleOpen();
        } else {
            setActiveTab(tab);
        }
    };

    const panelBody = (
        <>
            {activeTab === 'watchlist' ? (
                <div className="flex min-h-0 flex-1 flex-col">
                    <WatchlistPanel
                        watchlists={watchlists}
                        activeWatchlist={activeWatchlist}
                        selectedInstrumentId={selectedInstrument?.id ?? null}
                        tickerMap={tickerMap}
                        loading={loadingWatchlists}
                        onSelectWatchlist={onSelectWatchlist}
                        onCreateWatchlist={onCreateWatchlist}
                        onDeleteWatchlist={onDeleteWatchlist}
                        onOpenAddSymbol={onOpenAddSymbol}
                        onSelectInstrument={onSelectInstrument}
                        onRemoveItem={onRemoveItem}
                    />
                    <div className="max-h-[48%] overflow-y-auto">
                        <SymbolDetailsCard
                            instrument={selectedInstrument}
                            stats={instrumentStats}
                            liveTicker={liveSelectedTicker}
                            loading={loadingStats}
                        />
                    </div>
                </div>
            ) : activeTab === 'details' ? (
                <div className="min-h-0 flex-1 overflow-y-auto">
                    <SymbolDetailsCard
                        instrument={selectedInstrument}
                        stats={instrumentStats}
                        liveTicker={liveSelectedTicker}
                        loading={loadingStats}
                    />
                </div>
            ) : (
                <AlertsPanel
                    alerts={alerts}
                    instruments={instruments}
                    selectedInstrumentId={selectedInstrument?.id ?? null}
                    loading={loadingAlerts}
                    onCreateAlert={onCreateAlert}
                    onEditAlert={onEditAlert}
                    onToggleAlert={onToggleAlert}
                    onDeleteAlert={onDeleteAlert}
                />
            )}
        </>
    );

    return (
        <>
            {/* Desktop Docked Panel + Far-Right 40px Tool Rail (>= md) */}
            <div className="hidden h-full shrink-0 md:flex">
                {open && (
                    <aside
                        aria-label="Watchlist and symbol details"
                        className="flex h-full w-[300px] shrink-0 flex-col border-l border-white/[0.06] bg-surface xl:w-[320px]"
                    >
                        {panelBody}
                    </aside>
                )}

                <nav
                    aria-label="Right panel tools"
                    className="flex h-full w-10 shrink-0 flex-col items-center gap-1.5 border-l border-white/[0.06] bg-surface py-2"
                >
                    <button
                        type="button"
                        onClick={() => handleDesktopRailClick('watchlist')}
                        aria-pressed={open && activeTab === 'watchlist'}
                        aria-label="Watchlist"
                        title="Watchlist"
                        className={[
                            'inline-flex h-8 w-8 items-center justify-center rounded-lg transition-colors',
                            open && activeTab === 'watchlist'
                                ? 'bg-accent-500/20 text-accent-300 ring-1 ring-accent-400/35'
                                : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                        ].join(' ')}
                    >
                        <ListIcon className="h-4 w-4" />
                    </button>

                    <button
                        type="button"
                        onClick={() => handleDesktopRailClick('details')}
                        aria-pressed={open && activeTab === 'details'}
                        aria-label="Symbol Details"
                        title="Symbol Details"
                        className={[
                            'inline-flex h-8 w-8 items-center justify-center rounded-lg transition-colors',
                            open && activeTab === 'details'
                                ? 'bg-accent-500/20 text-accent-300 ring-1 ring-accent-400/35'
                                : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                        ].join(' ')}
                    >
                        <InfoIcon className="h-4 w-4" />
                    </button>

                    <button
                        type="button"
                        onClick={() => handleDesktopRailClick('alerts')}
                        aria-pressed={open && activeTab === 'alerts'}
                        aria-label="Price Alerts"
                        title="Price Alerts"
                        className={[
                            'relative inline-flex h-8 w-8 items-center justify-center rounded-lg transition-colors',
                            open && activeTab === 'alerts'
                                ? 'bg-accent-500/20 text-accent-300 ring-1 ring-accent-400/35'
                                : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                        ].join(' ')}
                    >
                        <BellIcon className="h-4 w-4" />
                        {activeAlertCount > 0 && (
                            <span className="tabular-metric absolute -right-0.5 -top-0.5 flex h-3.5 min-w-[14px] items-center justify-center rounded-full bg-accent-500 px-1 text-[9px] font-bold text-white">
                                {activeAlertCount > 99 ? '99+' : activeAlertCount}
                            </span>
                        )}
                    </button>
                </nav>
            </div>

            {/* Mobile / Tablet Slide-Over Drawer (< md) */}
            {open && (
                <div
                    className="fixed inset-0 z-50 md:hidden"
                    role="dialog"
                    aria-modal="true"
                    aria-label="Watchlist and symbol details"
                >
                    <div
                        className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[4px]"
                        onClick={onClose}
                        aria-hidden="true"
                    />
                    <aside className="fixed inset-y-0 right-0 z-50 flex w-[300px] max-w-[90vw] flex-col border-l border-white/[0.08] bg-surface shadow-(--shadow-floating)">
                        <div className="flex h-11 shrink-0 items-center justify-between border-b border-white/[0.06] px-2.5">
                            <div className="flex items-center gap-1">
                                <button
                                    type="button"
                                    onClick={() => setActiveTab('watchlist')}
                                    className={[
                                        'inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-semibold transition-colors',
                                        activeTab === 'watchlist'
                                            ? 'bg-accent-500/20 text-accent-200'
                                            : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                                    ].join(' ')}
                                >
                                    <ListIcon className="h-3.5 w-3.5" />
                                    <span>Watchlist</span>
                                </button>
                                <button
                                    type="button"
                                    onClick={() => setActiveTab('details')}
                                    className={[
                                        'inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-semibold transition-colors',
                                        activeTab === 'details'
                                            ? 'bg-accent-500/20 text-accent-200'
                                            : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                                    ].join(' ')}
                                >
                                    <InfoIcon className="h-3.5 w-3.5" />
                                    <span>Details</span>
                                </button>
                                <button
                                    type="button"
                                    onClick={() => setActiveTab('alerts')}
                                    className={[
                                        'inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-semibold transition-colors',
                                        activeTab === 'alerts'
                                            ? 'bg-accent-500/20 text-accent-200'
                                            : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                                    ].join(' ')}
                                >
                                    <BellIcon className="h-3.5 w-3.5" />
                                    <span>Alerts</span>
                                    {activeAlertCount > 0 && (
                                        <span className="tabular-metric rounded-full bg-accent-500/25 px-1.5 py-0.2 text-[10px] font-bold text-accent-200">
                                            {activeAlertCount}
                                        </span>
                                    )}
                                </button>
                            </div>
                            <button
                                type="button"
                                onClick={onClose}
                                aria-label="Close watchlist drawer"
                                className="inline-flex h-7 w-7 items-center justify-center rounded-md text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                            >
                                <CloseIcon className="h-4 w-4" />
                            </button>
                        </div>

                        {panelBody}
                    </aside>
                </div>
            )}
        </>
    );
}
