import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Head, usePage } from '@inertiajs/react';
import { AlertCircleIcon, BellIcon, CheckCircleIcon, CloseIcon } from '@/components/Icons';
import AlertModal from '@/components/chart/AlertModal';
import type { AlertFormPayload } from '@/components/chart/AlertModal';
import BottomBar from '@/components/chart/BottomBar';
import IndicatorModal from '@/components/chart/IndicatorModal';
import LeftDrawingRail from '@/components/chart/LeftDrawingRail';
import ReplayControlBar from '@/components/chart/ReplayControlBar';
import type { ReplaySpeed } from '@/components/chart/ReplayControlBar';
import RightPanel from '@/components/chart/RightPanel';
import SymbolSearchModal from '@/components/chart/SymbolSearchModal';
import TopToolbar from '@/components/chart/TopToolbar';
import TradingChart from '@/components/chart/TradingChart';
import type { TradingChartHandle } from '@/components/chart/TradingChart';
import { useChartShortcuts } from '@/hooks/useChartShortcuts';
import TerminalShell from '@/layouts/TerminalShell';
import { getVisibleActiveTrades } from '@/lib/chart/positionLines';
import { getBrowserTimeZone } from '@/lib/chart/transforms';
import { useDrawingStore } from '@/lib/drawings/useDrawingStore';
import { INDICATOR_REGISTRY, normalizeIndicatorPaneIndices } from '@/lib/indicators/registry';
import type { CandleData, IndicatorType, LayoutIndicatorItem } from '@/lib/indicators/types';
import { useIndicatorEngine } from '@/lib/indicators/useIndicatorEngine';
import { parseChartLayoutSettings } from '@/types';
import type {
    ApiSuccessEnvelope,
    ChartLayoutDto,
    ChartLayoutSettings,
    ChartStyleType,
    ChartTimeframe,
    DateRangePreset,
    InstrumentDto,
    InstrumentStatsDto,
    LayoutIndicatorDto,
    PriceAlertDto,
    RawCandleBar,
    ScaleMode,
    TickerSnapshotDto,
    TradeSummaryDto,
    TriggeredAlertEvent,
    WatchlistColor,
    WatchlistDto,
} from '@/types';

interface ChartPageProps {
    instruments?: InstrumentDto[];
    layouts?: ChartLayoutDto[];
    initial_instrument_id?: number | null;
}

interface WsCandleMessage {
    symbol?: string;
    tf?: string;
    time?: number;
    open?: string | number;
    high?: string | number;
    low?: string | number;
    close?: string | number;
    volume?: string | number;
    is_closed?: boolean;
    action?: string;
    error?: string;
}

function parseCandleBar(raw: RawCandleBar): CandleData | null {
    const time = Number(raw.time);
    const open = Number(raw.open);
    const high = Number(raw.high);
    const low = Number(raw.low);
    const close = Number(raw.close);
    const volume = Number(raw.volume);

    if (
        !Number.isFinite(time) ||
        !Number.isFinite(open) ||
        !Number.isFinite(high) ||
        !Number.isFinite(low) ||
        !Number.isFinite(close) ||
        !Number.isFinite(volume)
    ) {
        return null;
    }

    return {
        time,
        open,
        high,
        low,
        close,
        volume,
        is_closed: raw.is_closed,
    };
}

function toLayoutIndicatorItems(items: LayoutIndicatorDto[]): LayoutIndicatorItem[] {
    return items.map((item, idx) => ({
        id: item.id,
        indicator_type: item.indicator_type,
        pane_index: item.pane_index,
        params: item.params ?? {},
        style: item.style ?? {},
        sort_order: item.sort_order ?? idx,
        is_visible: item.is_visible,
    }));
}

function getCsrfHeaders(): Record<string, string> {
    const headers: Record<string, string> = {
        Accept: 'application/json',
        'Content-Type': 'application/json',
    };

    if (typeof document === 'undefined') return headers;

    const metaToken = document.querySelector('meta[name="csrf-token"]')?.getAttribute('content');
    if (metaToken) {
        headers['X-CSRF-TOKEN'] = metaToken;
    }

    const xsrfMatch = document.cookie.match(/(?:^|;\s*)XSRF-TOKEN=([^;]+)/);
    if (xsrfMatch?.[1]) {
        headers['X-XSRF-TOKEN'] = decodeURIComponent(xsrfMatch[1]);
    }

    return headers;
}

function playAlertChime(): void {
    try {
        const AudioCtx =
            window.AudioContext ||
            (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
        if (!AudioCtx) return;
        const ctx = new AudioCtx();
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = 'sine';
        osc.frequency.setValueAtTime(880, ctx.currentTime);
        osc.frequency.exponentialRampToValueAtTime(1174.66, ctx.currentTime + 0.12);
        gain.gain.setValueAtTime(0.08, ctx.currentTime);
        gain.gain.exponentialRampToValueAtTime(0.001, ctx.currentTime + 0.35);
        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.start();
        osc.stop(ctx.currentTime + 0.35);
        window.setTimeout(() => {
            void ctx.close().catch(() => undefined);
        }, 500);
    } catch {
        // Ignore audio errors if blocked by browser autoplay policy
    }
}

function resolveInstrumentFromQuery(
    findInstrument: (predicate: (item: InstrumentDto) => boolean) => InstrumentDto | undefined,
): InstrumentDto | undefined {
    if (typeof window === 'undefined') {
        return undefined;
    }

    const params = new URLSearchParams(window.location.search);
    const instrumentIdParam = params.get('instrument_id');
    if (instrumentIdParam !== null) {
        const trimmedId = instrumentIdParam.trim();
        const parsedId = Number.parseInt(trimmedId, 10);
        if (Number.isInteger(parsedId) && String(parsedId) === trimmedId) {
            const matchById = findInstrument((item) => item.id === parsedId);
            if (matchById) {
                return matchById;
            }
        }
    }

    const symbolParam = params.get('symbol');
    if (symbolParam !== null && symbolParam.trim().length > 0) {
        const normalizedSymbol = symbolParam.trim().toUpperCase();
        return findInstrument((item) => item.ticker.toUpperCase() === normalizedSymbol);
    }

    return undefined;
}

export default function ChartIndex({
    instruments = [],
    layouts: initialLayouts = [],
    initial_instrument_id = null,
}: ChartPageProps) {
    const { url } = usePage();
    const firstLayout = initialLayouts[0] ?? null;
    const defaultInstrument = useMemo(() => {
        if (initial_instrument_id != null) {
            const propMatch = instruments.find((i) => i.id === initial_instrument_id);
            if (propMatch) {
                return propMatch;
            }
        }

        const queryMatch = resolveInstrumentFromQuery((predicate) => instruments.find(predicate));
        if (queryMatch) {
            return queryMatch;
        }

        if (firstLayout) {
            const layoutMatch = instruments.find((i) => i.id === firstLayout.instrument_id);
            if (layoutMatch) {
                return layoutMatch;
            }
        }

        return instruments[0] ?? null;
    }, [instruments, initial_instrument_id, firstLayout]);

    const [allInstruments, setAllInstruments] = useState<InstrumentDto[]>(instruments);
    const allInstrumentsRef = useRef<InstrumentDto[]>(allInstruments);
    allInstrumentsRef.current = allInstruments;

    const [savedLayouts, setSavedLayouts] = useState<ChartLayoutDto[]>(initialLayouts);
    const [activeLayoutId, setActiveLayoutId] = useState<string | null>(firstLayout?.id ?? null);
    const [layoutName, setLayoutName] = useState<string>(firstLayout?.name ?? 'Default Workspace');

    const [selectedInstrument, setSelectedInstrument] = useState<InstrumentDto | null>(defaultInstrument);
    const isInitialMountRef = useRef(true);

    useEffect(() => {
        if (isInitialMountRef.current) {
            isInitialMountRef.current = false;
            return;
        }

        const findInPool = (predicate: (item: InstrumentDto) => boolean) =>
            instruments.find(predicate) ?? allInstrumentsRef.current.find(predicate);

        const propMatch =
            initial_instrument_id != null ? findInPool((item) => item.id === initial_instrument_id) : undefined;
        const queryMatch = resolveInstrumentFromQuery(findInPool);
        const nextInstrument = propMatch ?? queryMatch;

        if (nextInstrument) {
            setSelectedInstrument((prev) => (prev?.id === nextInstrument.id ? prev : nextInstrument));
        }
    }, [initial_instrument_id, url, instruments]);
    const [timeframe, setTimeframe] = useState<ChartTimeframe>(firstLayout?.timeframe ?? '1h');
    const [indicators, setIndicators] = useState<LayoutIndicatorItem[]>(() =>
        firstLayout ? toLayoutIndicatorItems(firstLayout.indicators) : [],
    );

    const [settings, setSettings] = useState<ChartLayoutSettings>(() =>
        parseChartLayoutSettings(firstLayout?.settings, getBrowserTimeZone()),
    );

    // Watchlists, ticker snapshots & symbol stats
    const [watchlists, setWatchlists] = useState<WatchlistDto[]>([]);
    const [activeWatchlistId, setActiveWatchlistId] = useState<string | null>(null);
    const [loadingWatchlists, setLoadingWatchlists] = useState<boolean>(true);
    const [tickerMap, setTickerMap] = useState<Record<string, TickerSnapshotDto>>({});
    const [instrumentStats, setInstrumentStats] = useState<InstrumentStatsDto | null>(null);
    const [loadingStats, setLoadingStats] = useState<boolean>(false);
    const [rightPanelOpen, setRightPanelOpen] = useState<boolean>(() =>
        typeof window !== 'undefined' ? window.innerWidth >= 768 : true,
    );
    const [addSymbolModalOpen, setAddSymbolModalOpen] = useState<boolean>(false);

    // Candles state is ONLY updated on initial load, symbol/TF change, or prepend older bars.
    // Live WS ticks flow exclusively through liveTick to avoid O(n) cloning & setData calls.
    const [candles, setCandles] = useState<CandleData[]>([]);
    const [datasetVersion, setDatasetVersion] = useState<number>(0);
    const [liveTick, setLiveTick] = useState<CandleData | null>(null);
    const [loadingCandles, setLoadingCandles] = useState<boolean>(false);
    const [loadingOlder, setLoadingOlder] = useState<boolean>(false);
    const [hasMoreOlder, setHasMoreOlder] = useState<boolean>(true);
    const loadingOlderRef = useRef<boolean>(false);
    const olderDebounceRef = useRef<number | null>(null);

    const [wsStatus, setWsStatus] = useState<'connected' | 'connecting'>('connecting');
    const [drawerOpen, setDrawerOpen] = useState(false);
    const [symbolModalOpen, setSymbolModalOpen] = useState(false);
    const [indicatorModalOpen, setIndicatorModalOpen] = useState(false);
    const [alertModalOpen, setAlertModalOpen] = useState(false);
    const [editingAlert, setEditingAlert] = useState<PriceAlertDto | null>(null);
    const [alerts, setAlerts] = useState<PriceAlertDto[]>([]);
    const [loadingAlerts, setLoadingAlerts] = useState<boolean>(true);
    const [alertToasts, setAlertToasts] = useState<TriggeredAlertEvent[]>([]);
    const [activeTrades, setActiveTrades] = useState<TradeSummaryDto[]>([]);

    // Bar Replay state
    const [replayActive, setReplayActive] = useState<boolean>(false);
    const [replayIndex, setReplayIndex] = useState<number>(0);
    const [replayPlaying, setReplayPlaying] = useState<boolean>(false);
    const [replaySpeed, setReplaySpeed] = useState<ReplaySpeed>(1);
    const [replayPickMode, setReplayPickMode] = useState<boolean>(false);
    const [replayVersionOffset, setReplayVersionOffset] = useState<number>(0);

    const [savingLayout, setSavingLayout] = useState(false);
    const [isFullscreen, setIsFullscreen] = useState(false);
    const [toastMessage, setToastMessage] = useState<string | null>(null);
    const [errorBanner, setErrorBanner] = useState<string | null>(null);

    const chartHandleRef = useRef<TradingChartHandle | null>(null);
    const wsRef = useRef<WebSocket | null>(null);
    const activeSubRef = useRef<{ symbol: string; tf: ChartTimeframe } | null>(null);
    const subscribedTickersRef = useRef<Set<string>>(new Set());
    const replayActiveRef = useRef<boolean>(replayActive);
    replayActiveRef.current = replayActive;
    const currentInstrumentIdRef = useRef<number | null>(selectedInstrument?.id ?? null);
    currentInstrumentIdRef.current = selectedInstrument?.id ?? null;
    const tradeUpdateTimerRef = useRef<number | null>(null);
    const tradeUpdateAbortRef = useRef<AbortController | null>(null);

    const activeWatchlist = useMemo(
        () => watchlists.find((wl) => wl.id === activeWatchlistId) ?? watchlists[0] ?? null,
        [watchlists, activeWatchlistId],
    );

    const desiredTickerSymbols = useMemo(() => {
        const set = new Set<string>();
        if (activeWatchlist) {
            for (const item of activeWatchlist.items) {
                set.add(item.instrument.ticker.toUpperCase());
            }
        }
        if (selectedInstrument) {
            set.add(selectedInstrument.ticker.toUpperCase());
        }
        return Array.from(set);
    }, [activeWatchlist, selectedInstrument]);

    const desiredTickerSymbolsRef = useRef<string[]>(desiredTickerSymbols);
    desiredTickerSymbolsRef.current = desiredTickerSymbols;

    const displayedCandles = useMemo(
        () => (replayActive ? candles.slice(0, replayIndex + 1) : candles),
        [replayActive, candles, replayIndex],
    );
    const displayedLiveTick = replayActive ? null : liveTick;
    const effectiveDatasetVersion = datasetVersion + replayVersionOffset;

    const indicatorOutputs = useIndicatorEngine(displayedCandles, indicators, displayedLiveTick);

    const drawingStore = useDrawingStore({
        instrumentId: selectedInstrument?.id ?? null,
        layoutId: activeLayoutId,
        onError: setErrorBanner,
    });

    const scaleMode: ScaleMode = settings.logScale ? 'log' : settings.percentScale ? 'percent' : 'normal';

    const anyModalOpen = symbolModalOpen || addSymbolModalOpen || indicatorModalOpen || alertModalOpen || drawerOpen;

    useChartShortcuts({
        isModalOpen: anyModalOpen,
        activeTool: drawingStore.activeTool,
        selectedDrawingId: drawingStore.selectedDrawingId,
        replayPickMode,
        onOpenSymbolSearch: () => setSymbolModalOpen(true),
        onOpenAlertModal: () => {
            if (!selectedInstrument) return;
            setEditingAlert(null);
            setAlertModalOpen(true);
        },
        onSelectTool: drawingStore.setActiveTool,
        onClearSelection: () => drawingStore.setSelectedDrawingId(null),
        onUndo: () => void drawingStore.undo(),
        onRedo: () => void drawingStore.redo(),
        onDeleteSelected: (id) => void drawingStore.deleteDrawing(id),
        onCancelReplayPick: () => setReplayPickMode(false),
        onCloseModals: () => {
            setSymbolModalOpen(false);
            setAddSymbolModalOpen(false);
            setIndicatorModalOpen(false);
            setAlertModalOpen(false);
            setDrawerOpen(false);
        },
    });

    // Sync fullscreen state with browser fullscreenchange event
    useEffect(() => {
        const handleFullscreenChange = () => {
            setIsFullscreen(Boolean(document.fullscreenElement));
        };
        document.addEventListener('fullscreenchange', handleFullscreenChange);
        return () => document.removeEventListener('fullscreenchange', handleFullscreenChange);
    }, []);

    // Fetch user watchlists on mount
    useEffect(() => {
        const controller = new AbortController();
        setLoadingWatchlists(true);

        const loadWatchlists = async () => {
            try {
                const res = await fetch('/api/v1/watchlists', {
                    headers: { Accept: 'application/json' },
                    credentials: 'same-origin',
                    signal: controller.signal,
                });
                if (!res.ok) return;

                const payload = (await res.json()) as ApiSuccessEnvelope<{
                    watchlists: WatchlistDto[];
                }>;
                const lists = payload.data?.watchlists ?? [];
                setWatchlists(lists);

                const preferred = lists.find((w) => w.is_default) ?? lists[0] ?? null;
                if (preferred) {
                    setActiveWatchlistId((prev) => prev ?? preferred.id);
                }

                const seededTickers: Record<string, TickerSnapshotDto> = {};
                const extraInstruments: InstrumentDto[] = [];
                for (const wl of lists) {
                    for (const item of wl.items) {
                        extraInstruments.push(item.instrument);
                        if (item.ticker_snapshot) {
                            seededTickers[item.instrument.ticker.toUpperCase()] = item.ticker_snapshot;
                        }
                    }
                }

                if (Object.keys(seededTickers).length > 0) {
                    setTickerMap((prev) => ({ ...seededTickers, ...prev }));
                }
                if (extraInstruments.length > 0) {
                    setAllInstruments((prev) => {
                        const existingIds = new Set(prev.map((i) => i.id));
                        const additions = extraInstruments.filter((i) => !existingIds.has(i.id));
                        return additions.length > 0 ? [...prev, ...additions] : prev;
                    });
                }
            } catch {
                // Ignore abort or transient fetch errors
            } finally {
                if (!controller.signal.aborted) {
                    setLoadingWatchlists(false);
                }
            }
        };

        void loadWatchlists();
        return () => controller.abort();
    }, []);

    // Fetch user price alerts on mount
    useEffect(() => {
        const controller = new AbortController();
        setLoadingAlerts(true);

        const loadAlerts = async () => {
            try {
                const res = await fetch('/api/v1/alerts', {
                    headers: { Accept: 'application/json' },
                    credentials: 'same-origin',
                    signal: controller.signal,
                });
                if (!res.ok) return;

                const payload = (await res.json()) as ApiSuccessEnvelope<PriceAlertDto[]>;
                if (Array.isArray(payload.data)) {
                    setAlerts(payload.data);
                }
            } catch {
                // Ignore abort or transient fetch errors
            } finally {
                if (!controller.signal.aborted) {
                    setLoadingAlerts(false);
                }
            }
        };

        void loadAlerts();
        return () => controller.abort();
    }, []);

    // Fetch 24h/52w stats whenever selectedInstrument changes
    useEffect(() => {
        if (!selectedInstrument) {
            setInstrumentStats(null);
            return;
        }

        const controller = new AbortController();
        setLoadingStats(true);

        const loadStats = async () => {
            try {
                const res = await fetch(`/api/v1/instruments/${selectedInstrument.id}/stats`, {
                    headers: { Accept: 'application/json' },
                    credentials: 'same-origin',
                    signal: controller.signal,
                });
                if (!res.ok) return;

                const payload = (await res.json()) as ApiSuccessEnvelope<InstrumentStatsDto>;
                if (payload.success && payload.data) {
                    setInstrumentStats(payload.data);
                    if (payload.data.ticker_snapshot) {
                        const snap = payload.data.ticker_snapshot;
                        const key = snap.symbol.toUpperCase();
                        setTickerMap((prev) => (prev[key] ? prev : { ...prev, [key]: snap }));
                    }
                }
            } catch {
                // Ignore abort or transient fetch errors
            } finally {
                if (!controller.signal.aborted) {
                    setLoadingStats(false);
                }
            }
        };

        void loadStats();
        return () => controller.abort();
    }, [selectedInstrument?.id]);

    const fetchActiveTrades = useCallback(async (instrumentId: number, signal: AbortSignal) => {
        try {
            const res = await fetch(
                `/api/v1/trades?status=ACTIVE&instrument_id=${instrumentId}&include_targets=true&limit=50`,
                {
                    headers: { Accept: 'application/json' },
                    credentials: 'same-origin',
                    signal,
                },
            );
            if (!res.ok) return;

            const payload = (await res.json()) as ApiSuccessEnvelope<TradeSummaryDto[]>;
            if (!signal.aborted && currentInstrumentIdRef.current === instrumentId && Array.isArray(payload.data)) {
                setActiveTrades(payload.data);
            }
        } catch {
            // Ignore abort or transient fetch errors
        }
    }, []);

    // Fetch active trades for the selected instrument (aborted on symbol switch)
    useEffect(() => {
        if (tradeUpdateTimerRef.current !== null) {
            window.clearTimeout(tradeUpdateTimerRef.current);
            tradeUpdateTimerRef.current = null;
        }
        tradeUpdateAbortRef.current?.abort();
        tradeUpdateAbortRef.current = null;

        if (!selectedInstrument) {
            setActiveTrades([]);
            return;
        }

        const controller = new AbortController();
        setActiveTrades([]);
        void fetchActiveTrades(selectedInstrument.id, controller.signal);

        return () => controller.abort();
    }, [selectedInstrument?.id, fetchActiveTrades]);

    // Auto-clear toast
    useEffect(() => {
        if (!toastMessage) return;
        const timer = window.setTimeout(() => setToastMessage(null), 3000);
        return () => window.clearTimeout(timer);
    }, [toastMessage]);

    // Fetch initial candles whenever instrument or timeframe changes
    useEffect(() => {
        if (!selectedInstrument) return;

        const controller = new AbortController();
        setLoadingCandles(true);
        setErrorBanner(null);
        setLiveTick(null);
        setHasMoreOlder(true);
        setReplayActive(false);
        setReplayPlaying(false);
        setReplayPickMode(false);

        const loadInitialCandles = async () => {
            try {
                const res = await fetch(
                    `/api/v1/candles?instrument_id=${selectedInstrument.id}&tf=${encodeURIComponent(timeframe)}&limit=500`,
                    {
                        headers: { Accept: 'application/json' },
                        credentials: 'same-origin',
                        signal: controller.signal,
                    },
                );

                if (!res.ok) {
                    throw new Error(`Failed to fetch candles (${res.status})`);
                }

                const payload = (await res.json()) as ApiSuccessEnvelope<{
                    candles: RawCandleBar[];
                }>;

                const parsed = (payload.data?.candles ?? [])
                    .map(parseCandleBar)
                    .filter((bar): bar is CandleData => bar !== null)
                    .sort((a, b) => a.time - b.time);

                setCandles(parsed);
                setDatasetVersion((v) => v + 1);
                setHasMoreOlder(parsed.length >= 500);
            } catch (err) {
                if (err instanceof DOMException && err.name === 'AbortError') return;
                setErrorBanner(err instanceof Error ? err.message : 'Unable to load market candles.');
                setCandles([]);
                setDatasetVersion((v) => v + 1);
            } finally {
                if (!controller.signal.aborted) {
                    setLoadingCandles(false);
                }
            }
        };

        void loadInitialCandles();
        return () => controller.abort();
    }, [selectedInstrument?.id, timeframe]);

    useEffect(() => {
        loadingOlderRef.current = false;
        return () => {
            if (olderDebounceRef.current !== null) {
                window.clearTimeout(olderDebounceRef.current);
                olderDebounceRef.current = null;
            }
        };
    }, [selectedInstrument?.id, timeframe]);

    // Infinite scroll older bars handler
    const handleLoadMoreOlder = useCallback(
        async (oldestTime: number) => {
            if (!selectedInstrument || loadingOlderRef.current || loadingOlder || !hasMoreOlder) {
                return;
            }

            if (olderDebounceRef.current !== null) {
                window.clearTimeout(olderDebounceRef.current);
            }

            olderDebounceRef.current = window.setTimeout(() => {
                olderDebounceRef.current = null;
                if (!selectedInstrument || loadingOlderRef.current || !hasMoreOlder) return;

                loadingOlderRef.current = true;
                setLoadingOlder(true);

                void (async () => {
                    try {
                        const res = await fetch(
                            `/api/v1/candles?instrument_id=${selectedInstrument.id}&tf=${encodeURIComponent(timeframe)}&to=${oldestTime}&limit=500`,
                            {
                                headers: { Accept: 'application/json' },
                                credentials: 'same-origin',
                            },
                        );

                        if (!res.ok) return;
                        const payload = (await res.json()) as ApiSuccessEnvelope<{
                            candles: RawCandleBar[];
                        }>;

                        const olderBars = (payload.data?.candles ?? [])
                            .map(parseCandleBar)
                            .filter((bar): bar is CandleData => bar !== null && bar.time < oldestTime)
                            .sort((a, b) => a.time - b.time);

                        if (olderBars.length < 500) {
                            setHasMoreOlder(false);
                        }

                        if (olderBars.length > 0) {
                            setCandles((prev) => {
                                const existingTimes = new Set(prev.map((c) => c.time));
                                const uniqueOlder = olderBars.filter((c) => !existingTimes.has(c.time));
                                return uniqueOlder.length > 0 ? [...uniqueOlder, ...prev] : prev;
                            });
                            setDatasetVersion((v) => v + 1);
                        }
                    } finally {
                        loadingOlderRef.current = false;
                        setLoadingOlder(false);
                    }
                })();
            }, 250);
        },
        [selectedInstrument, timeframe, loadingOlder, hasMoreOlder],
    );

    // WebSocket connection with exponential backoff reconnect
    const currentSymbol = selectedInstrument?.ticker ?? null;
    const currentSymbolRef = useRef<string | null>(currentSymbol);
    const currentTfRef = useRef<ChartTimeframe>(timeframe);
    currentSymbolRef.current = currentSymbol;
    currentTfRef.current = timeframe;

    useEffect(() => {
        if (typeof window === 'undefined') return;

        let unmounted = false;
        let reconnectAttempt = 0;
        let reconnectTimer: number | null = null;

        const connect = () => {
            if (unmounted) return;
            setWsStatus('connecting');

            const wsProtocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
            const wsUrl = `${wsProtocol}//${window.location.host}/ws`;
            const socket = new WebSocket(wsUrl);
            wsRef.current = socket;

            socket.onopen = () => {
                if (unmounted) {
                    socket.close();
                    return;
                }
                reconnectAttempt = 0;
                setWsStatus('connected');

                const sym = currentSymbolRef.current;
                const tf = currentTfRef.current;
                if (sym) {
                    socket.send(JSON.stringify({ action: 'subscribe', channel: 'candle', symbol: sym, tf }));
                    activeSubRef.current = { symbol: sym, tf };
                }

                subscribedTickersRef.current.clear();
                for (const tickerSym of desiredTickerSymbolsRef.current) {
                    socket.send(JSON.stringify({ action: 'subscribe', channel: 'ticker', symbol: tickerSym }));
                    subscribedTickersRef.current.add(tickerSym);
                }
            };

            socket.onmessage = (event) => {
                if (typeof event.data !== 'string') return;
                try {
                    const raw = JSON.parse(event.data) as Record<string, unknown>;

                    // Distinguish candle ticks ('tf' in msg) vs ticker snapshots ('last_price' in msg && 'symbol' in msg)
                    if ('tf' in raw) {
                        const msg = raw as unknown as WsCandleMessage;
                        if (
                            msg.time === undefined ||
                            msg.open === undefined ||
                            msg.high === undefined ||
                            msg.low === undefined ||
                            msg.close === undefined ||
                            msg.volume === undefined
                        ) {
                            return;
                        }

                        if (
                            msg.symbol &&
                            currentSymbolRef.current &&
                            msg.symbol.toUpperCase() !== currentSymbolRef.current.toUpperCase()
                        ) {
                            return;
                        }
                        if (msg.tf && msg.tf !== currentTfRef.current) {
                            return;
                        }

                        const bar = parseCandleBar({
                            time: msg.time,
                            open: msg.open,
                            high: msg.high,
                            low: msg.low,
                            close: msg.close,
                            volume: msg.volume,
                            is_closed: msg.is_closed,
                        });
                        if (!bar) return;

                        // Update liveTick ONLY — avoids copying candles array & re-calling setData
                        if (!replayActiveRef.current) {
                            setLiveTick(bar);
                        }
                        return;
                    }

                    if (raw.type === 'alert' && typeof raw.id === 'string') {
                        const alertEvent = raw as unknown as TriggeredAlertEvent;
                        playAlertChime();
                        setAlertToasts((prev) => [alertEvent, ...prev].slice(0, 4));
                        setAlerts((prev) =>
                            prev.map((item) =>
                                item.id === alertEvent.id
                                    ? {
                                          ...item,
                                          triggered_at: alertEvent.triggered_at,
                                          triggered_price: alertEvent.triggered_price,
                                          is_active: item.is_repeating ? item.is_active : false,
                                      }
                                    : item,
                            ),
                        );
                        window.setTimeout(() => {
                            setAlertToasts((prev) =>
                                prev.filter(
                                    (t) => t.id !== alertEvent.id || t.triggered_at !== alertEvent.triggered_at,
                                ),
                            );
                        }, 8000);
                        return;
                    }

                    if (raw.type === 'trade_update') {
                        if (currentInstrumentIdRef.current === null) return;
                        if (tradeUpdateTimerRef.current !== null) {
                            window.clearTimeout(tradeUpdateTimerRef.current);
                        }
                        tradeUpdateTimerRef.current = window.setTimeout(() => {
                            tradeUpdateTimerRef.current = null;
                            const activeId = currentInstrumentIdRef.current;
                            if (activeId === null) return;
                            tradeUpdateAbortRef.current?.abort();
                            const controller = new AbortController();
                            tradeUpdateAbortRef.current = controller;
                            void fetchActiveTrades(activeId, controller.signal);
                        }, 250);
                        return;
                    }

                    if ('last_price' in raw && 'symbol' in raw && typeof raw.symbol === 'string') {
                        const snap = raw as unknown as TickerSnapshotDto;
                        const key = snap.symbol.toUpperCase();
                        setTickerMap((prev) => ({
                            ...prev,
                            [key]: snap,
                        }));
                    }
                } catch {
                    // Ignore malformed frames
                }
            };

            socket.onclose = () => {
                if (unmounted) return;
                setWsStatus('connecting');
                activeSubRef.current = null;
                subscribedTickersRef.current.clear();
                const delay = Math.min(15000, 500 * Math.pow(2, reconnectAttempt));
                reconnectAttempt += 1;
                reconnectTimer = window.setTimeout(connect, delay);
            };

            socket.onerror = () => {
                socket.close();
            };
        };

        connect();

        return () => {
            unmounted = true;
            if (reconnectTimer !== null) {
                window.clearTimeout(reconnectTimer);
            }
            if (tradeUpdateTimerRef.current !== null) {
                window.clearTimeout(tradeUpdateTimerRef.current);
                tradeUpdateTimerRef.current = null;
            }
            tradeUpdateAbortRef.current?.abort();
            tradeUpdateAbortRef.current = null;
            if (wsRef.current) {
                wsRef.current.close();
                wsRef.current = null;
            }
        };
    }, [fetchActiveTrades]);

    // Manage WebSocket subscription when symbol or timeframe changes
    useEffect(() => {
        const socket = wsRef.current;
        if (!socket || socket.readyState !== WebSocket.OPEN) return;

        const prevSub = activeSubRef.current;
        if (prevSub && (prevSub.symbol !== currentSymbol || prevSub.tf !== timeframe)) {
            socket.send(
                JSON.stringify({
                    action: 'unsubscribe',
                    channel: 'candle',
                    symbol: prevSub.symbol,
                    tf: prevSub.tf,
                }),
            );
            activeSubRef.current = null;
        }

        if (
            currentSymbol &&
            (!activeSubRef.current ||
                activeSubRef.current.symbol !== currentSymbol ||
                activeSubRef.current.tf !== timeframe)
        ) {
            socket.send(
                JSON.stringify({
                    action: 'subscribe',
                    channel: 'candle',
                    symbol: currentSymbol,
                    tf: timeframe,
                }),
            );
            activeSubRef.current = { symbol: currentSymbol, tf: timeframe };
        }
    }, [currentSymbol, timeframe]);

    // Sync ticker WebSocket subscriptions for active watchlist + selected symbol
    useEffect(() => {
        const socket = wsRef.current;
        if (!socket || socket.readyState !== WebSocket.OPEN) return;

        const nextSet = new Set(desiredTickerSymbols);
        for (const prevSym of subscribedTickersRef.current) {
            if (!nextSet.has(prevSym)) {
                socket.send(JSON.stringify({ action: 'unsubscribe', channel: 'ticker', symbol: prevSym }));
                subscribedTickersRef.current.delete(prevSym);
            }
        }

        for (const sym of nextSet) {
            if (!subscribedTickersRef.current.has(sym)) {
                socket.send(JSON.stringify({ action: 'subscribe', channel: 'ticker', symbol: sym }));
                subscribedTickersRef.current.add(sym);
            }
        }
    }, [desiredTickerSymbols]);

    // Indicator CRUD handlers
    const handleAddIndicator = useCallback((type: IndicatorType) => {
        const def = INDICATOR_REGISTRY[type];
        const newItem: LayoutIndicatorItem = {
            id:
                typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
                    ? crypto.randomUUID()
                    : `${type}-${Date.now()}`,
            indicator_type: type,
            pane_index: def.paneMode === 'overlay' ? 0 : 1,
            params: { ...def.defaultParams },
            style: { ...def.defaultStyle },
            sort_order: 0,
            is_visible: true,
        };

        setIndicators((prev) => normalizeIndicatorPaneIndices([...prev, { ...newItem, sort_order: prev.length }]));
    }, []);

    const handleUpdateIndicator = useCallback((id: string, patch: Partial<LayoutIndicatorItem>) => {
        setIndicators((prev) => prev.map((item) => (item.id === id ? { ...item, ...patch } : item)));
    }, []);

    const handleRemoveIndicator = useCallback((id: string) => {
        setIndicators((prev) => normalizeIndicatorPaneIndices(prev.filter((item) => item.id !== id)));
    }, []);

    const handleToggleIndicatorVisibility = useCallback((id: string) => {
        setIndicators((prev) =>
            prev.map((item) => (item.id === id ? { ...item, is_visible: !item.is_visible } : item)),
        );
    }, []);

    const handleEditIndicator = useCallback((_id: string) => {
        setIndicatorModalOpen(true);
    }, []);

    // Chart display settings handlers
    const handleChangeChartType = useCallback((chartType: ChartStyleType) => {
        setSettings((prev) => ({ ...prev, chartType }));
    }, []);

    const handleToggleVolume = useCallback(() => {
        setSettings((prev) => ({ ...prev, showVolume: !prev.showVolume }));
    }, []);

    const handleToggleGrid = useCallback(() => {
        setSettings((prev) => ({ ...prev, showGrid: !prev.showGrid }));
    }, []);

    const handleToggleMagnet = useCallback(() => {
        setSettings((prev) => ({ ...prev, magnetMode: !prev.magnetMode }));
    }, []);

    const handleToggleCountdown = useCallback(() => {
        setSettings((prev) => ({ ...prev, showCountdown: !prev.showCountdown }));
    }, []);

    const handleTogglePositions = useCallback(() => {
        setSettings((prev) => ({ ...prev, showPositions: !prev.showPositions }));
    }, []);

    const handleToggleLogScale = useCallback(() => {
        setSettings((prev) => ({
            ...prev,
            logScale: !prev.logScale,
            percentScale: false,
        }));
    }, []);

    const handleTogglePercentScale = useCallback(() => {
        setSettings((prev) => ({
            ...prev,
            percentScale: !prev.percentScale,
            logScale: false,
        }));
    }, []);

    const handleAutoScale = useCallback(() => {
        chartHandleRef.current?.resetPriceScale();
    }, []);

    const handleChangeTimezone = useCallback((timezone: string) => {
        setSettings((prev) => ({ ...prev, timezone }));
    }, []);

    const handleApplyDateRange = useCallback((preset: DateRangePreset) => {
        chartHandleRef.current?.applyDateRange(preset);
    }, []);

    const handleTakeScreenshot = useCallback(() => {
        if (!selectedInstrument) return;
        const canvas = chartHandleRef.current?.takeScreenshot();
        if (!canvas) {
            setErrorBanner('Chart canvas is not ready for screenshot.');
            return;
        }
        try {
            const link = document.createElement('a');
            link.download = `${selectedInstrument.ticker}_${timeframe}.png`;
            link.href = canvas.toDataURL('image/png');
            link.click();
            setToastMessage(`Saved ${selectedInstrument.ticker}_${timeframe}.png`);
        } catch {
            setErrorBanner('Unable to export chart screenshot.');
        }
    }, [selectedInstrument, timeframe]);

    const handleToggleFullscreen = useCallback(() => {
        if (typeof document === 'undefined') return;
        if (!document.fullscreenElement) {
            void document.documentElement.requestFullscreen?.();
        } else {
            void document.exitFullscreen?.();
        }
    }, []);

    // Layout management handlers
    const handleNewLayout = () => {
        setActiveLayoutId(null);
        setLayoutName('New Workspace');
        setIndicators([]);
        setSettings(parseChartLayoutSettings(null, getBrowserTimeZone()));
    };

    const handleLoadLayout = (layout: ChartLayoutDto) => {
        setActiveLayoutId(layout.id);
        setLayoutName(layout.name);
        setTimeframe(layout.timeframe);
        setIndicators(normalizeIndicatorPaneIndices(toLayoutIndicatorItems(layout.indicators)));
        setSettings(parseChartLayoutSettings(layout.settings, getBrowserTimeZone()));

        const targetInstrument = allInstruments.find((i) => i.id === layout.instrument_id);
        if (targetInstrument) {
            setSelectedInstrument(targetInstrument);
        }
        setToastMessage(`Loaded layout "${layout.name}"`);
    };

    const handleDeleteLayout = async (id: string) => {
        try {
            const res = await fetch(`/api/v1/layouts/${id}`, {
                method: 'DELETE',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
            });
            if (!res.ok) {
                throw new Error(`Failed to delete layout (${res.status})`);
            }

            setSavedLayouts((prev) => prev.filter((item) => item.id !== id));
            if (activeLayoutId === id) {
                setActiveLayoutId(null);
            }
            setToastMessage('Layout deleted');
        } catch (err) {
            setErrorBanner(err instanceof Error ? err.message : 'Unable to delete layout.');
        }
    };

    const handleSaveLayout = async () => {
        if (!selectedInstrument || savingLayout) return;

        const cleanName = layoutName.trim() || `${selectedInstrument.ticker} ${timeframe}`;
        setSavingLayout(true);
        setErrorBanner(null);

        const normalizedIndicators = normalizeIndicatorPaneIndices(indicators);
        const body = {
            name: cleanName,
            instrument_id: selectedInstrument.id,
            timeframe,
            settings: {
                theme: settings.theme,
                chartType: settings.chartType,
                logScale: settings.logScale,
                percentScale: settings.percentScale,
                showVolume: settings.showVolume,
                magnetMode: settings.magnetMode,
                showGrid: settings.showGrid,
                showCountdown: settings.showCountdown,
                showPositions: settings.showPositions,
                timezone: settings.timezone,
            },
            indicators: normalizedIndicators.map((ind, idx) => ({
                indicator_type: ind.indicator_type,
                pane_index: ind.pane_index,
                params: ind.params,
                style: ind.style,
                sort_order: idx,
                is_visible: ind.is_visible,
            })),
        };

        try {
            const url = activeLayoutId ? `/api/v1/layouts/${activeLayoutId}` : '/api/v1/layouts';
            const method = activeLayoutId ? 'PUT' : 'POST';

            const res = await fetch(url, {
                method,
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
                body: JSON.stringify(body),
            });

            if (!res.ok) {
                throw new Error(`Failed to save layout (${res.status})`);
            }

            const payload = (await res.json()) as ApiSuccessEnvelope<{
                layout: ChartLayoutDto;
            }>;

            const saved = payload.data?.layout;
            if (saved) {
                setActiveLayoutId(saved.id);
                setLayoutName(saved.name);
                setIndicators(normalizeIndicatorPaneIndices(toLayoutIndicatorItems(saved.indicators)));
                setSavedLayouts((prev) => {
                    const exists = prev.some((item) => item.id === saved.id);
                    return exists ? prev.map((item) => (item.id === saved.id ? saved : item)) : [saved, ...prev];
                });
                setToastMessage(`Saved "${saved.name}"`);
            }
        } catch (err) {
            setErrorBanner(err instanceof Error ? err.message : 'Unable to save layout.');
        } finally {
            setSavingLayout(false);
        }
    };

    // Watchlist CRUD handlers
    const applyUpdatedWatchlist = useCallback((updated: WatchlistDto) => {
        setWatchlists((prev) => prev.map((wl) => (wl.id === updated.id ? updated : wl)));
        const seededTickers: Record<string, TickerSnapshotDto> = {};
        const extraInstruments: InstrumentDto[] = [];
        for (const item of updated.items) {
            extraInstruments.push(item.instrument);
            if (item.ticker_snapshot) {
                seededTickers[item.instrument.ticker.toUpperCase()] = item.ticker_snapshot;
            }
        }
        if (Object.keys(seededTickers).length > 0) {
            setTickerMap((prev) => ({ ...seededTickers, ...prev }));
        }
        if (extraInstruments.length > 0) {
            setAllInstruments((prev) => {
                const existingIds = new Set(prev.map((i) => i.id));
                const additions = extraInstruments.filter((i) => !existingIds.has(i.id));
                return additions.length > 0 ? [...prev, ...additions] : prev;
            });
        }
    }, []);

    const handleCreateWatchlist = useCallback(async (name: string, color: WatchlistColor) => {
        try {
            const res = await fetch('/api/v1/watchlists', {
                method: 'POST',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
                body: JSON.stringify({ name, color }),
            });
            if (!res.ok) {
                throw new Error(`Failed to create watchlist (${res.status})`);
            }
            const payload = (await res.json()) as ApiSuccessEnvelope<{ watchlist: WatchlistDto }>;
            if (payload.data?.watchlist) {
                const created = payload.data.watchlist;
                setWatchlists((prev) => [...prev, created]);
                setActiveWatchlistId(created.id);
                setToastMessage(`Created watchlist "${created.name}"`);
            }
        } catch (err) {
            setErrorBanner(err instanceof Error ? err.message : 'Unable to create watchlist.');
        }
    }, []);

    const handleDeleteWatchlist = useCallback(
        async (id: string) => {
            try {
                const res = await fetch(`/api/v1/watchlists/${id}`, {
                    method: 'DELETE',
                    headers: getCsrfHeaders(),
                    credentials: 'same-origin',
                });
                if (!res.ok) {
                    throw new Error(`Failed to delete watchlist (${res.status})`);
                }
                setWatchlists((prev) => {
                    const next = prev.filter((wl) => wl.id !== id);
                    if (activeWatchlistId === id) {
                        const fallback = next.find((wl) => wl.is_default) ?? next[0] ?? null;
                        setActiveWatchlistId(fallback?.id ?? null);
                    }
                    return next;
                });
                setToastMessage('Watchlist deleted');
            } catch (err) {
                setErrorBanner(err instanceof Error ? err.message : 'Unable to delete watchlist.');
            }
        },
        [activeWatchlistId],
    );

    const handleAddSymbolToWatchlist = useCallback(
        async (inst: InstrumentDto) => {
            if (!activeWatchlist) return;
            try {
                const res = await fetch(`/api/v1/watchlists/${activeWatchlist.id}/items`, {
                    method: 'POST',
                    headers: getCsrfHeaders(),
                    credentials: 'same-origin',
                    body: JSON.stringify({ instrument_id: inst.id }),
                });
                if (!res.ok) {
                    throw new Error(`Failed to add ${inst.ticker} (${res.status})`);
                }
                const payload = (await res.json()) as ApiSuccessEnvelope<{ watchlist: WatchlistDto }>;
                if (payload.data?.watchlist) {
                    applyUpdatedWatchlist(payload.data.watchlist);
                    setToastMessage(`Added ${inst.ticker} to ${activeWatchlist.name}`);
                }
                setAllInstruments((prev) => (prev.some((i) => i.id === inst.id) ? prev : [...prev, inst]));
            } catch (err) {
                setErrorBanner(err instanceof Error ? err.message : 'Unable to add symbol to watchlist.');
            }
        },
        [activeWatchlist, applyUpdatedWatchlist],
    );

    const handleRemoveWatchlistItem = useCallback(
        async (watchlistId: string, instrumentId: number) => {
            try {
                const res = await fetch(`/api/v1/watchlists/${watchlistId}/items/${instrumentId}`, {
                    method: 'DELETE',
                    headers: getCsrfHeaders(),
                    credentials: 'same-origin',
                });
                if (!res.ok) {
                    throw new Error(`Failed to remove item (${res.status})`);
                }
                const payload = (await res.json()) as ApiSuccessEnvelope<{ watchlist: WatchlistDto }>;
                if (payload.data?.watchlist) {
                    applyUpdatedWatchlist(payload.data.watchlist);
                }
            } catch (err) {
                setErrorBanner(err instanceof Error ? err.message : 'Unable to remove watchlist item.');
            }
        },
        [applyUpdatedWatchlist],
    );

    const activeWatchlistItemIds = useMemo(
        () => new Set((activeWatchlist?.items ?? []).map((item) => item.instrument_id)),
        [activeWatchlist],
    );

    const activeIndicatorCount = useMemo(() => indicators.filter((ind) => ind.is_visible).length, [indicators]);
    const activeAlertCount = useMemo(() => alerts.filter((a) => a.is_active).length, [alerts]);
    const activePositionCount = useMemo(
        () => (selectedInstrument ? getVisibleActiveTrades(activeTrades, selectedInstrument.id).length : 0),
        [activeTrades, selectedInstrument],
    );

    const currentPriceForAlert = useMemo(() => {
        if (liveTick) return liveTick.close;
        const lastBar = candles[candles.length - 1];
        if (lastBar) return lastBar.close;
        if (selectedInstrument) {
            const snap = tickerMap[selectedInstrument.ticker.toUpperCase()];
            if (snap) {
                const parsed = Number(snap.last_price);
                if (Number.isFinite(parsed)) return parsed;
            }
        }
        return null;
    }, [liveTick, candles, selectedInstrument, tickerMap]);

    // Bar Replay playback timer
    useEffect(() => {
        if (!replayActive || !replayPlaying) return;
        const intervalMs = Math.max(80, Math.round(1000 / replaySpeed));
        const timer = window.setInterval(() => {
            setReplayIndex((prev) => {
                if (prev >= candles.length - 1) {
                    setReplayPlaying(false);
                    return prev;
                }
                setReplayVersionOffset((v) => v + 1);
                return prev + 1;
            });
        }, intervalMs);
        return () => window.clearInterval(timer);
    }, [replayActive, replayPlaying, replaySpeed, candles.length]);

    const handleExitReplay = useCallback(() => {
        setReplayActive(false);
        setReplayPlaying(false);
        setReplayPickMode(false);
        setReplayVersionOffset((v) => v + 1);
    }, []);

    const handleToggleReplay = useCallback(() => {
        if (replayActive) {
            handleExitReplay();
            return;
        }
        if (candles.length === 0) {
            setErrorBanner('Wait for candles to load before starting Bar Replay.');
            return;
        }
        const defaultIdx = Math.max(0, Math.min(candles.length - 1, Math.floor(candles.length * 0.75)));
        setReplayIndex(defaultIdx);
        setReplayActive(true);
        setReplayPlaying(false);
        setReplayPickMode(true);
        setReplayVersionOffset((v) => v + 1);
    }, [replayActive, candles.length, handleExitReplay]);

    const handlePickReplayTime = useCallback(
        (time: number) => {
            if (candles.length === 0) return;
            let idx = candles.findIndex((c) => c.time >= time);
            if (idx === -1) idx = candles.length - 1;
            setReplayIndex(Math.max(0, idx));
            setReplayPickMode(false);
            setReplayPlaying(false);
            setReplayVersionOffset((v) => v + 1);
        },
        [candles],
    );

    const handleStepForwardReplay = useCallback(() => {
        setReplayIndex((prev) => {
            if (prev >= candles.length - 1) return prev;
            setReplayVersionOffset((v) => v + 1);
            return prev + 1;
        });
    }, [candles.length]);

    // Price Alerts CRUD handlers
    const handleSaveAlert = useCallback(async (payload: AlertFormPayload, editingId?: string) => {
        const url = editingId ? `/api/v1/alerts/${editingId}` : '/api/v1/alerts';
        const method = editingId ? 'PUT' : 'POST';
        const res = await fetch(url, {
            method,
            headers: getCsrfHeaders(),
            credentials: 'same-origin',
            body: JSON.stringify(payload),
        });

        if (!res.ok) {
            throw new Error(`Failed to save alert (${res.status})`);
        }

        const envelope = (await res.json()) as ApiSuccessEnvelope<PriceAlertDto>;
        if (envelope.data) {
            const saved = envelope.data;
            setAlerts((prev) => {
                const exists = prev.some((a) => a.id === saved.id);
                return exists ? prev.map((a) => (a.id === saved.id ? saved : a)) : [saved, ...prev];
            });
            setToastMessage(editingId ? 'Price alert updated' : 'Price alert created');
        }
    }, []);

    const handleToggleAlert = useCallback(async (alert: PriceAlertDto) => {
        try {
            const res = await fetch(`/api/v1/alerts/${alert.id}`, {
                method: 'PUT',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
                body: JSON.stringify({ is_active: !alert.is_active }),
            });
            if (!res.ok) {
                throw new Error(`Failed to update alert (${res.status})`);
            }
            const envelope = (await res.json()) as ApiSuccessEnvelope<PriceAlertDto>;
            if (envelope.data) {
                const updated = envelope.data;
                setAlerts((prev) => prev.map((a) => (a.id === updated.id ? updated : a)));
            }
        } catch (err) {
            setErrorBanner(err instanceof Error ? err.message : 'Unable to update alert.');
        }
    }, []);

    const handleDeleteAlert = useCallback(async (id: string) => {
        try {
            const res = await fetch(`/api/v1/alerts/${id}`, {
                method: 'DELETE',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
            });
            if (!res.ok) {
                throw new Error(`Failed to delete alert (${res.status})`);
            }
            setAlerts((prev) => prev.filter((a) => a.id !== id));
            setToastMessage('Alert deleted');
        } catch (err) {
            setErrorBanner(err instanceof Error ? err.message : 'Unable to delete alert.');
        }
    }, []);

    const topBar = (
        <TopToolbar
            selectedInstrument={selectedInstrument}
            hasInstruments={allInstruments.length > 0}
            timeframe={timeframe}
            chartType={settings.chartType}
            activeIndicatorCount={activeIndicatorCount}
            showVolume={settings.showVolume}
            showGrid={settings.showGrid}
            magnetMode={settings.magnetMode}
            showCountdown={settings.showCountdown}
            showPositions={settings.showPositions}
            layoutName={layoutName}
            savedLayouts={savedLayouts}
            activeLayoutId={activeLayoutId}
            savingLayout={savingLayout}
            wsStatus={wsStatus}
            isFullscreen={isFullscreen}
            rightPanelOpen={rightPanelOpen}
            replayActive={replayActive}
            activeAlertCount={activeAlertCount}
            activePositionCount={activePositionCount}
            onOpenDrawer={() => setDrawerOpen(true)}
            onOpenSymbolModal={() => setSymbolModalOpen(true)}
            onChangeTimeframe={setTimeframe}
            onChangeChartType={handleChangeChartType}
            onOpenIndicatorModal={() => setIndicatorModalOpen(true)}
            onOpenAlertModal={() => {
                setEditingAlert(null);
                setAlertModalOpen(true);
            }}
            onToggleReplay={handleToggleReplay}
            onToggleVolume={handleToggleVolume}
            onToggleGrid={handleToggleGrid}
            onToggleMagnet={handleToggleMagnet}
            onToggleCountdown={handleToggleCountdown}
            onTogglePositions={handleTogglePositions}
            onChangeLayoutName={setLayoutName}
            onNewLayout={handleNewLayout}
            onLoadLayout={handleLoadLayout}
            onDeleteLayout={(id) => void handleDeleteLayout(id)}
            onSaveLayout={() => void handleSaveLayout()}
            onTakeScreenshot={handleTakeScreenshot}
            onToggleFullscreen={handleToggleFullscreen}
            onToggleRightPanel={() => setRightPanelOpen((prev) => !prev)}
        />
    );

    const bottomBar = (
        <BottomBar
            timezone={settings.timezone}
            scaleMode={scaleMode}
            onApplyDateRange={handleApplyDateRange}
            onChangeTimezone={handleChangeTimezone}
            onTogglePercentScale={handleTogglePercentScale}
            onToggleLogScale={handleToggleLogScale}
            onAutoScale={handleAutoScale}
        />
    );

    return (
        <TerminalShell
            drawerOpen={drawerOpen}
            onCloseDrawer={() => setDrawerOpen(false)}
            topBar={topBar}
            bottomBar={bottomBar}
        >
            <Head title={selectedInstrument ? `${selectedInstrument.ticker} · Chart Terminal` : 'Chart Terminal'} />
            <h1 className="sr-only">Chart Terminal</h1>

            {/* Floating Toast / Error Feedback */}
            {(toastMessage || errorBanner || alertToasts.length > 0) && (
                <div className="pointer-events-none absolute right-4 top-3 z-30 flex flex-col items-end gap-2">
                    {alertToasts.map((evt) => (
                        <div
                            key={`${evt.id}:${evt.triggered_at}`}
                            role="status"
                            aria-live="assertive"
                            className="pointer-events-auto flex max-w-xs items-start gap-2.5 rounded-xl border border-amber-400/40 bg-[rgba(11,12,16,0.94)] px-3.5 py-2.5 text-xs shadow-(--shadow-floating) backdrop-blur-md"
                        >
                            <span className="mt-0.5 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-amber-500/20 text-amber-300">
                                <BellIcon className="h-3.5 w-3.5" />
                            </span>
                            <div className="min-w-0 flex-1">
                                <p className="font-semibold text-fg-primary">{evt.ticker} Alert Triggered</p>
                                <p className="tabular-metric mt-0.5 font-mono text-[11px] text-amber-200">
                                    Hit{' '}
                                    {Number(evt.triggered_price).toLocaleString('en-US', { maximumFractionDigits: 8 })}{' '}
                                    (Target:{' '}
                                    {Number(evt.target_price).toLocaleString('en-US', { maximumFractionDigits: 8 })})
                                </p>
                                {evt.message && (
                                    <p className="mt-0.5 truncate text-[11px] text-fg-muted">{evt.message}</p>
                                )}
                            </div>
                            <button
                                type="button"
                                onClick={() =>
                                    setAlertToasts((prev) =>
                                        prev.filter((t) => !(t.id === evt.id && t.triggered_at === evt.triggered_at)),
                                    )
                                }
                                aria-label="Dismiss alert notification"
                                className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-fg-muted hover:text-fg-primary"
                            >
                                <CloseIcon className="h-3.5 w-3.5" />
                            </button>
                        </div>
                    ))}
                    {toastMessage && (
                        <div
                            aria-live="polite"
                            className="pointer-events-auto flex items-center gap-2 rounded-lg border border-[rgba(34,229,139,0.28)] bg-[rgba(11,12,16,0.92)] px-3 py-2 text-xs font-medium text-success-text shadow-(--shadow-elevated) backdrop-blur-md"
                        >
                            <CheckCircleIcon className="h-3.5 w-3.5 shrink-0" />
                            <span>{toastMessage}</span>
                        </div>
                    )}
                    {errorBanner && (
                        <div
                            role="alert"
                            className="pointer-events-auto flex items-center gap-2 rounded-lg border border-[rgba(244,63,94,0.32)] bg-[rgba(11,12,16,0.92)] px-3 py-2 text-xs font-medium text-danger-text shadow-(--shadow-elevated) backdrop-blur-md"
                        >
                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                            <span>{errorBanner}</span>
                            <button
                                type="button"
                                onClick={() => setErrorBanner(null)}
                                className="ml-1 text-fg-muted hover:text-fg-primary"
                                aria-label="Dismiss error"
                            >
                                ×
                            </button>
                        </div>
                    )}
                </div>
            )}

            {/* Left Drawing Rail + Main Chart Canvas + Docked Right Panel */}
            <div className="flex min-h-0 flex-1 overflow-hidden">
                {selectedInstrument && (
                    <LeftDrawingRail
                        activeTool={drawingStore.activeTool}
                        magnetMode={settings.magnetMode}
                        isLockedAll={drawingStore.isLockedAll}
                        isHiddenAll={drawingStore.isHiddenAll}
                        canUndo={drawingStore.canUndo}
                        canRedo={drawingStore.canRedo}
                        hasDrawings={drawingStore.drawings.length > 0}
                        onSelectTool={drawingStore.setActiveTool}
                        onToggleMagnet={handleToggleMagnet}
                        onToggleLockAll={() => drawingStore.setIsLockedAll((prev) => !prev)}
                        onToggleHideAll={() => drawingStore.setIsHiddenAll((prev) => !prev)}
                        onUndo={() => void drawingStore.undo()}
                        onRedo={() => void drawingStore.redo()}
                        onClearAll={() => void drawingStore.clearAllDrawings()}
                    />
                )}

                {selectedInstrument ? (
                    <div className="relative h-full min-w-0 flex-1">
                        <TradingChart
                            ref={chartHandleRef}
                            instrument={selectedInstrument}
                            timeframe={timeframe}
                            candles={displayedCandles}
                            datasetVersion={effectiveDatasetVersion}
                            liveTick={displayedLiveTick}
                            chartType={settings.chartType}
                            scaleMode={scaleMode}
                            showVolume={settings.showVolume}
                            magnetMode={settings.magnetMode}
                            showGrid={settings.showGrid}
                            showCountdown={settings.showCountdown}
                            timezone={settings.timezone}
                            indicators={indicators}
                            indicatorOutputs={indicatorOutputs}
                            loading={loadingCandles}
                            loadingOlder={loadingOlder}
                            hasMoreOlder={hasMoreOlder && !replayActive}
                            drawings={drawingStore.drawings}
                            activeTool={drawingStore.activeTool}
                            selectedDrawingId={drawingStore.selectedDrawingId}
                            isLockedAll={drawingStore.isLockedAll}
                            isHiddenAll={drawingStore.isHiddenAll}
                            alerts={alerts}
                            activeTrades={activeTrades}
                            showPositions={settings.showPositions}
                            replayActive={replayActive}
                            replayPickMode={replayActive && replayPickMode}
                            onPickReplayTime={handlePickReplayTime}
                            onSelectTool={drawingStore.setActiveTool}
                            onSelectDrawing={drawingStore.setSelectedDrawingId}
                            onCreateDrawing={drawingStore.createDrawing}
                            onUpdateDrawing={drawingStore.updateDrawing}
                            onDeleteDrawing={(id) => void drawingStore.deleteDrawing(id)}
                            onLoadMoreOlder={handleLoadMoreOlder}
                            onToggleIndicatorVisibility={handleToggleIndicatorVisibility}
                            onEditIndicator={handleEditIndicator}
                            onRemoveIndicator={handleRemoveIndicator}
                        />

                        {replayActive && (
                            <ReplayControlBar
                                isPlaying={replayPlaying}
                                isPickingCutPoint={replayPickMode}
                                speed={replaySpeed}
                                currentIndex={replayIndex}
                                totalBars={candles.length}
                                currentTimestamp={candles[replayIndex]?.time ?? null}
                                timezone={settings.timezone}
                                onTogglePlay={() => setReplayPlaying((prev) => !prev)}
                                onStepForward={handleStepForwardReplay}
                                onChangeSpeed={setReplaySpeed}
                                onTogglePickMode={() => setReplayPickMode((prev) => !prev)}
                                onExit={handleExitReplay}
                            />
                        )}
                    </div>
                ) : (
                    <div className="flex h-full min-w-0 flex-1 flex-col items-center justify-center p-8 text-center">
                        <p className="text-base font-semibold text-fg-primary">No Active Instruments Available</p>
                        <p className="mt-1 text-sm text-fg-muted">
                            Seed or activate at least one trading instrument to launch the chart terminal.
                        </p>
                    </div>
                )}

                <RightPanel
                    open={rightPanelOpen}
                    onToggleOpen={() => setRightPanelOpen((prev) => !prev)}
                    onClose={() => setRightPanelOpen(false)}
                    watchlists={watchlists}
                    activeWatchlist={activeWatchlist}
                    loadingWatchlists={loadingWatchlists}
                    selectedInstrument={selectedInstrument}
                    instrumentStats={instrumentStats}
                    loadingStats={loadingStats}
                    tickerMap={tickerMap}
                    alerts={alerts}
                    instruments={allInstruments}
                    loadingAlerts={loadingAlerts}
                    onSelectWatchlist={setActiveWatchlistId}
                    onCreateWatchlist={handleCreateWatchlist}
                    onDeleteWatchlist={handleDeleteWatchlist}
                    onOpenAddSymbol={() => setAddSymbolModalOpen(true)}
                    onSelectInstrument={(inst) => {
                        setSelectedInstrument(inst);
                        if (typeof window !== 'undefined' && window.innerWidth < 768) {
                            setRightPanelOpen(false);
                        }
                    }}
                    onRemoveItem={(watchlistId, instrumentId) =>
                        void handleRemoveWatchlistItem(watchlistId, instrumentId)
                    }
                    onCreateAlert={() => {
                        setEditingAlert(null);
                        setAlertModalOpen(true);
                    }}
                    onEditAlert={(alert) => {
                        setEditingAlert(alert);
                        setAlertModalOpen(true);
                    }}
                    onToggleAlert={handleToggleAlert}
                    onDeleteAlert={handleDeleteAlert}
                />
            </div>

            <SymbolSearchModal
                open={symbolModalOpen}
                initialInstruments={allInstruments}
                selectedInstrumentId={selectedInstrument?.id ?? null}
                includeAll={true}
                onClose={() => setSymbolModalOpen(false)}
                onSelect={(inst) => setSelectedInstrument(inst)}
            />

            <SymbolSearchModal
                open={addSymbolModalOpen}
                initialInstruments={allInstruments}
                selectedInstrumentId={selectedInstrument?.id ?? null}
                includeAll={true}
                title="Add Symbol to Watchlist"
                actionLabel="+ Add"
                existingInstrumentIds={activeWatchlistItemIds}
                onClose={() => setAddSymbolModalOpen(false)}
                onSelect={(inst) => void handleAddSymbolToWatchlist(inst)}
            />

            <IndicatorModal
                open={indicatorModalOpen}
                indicators={indicators}
                onClose={() => setIndicatorModalOpen(false)}
                onAdd={handleAddIndicator}
                onUpdate={handleUpdateIndicator}
                onRemove={handleRemoveIndicator}
            />

            <AlertModal
                open={alertModalOpen}
                instrument={selectedInstrument}
                defaultPrice={currentPriceForAlert}
                editingAlert={editingAlert}
                onClose={() => {
                    setAlertModalOpen(false);
                    setEditingAlert(null);
                }}
                onSubmit={handleSaveAlert}
            />
        </TerminalShell>
    );
}
