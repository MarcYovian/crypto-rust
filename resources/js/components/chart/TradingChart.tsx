import { forwardRef, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react';
import {
    AreaSeries,
    BarSeries,
    BaselineSeries,
    CandlestickSeries,
    ColorType,
    CrosshairMode,
    HistogramSeries,
    LineSeries,
    LineStyle,
    PriceScaleMode,
    createChart,
    createSeriesMarkers,
} from 'lightweight-charts';
import type {
    AreaData,
    BarData,
    BaselineData,
    CandlestickData,
    HistogramData,
    IChartApi,
    IPriceLine,
    ISeriesApi,
    ISeriesMarkersPluginApi,
    LineData,
    LineWidth,
    TickMarkType,
    Time,
    UTCTimestamp,
} from 'lightweight-charts';
import { ClockIcon, EyeIcon, EyeOffIcon, SlidersIcon, TrashIcon } from '@/components/Icons';
import DrawingToolbar from '@/components/chart/DrawingToolbar';
import { PositionZonePrimitive } from '@/lib/chart/PositionZonePrimitive';
import { buildEntryLineTitle, buildPositionMarkers, buildPositionOverlays } from '@/lib/chart/positionLines';
import {
    computeRangeBounds,
    formatCompactVolume,
    formatCountdown,
    formatTickMarkInTz,
    formatTimestampInTz,
    getTimeframeSeconds,
    nextHeikinAshiBar,
    toHeikinAshi,
} from '@/lib/chart/transforms';
import { DrawingPrimitive, hitTestDrawings } from '@/lib/drawings/DrawingPrimitive';
import { getDefaultStyleForTool, isSinglePointTool } from '@/lib/drawings/types';
import type { DrawingDraft } from '@/lib/drawings/types';
import type { CreateDrawingInput, UpdateDrawingPatch } from '@/lib/drawings/useDrawingStore';
import { INDICATOR_REGISTRY } from '@/lib/indicators/registry';
import type { CandleData, ComputedIndicatorOutput, LayoutIndicatorItem } from '@/lib/indicators/types';
import type {
    ChartDrawingDto,
    ChartStyleType,
    ChartTimeframe,
    DateRangePreset,
    DrawingPoint,
    DrawingStyle,
    DrawingToolType,
    InstrumentDto,
    PriceAlertDto,
    ScaleMode,
    TradeSummaryDto,
} from '@/types';

export interface TradingChartHandle {
    takeScreenshot: () => HTMLCanvasElement | null;
    applyDateRange: (preset: DateRangePreset) => void;
    fitContent: () => void;
    resetPriceScale: () => void;
}

export interface TradingChartProps {
    instrument: InstrumentDto;
    timeframe: ChartTimeframe;
    candles: CandleData[];
    datasetVersion: number;
    liveTick: CandleData | null;
    chartType: ChartStyleType;
    scaleMode: ScaleMode;
    showVolume: boolean;
    magnetMode: boolean;
    showGrid: boolean;
    showCountdown: boolean;
    timezone: string;
    indicators: LayoutIndicatorItem[];
    indicatorOutputs: ComputedIndicatorOutput[];
    loading: boolean;
    loadingOlder: boolean;
    hasMoreOlder: boolean;
    drawings: ChartDrawingDto[];
    activeTool: DrawingToolType;
    selectedDrawingId: string | null;
    isLockedAll: boolean;
    isHiddenAll: boolean;
    alerts?: PriceAlertDto[];
    activeTrades?: TradeSummaryDto[];
    showPositions?: boolean;
    replayActive?: boolean;
    replayPickMode?: boolean;
    onPickReplayTime?: (time: number) => void;
    onSelectTool: (tool: DrawingToolType) => void;
    onSelectDrawing: (id: string | null) => void;
    onCreateDrawing: (input: CreateDrawingInput) => Promise<ChartDrawingDto | null>;
    onUpdateDrawing: (
        id: string,
        patch: UpdateDrawingPatch,
        options?: { immediate?: boolean; pushUndo?: boolean; prevSnapshot?: ChartDrawingDto },
    ) => void;
    onDeleteDrawing: (id: string) => void;
    onLoadMoreOlder: (oldestTime: number) => Promise<void>;
    onToggleIndicatorVisibility: (id: string) => void;
    onEditIndicator: (id: string) => void;
    onRemoveIndicator: (id: string) => void;
}

type MainSeriesApi =
    | ISeriesApi<'Candlestick', Time>
    | ISeriesApi<'Bar', Time>
    | ISeriesApi<'Line', Time>
    | ISeriesApi<'Area', Time>
    | ISeriesApi<'Baseline', Time>;

type ManagedIndicatorSeriesEntry = {
    series: ISeriesApi<'Line' | 'Histogram', Time>;
    paneIndex: number;
    seriesType: 'line' | 'histogram';
};

function toUtcTime(epochSeconds: number): UTCTimestamp {
    return epochSeconds as UTCTimestamp;
}

function formatPrice(value: number, scale: number): string {
    if (!Number.isFinite(value)) return '—';
    const safeScale = Math.max(0, Math.min(8, scale));
    return value.toLocaleString('en-US', {
        minimumFractionDigits: safeScale,
        maximumFractionDigits: safeScale,
    });
}

function formatVolume(value: number, scale: number): string {
    if (!Number.isFinite(value)) return '—';
    const safeScale = Math.max(0, Math.min(4, scale));
    return value.toLocaleString('en-US', {
        minimumFractionDigits: 0,
        maximumFractionDigits: safeScale,
    });
}

function getPriceFormat(instrument: InstrumentDto) {
    const parsedTickSize = instrument.tick_size != null ? Number(instrument.tick_size) : NaN;
    const hasValidTickSize = Number.isFinite(parsedTickSize) && parsedTickSize > 0;
    const tickDecimals =
        hasValidTickSize && instrument.tick_size?.includes('.')
            ? instrument.tick_size.split('.')[1].replace(/0+$/, '').length
            : 0;
    const scale = Math.max(0, Math.min(8, Math.max(instrument.price_scale, tickDecimals)));
    const minMove = hasValidTickSize ? parsedTickSize : Number((1 / Math.pow(10, scale)).toFixed(scale));

    return {
        type: 'price' as const,
        precision: scale,
        minMove,
    };
}

function computeBaselinePrice(bars: CandleData[]): number {
    if (bars.length === 0) return 0;
    const midIdx = Math.floor(bars.length / 2);
    return bars[midIdx]?.close ?? bars[0].close;
}

function createMainSeries(
    chart: IChartApi,
    chartType: ChartStyleType,
    instrument: InstrumentDto,
    baselinePrice: number,
): MainSeriesApi {
    const priceFormat = getPriceFormat(instrument);

    switch (chartType) {
        case 'hollow':
            return chart.addSeries(
                CandlestickSeries,
                {
                    upColor: 'rgba(11, 12, 16, 0)',
                    downColor: '#F43F5E',
                    borderUpColor: '#22E58B',
                    borderDownColor: '#F43F5E',
                    wickUpColor: '#22E58B',
                    wickDownColor: '#F43F5E',
                    priceFormat,
                },
                0,
            );
        case 'bar':
            return chart.addSeries(
                BarSeries,
                {
                    upColor: '#22E58B',
                    downColor: '#F43F5E',
                    thinBars: false,
                    priceFormat,
                },
                0,
            );
        case 'line':
            return chart.addSeries(
                LineSeries,
                {
                    color: '#9B82FF',
                    lineWidth: 2,
                    priceFormat,
                },
                0,
            );
        case 'area':
            return chart.addSeries(
                AreaSeries,
                {
                    lineColor: '#9B82FF',
                    topColor: 'rgba(124, 92, 255, 0.30)',
                    bottomColor: 'rgba(124, 92, 255, 0.0)',
                    lineWidth: 2,
                    priceFormat,
                },
                0,
            );
        case 'baseline':
            return chart.addSeries(
                BaselineSeries,
                {
                    baseValue: { type: 'price', price: baselinePrice },
                    topLineColor: '#22E58B',
                    topFillColor1: 'rgba(34, 229, 139, 0.24)',
                    topFillColor2: 'rgba(34, 229, 139, 0.02)',
                    bottomLineColor: '#F43F5E',
                    bottomFillColor1: 'rgba(244, 63, 94, 0.02)',
                    bottomFillColor2: 'rgba(244, 63, 94, 0.24)',
                    lineWidth: 2,
                    priceFormat,
                },
                0,
            );
        case 'heikin_ashi':
        case 'candlestick':
        default:
            return chart.addSeries(
                CandlestickSeries,
                {
                    upColor: '#22E58B',
                    downColor: '#F43F5E',
                    borderUpColor: '#22E58B',
                    borderDownColor: '#F43F5E',
                    wickUpColor: '#22E58B',
                    wickDownColor: '#F43F5E',
                    priceFormat,
                },
                0,
            );
    }
}

function setMainSeriesData(series: MainSeriesApi, chartType: ChartStyleType, bars: CandleData[]): void {
    switch (chartType) {
        case 'candlestick':
        case 'hollow':
        case 'heikin_ashi': {
            const source = chartType === 'heikin_ashi' ? toHeikinAshi(bars) : bars;
            const formatted: CandlestickData<Time>[] = source.map((bar) => ({
                time: toUtcTime(bar.time),
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
            }));
            (series as ISeriesApi<'Candlestick', Time>).setData(formatted);
            break;
        }
        case 'bar': {
            const formatted: BarData<Time>[] = bars.map((bar) => ({
                time: toUtcTime(bar.time),
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
            }));
            (series as ISeriesApi<'Bar', Time>).setData(formatted);
            break;
        }
        case 'line': {
            const formatted: LineData<Time>[] = bars.map((bar) => ({
                time: toUtcTime(bar.time),
                value: bar.close,
            }));
            (series as ISeriesApi<'Line', Time>).setData(formatted);
            break;
        }
        case 'area': {
            const formatted: AreaData<Time>[] = bars.map((bar) => ({
                time: toUtcTime(bar.time),
                value: bar.close,
            }));
            (series as ISeriesApi<'Area', Time>).setData(formatted);
            break;
        }
        case 'baseline': {
            const formatted: BaselineData<Time>[] = bars.map((bar) => ({
                time: toUtcTime(bar.time),
                value: bar.close,
            }));
            (series as ISeriesApi<'Baseline', Time>).setData(formatted);
            break;
        }
    }
}

function updateMainSeriesBar(series: MainSeriesApi, chartType: ChartStyleType, bar: CandleData): void {
    switch (chartType) {
        case 'candlestick':
        case 'hollow':
        case 'heikin_ashi':
            (series as ISeriesApi<'Candlestick', Time>).update({
                time: toUtcTime(bar.time),
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
            });
            break;
        case 'bar':
            (series as ISeriesApi<'Bar', Time>).update({
                time: toUtcTime(bar.time),
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
            });
            break;
        case 'line':
            (series as ISeriesApi<'Line', Time>).update({
                time: toUtcTime(bar.time),
                value: bar.close,
            });
            break;
        case 'area':
            (series as ISeriesApi<'Area', Time>).update({
                time: toUtcTime(bar.time),
                value: bar.close,
            });
            break;
        case 'baseline':
            (series as ISeriesApi<'Baseline', Time>).update({
                time: toUtcTime(bar.time),
                value: bar.close,
            });
            break;
    }
}

function toVolumeBar(bar: CandleData): HistogramData<Time> {
    return {
        time: toUtcTime(bar.time),
        value: bar.volume,
        color: bar.close >= bar.open ? 'rgba(34, 229, 139, 0.26)' : 'rgba(244, 63, 94, 0.26)',
    };
}

function formatIndicatorParams(item: LayoutIndicatorItem): string {
    const def = INDICATOR_REGISTRY[item.indicator_type];
    if (!def) return '';
    const values = def.paramSchemas.map((schema) => item.params[schema.key] ?? def.defaultParams[schema.key]);
    return values.length > 0 ? values.join(', ') : '';
}

const TradingChart = forwardRef<TradingChartHandle, TradingChartProps>(function TradingChart(
    {
        instrument,
        timeframe,
        candles,
        datasetVersion,
        liveTick,
        chartType,
        scaleMode,
        showVolume,
        magnetMode,
        showGrid,
        showCountdown,
        timezone,
        indicators,
        indicatorOutputs,
        loading,
        loadingOlder,
        hasMoreOlder,
        drawings,
        activeTool,
        selectedDrawingId,
        isLockedAll,
        isHiddenAll,
        alerts = [],
        activeTrades = [],
        showPositions = true,
        replayActive = false,
        replayPickMode = false,
        onPickReplayTime,
        onSelectTool,
        onSelectDrawing,
        onCreateDrawing,
        onUpdateDrawing,
        onDeleteDrawing,
        onLoadMoreOlder,
        onToggleIndicatorVisibility,
        onEditIndicator,
        onRemoveIndicator,
    },
    ref,
) {
    const containerRef = useRef<HTMLDivElement | null>(null);
    const chartRef = useRef<IChartApi | null>(null);
    const mainSeriesRef = useRef<MainSeriesApi | null>(null);
    const drawingPrimitiveRef = useRef<DrawingPrimitive | null>(null);
    const positionZonePrimitiveRef = useRef<PositionZonePrimitive | null>(null);
    const markersPluginRef = useRef<ISeriesMarkersPluginApi<Time> | null>(null);
    const activeChartTypeRef = useRef<ChartStyleType>(chartType);
    const volumeSeriesRef = useRef<ISeriesApi<'Histogram', Time> | null>(null);
    const indicatorSeriesMapRef = useRef<Map<string, ManagedIndicatorSeriesEntry>>(new Map());
    const alertPriceLinesRef = useRef<IPriceLine[]>([]);
    const positionPriceLinesRef = useRef<IPriceLine[]>([]);
    const entryPositionMetaRef = useRef<
        Array<{
            line: IPriceLine;
            isOpen: boolean;
            sideLabel: string;
            leverage: number;
            entryPrice: number;
            remainingQty: number;
            prefix: string;
        }>
    >([]);
    const liveTickRef = useRef<CandleData | null>(liveTick);
    liveTickRef.current = liveTick;

    const candlesByTimeRef = useRef<Map<number, CandleData>>(new Map());
    const orderedCandlesRef = useRef<CandleData[]>([]);
    const lastBarTimeRef = useRef<number | null>(null);
    const prevClosedHaBarRef = useRef<CandleData | null>(null);
    const lastHaBarRef = useRef<CandleData | null>(null);

    const prevFirstTimeRef = useRef<number | null>(null);
    const prevCandlesLenRef = useRef<number>(0);
    const prevInstrumentKeyRef = useRef<string>('');
    const prevDatasetVersionRef = useRef<number>(-1);

    const loadingOlderRef = useRef(loadingOlder);
    const hasMoreOlderRef = useRef(hasMoreOlder);
    const onLoadMoreOlderRef = useRef(onLoadMoreOlder);
    const candlesPropRef = useRef(candles);
    const instrumentRef = useRef(instrument);
    const timeframeRef = useRef(timeframe);
    const magnetModeRef = useRef(magnetMode);
    const drawingsRef = useRef(drawings);
    const activeToolRef = useRef(activeTool);
    const selectedDrawingIdRef = useRef(selectedDrawingId);
    const isLockedAllRef = useRef(isLockedAll);
    const onSelectToolRef = useRef(onSelectTool);
    const onSelectDrawingRef = useRef(onSelectDrawing);
    const onCreateDrawingRef = useRef(onCreateDrawing);
    const onUpdateDrawingRef = useRef(onUpdateDrawing);
    const replayPickModeRef = useRef(replayPickMode);
    const onPickReplayTimeRef = useRef(onPickReplayTime);

    const draftRef = useRef<DrawingDraft | null>(null);
    const rulerFrozenRef = useRef<boolean>(false);
    const dragStateRef = useRef<{
        drawingId: string;
        anchorIndex: number | null;
        startPoint: DrawingPoint;
        originalSnapshot: ChartDrawingDto;
        hasMoved: boolean;
    } | null>(null);

    loadingOlderRef.current = loadingOlder;
    hasMoreOlderRef.current = hasMoreOlder;
    onLoadMoreOlderRef.current = onLoadMoreOlder;
    candlesPropRef.current = candles;
    instrumentRef.current = instrument;
    timeframeRef.current = timeframe;
    magnetModeRef.current = magnetMode;
    drawingsRef.current = drawings;
    activeToolRef.current = activeTool;
    selectedDrawingIdRef.current = selectedDrawingId;
    isLockedAllRef.current = isLockedAll;
    onSelectToolRef.current = onSelectTool;
    onSelectDrawingRef.current = onSelectDrawing;
    onCreateDrawingRef.current = onCreateDrawing;
    onUpdateDrawingRef.current = onUpdateDrawing;
    replayPickModeRef.current = replayPickMode;
    onPickReplayTimeRef.current = onPickReplayTime;

    const [hoveredBar, setHoveredBar] = useState<CandleData | null>(null);
    const [countdownText, setCountdownText] = useState<string>('');

    useImperativeHandle(
        ref,
        () => ({
            takeScreenshot: () => {
                return chartRef.current?.takeScreenshot() ?? null;
            },
            applyDateRange: (preset: DateRangePreset) => {
                const chart = chartRef.current;
                if (!chart) return;
                if (preset === 'All') {
                    chart.timeScale().fitContent();
                    return;
                }
                const bars = orderedCandlesRef.current;
                if (bars.length === 0) return;

                const lastTime = bars[bars.length - 1].time;
                const firstTime = bars[0].time;
                const bounds = computeRangeBounds(preset, lastTime);
                if (!bounds) {
                    chart.timeScale().fitContent();
                    return;
                }

                if (bounds.from < firstTime && hasMoreOlderRef.current && !loadingOlderRef.current) {
                    void onLoadMoreOlderRef.current(firstTime);
                }

                const clampedFrom = Math.max(bounds.from, firstTime);
                if (clampedFrom >= bounds.to) {
                    chart.timeScale().fitContent();
                    return;
                }

                try {
                    chart.timeScale().setVisibleRange({
                        from: toUtcTime(clampedFrom),
                        to: toUtcTime(bounds.to),
                    });
                } catch {
                    chart.timeScale().fitContent();
                }
            },
            fitContent: () => {
                chartRef.current?.timeScale().fitContent();
            },
            resetPriceScale: () => {
                chartRef.current?.priceScale('right').applyOptions({ autoScale: true });
            },
        }),
        [],
    );

    // Initialize chart instance once
    useEffect(() => {
        const container = containerRef.current;
        if (!container) return;

        const chart = createChart(container, {
            width: container.clientWidth,
            height: container.clientHeight || 540,
            layout: {
                background: { type: ColorType.Solid, color: '#0B0C10' },
                textColor: '#A0A4B8',
                fontFamily: "'Inter', ui-sans-serif, system-ui, sans-serif",
                fontSize: 11,
                panes: {
                    separatorColor: 'rgba(255, 255, 255, 0.08)',
                    separatorHoverColor: 'rgba(124, 92, 255, 0.40)',
                    enableResize: true,
                },
            },
            grid: {
                vertLines: { visible: showGrid, color: 'rgba(255, 255, 255, 0.05)' },
                horzLines: { visible: showGrid, color: 'rgba(255, 255, 255, 0.05)' },
            },
            crosshair: {
                mode: magnetMode ? CrosshairMode.Magnet : CrosshairMode.Normal,
                vertLine: {
                    color: 'rgba(155, 130, 255, 0.45)',
                    labelBackgroundColor: '#1F2130',
                },
                horzLine: {
                    color: 'rgba(155, 130, 255, 0.45)',
                    labelBackgroundColor: '#1F2130',
                },
            },
            rightPriceScale: {
                borderColor: 'rgba(255, 255, 255, 0.06)',
            },
            timeScale: {
                borderColor: 'rgba(255, 255, 255, 0.06)',
                timeVisible: true,
                secondsVisible: false,
                rightOffset: 8,
            },
        });

        const volumeSeries = chart.addSeries(
            HistogramSeries,
            {
                priceFormat: { type: 'volume' },
                priceScaleId: 'volume',
                priceLineVisible: false,
                lastValueVisible: false,
                visible: showVolume,
            },
            0,
        );
        chart.priceScale('volume').applyOptions({
            scaleMargins: { top: 0.8, bottom: 0 },
        });

        const mainSeries = createMainSeries(chart, chartType, instrumentRef.current, 0);
        const positionZonePrimitive = new PositionZonePrimitive();
        mainSeries.attachPrimitive(positionZonePrimitive);

        const drawingPrimitive = new DrawingPrimitive();
        drawingPrimitive.setPriceScale(instrumentRef.current.price_scale);
        drawingPrimitive.setDrawings(drawingsRef.current);
        drawingPrimitive.setSelectedId(selectedDrawingIdRef.current);
        mainSeries.attachPrimitive(drawingPrimitive);

        const markersPlugin = createSeriesMarkers(mainSeries, []);

        chartRef.current = chart;
        volumeSeriesRef.current = volumeSeries;
        mainSeriesRef.current = mainSeries;
        positionZonePrimitiveRef.current = positionZonePrimitive;
        drawingPrimitiveRef.current = drawingPrimitive;
        markersPluginRef.current = markersPlugin;
        activeChartTypeRef.current = chartType;

        const handleCrosshairMove = (param: { time?: Time }) => {
            if (!param.time || typeof param.time !== 'number') {
                setHoveredBar(null);
                return;
            }
            const found = candlesByTimeRef.current.get(param.time) ?? null;
            setHoveredBar(found);
        };

        chart.subscribeCrosshairMove(handleCrosshairMove);

        const handleVisibleLogicalRangeChange = (range: { from: number; to: number } | null) => {
            if (!range || loadingOlderRef.current || !hasMoreOlderRef.current) return;
            const bars = orderedCandlesRef.current;
            if (range.from < 15 && bars.length > 0) {
                const oldestTime = bars[0].time;
                void onLoadMoreOlderRef.current(oldestTime);
            }
        };

        chart.timeScale().subscribeVisibleLogicalRangeChange(handleVisibleLogicalRangeChange);

        const observer = new ResizeObserver((entries) => {
            const entry = entries[0];
            if (!entry) return;
            const { width, height } = entry.contentRect;
            if (width > 0 && height > 0) {
                chart.resize(Math.floor(width), Math.floor(height));
            }
        });
        observer.observe(container);

        return () => {
            observer.disconnect();
            chart.unsubscribeCrosshairMove(handleCrosshairMove);
            chart.timeScale().unsubscribeVisibleLogicalRangeChange(handleVisibleLogicalRangeChange);
            for (const line of positionPriceLinesRef.current) {
                try {
                    mainSeriesRef.current?.removePriceLine(line);
                } catch {
                    // Ignore if already removed
                }
            }
            positionPriceLinesRef.current = [];
            entryPositionMetaRef.current = [];
            try {
                markersPluginRef.current?.detach();
            } catch {
                // Ignore if already detached
            }
            markersPluginRef.current = null;
            if (positionZonePrimitiveRef.current && mainSeriesRef.current) {
                try {
                    mainSeriesRef.current.detachPrimitive(positionZonePrimitiveRef.current);
                } catch {
                    // Ignore if already detached
                }
            }
            positionZonePrimitiveRef.current = null;
            if (drawingPrimitiveRef.current && mainSeriesRef.current) {
                try {
                    mainSeriesRef.current.detachPrimitive(drawingPrimitiveRef.current);
                } catch {
                    // Ignore if already detached
                }
            }
            indicatorSeriesMapRef.current.clear();
            chart.remove();
            chartRef.current = null;
            mainSeriesRef.current = null;
            drawingPrimitiveRef.current = null;
            volumeSeriesRef.current = null;
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    // Sync scaleMode, grid, magnet crosshair, and timezone
    useEffect(() => {
        const chart = chartRef.current;
        if (!chart) return;

        const mode =
            scaleMode === 'log'
                ? PriceScaleMode.Logarithmic
                : scaleMode === 'percent'
                  ? PriceScaleMode.Percentage
                  : PriceScaleMode.Normal;

        chart.priceScale('right').applyOptions({ mode });
        chart.applyOptions({
            grid: {
                vertLines: { visible: showGrid, color: 'rgba(255, 255, 255, 0.05)' },
                horzLines: { visible: showGrid, color: 'rgba(255, 255, 255, 0.05)' },
            },
            crosshair: {
                mode: magnetMode ? CrosshairMode.Magnet : CrosshairMode.Normal,
            },
            localization: {
                timeFormatter: (time: Time) =>
                    typeof time === 'number'
                        ? formatTimestampInTz(time, timezone)
                        : typeof time === 'string'
                          ? time
                          : `${time.year}-${String(time.month).padStart(2, '0')}-${String(time.day).padStart(2, '0')}`,
            },
            timeScale: {
                tickMarkFormatter: (time: Time, tickMarkType: TickMarkType) =>
                    typeof time === 'number'
                        ? formatTickMarkInTz(time, Number(tickMarkType), timezone)
                        : typeof time === 'string'
                          ? time
                          : `${time.year}-${String(time.month).padStart(2, '0')}-${String(time.day).padStart(2, '0')}`,
            },
        });
    }, [scaleMode, showGrid, magnetMode, timezone]);

    // Sync volume histogram visibility
    useEffect(() => {
        volumeSeriesRef.current?.applyOptions({ visible: showVolume });
    }, [showVolume]);

    // Update priceFormat when instrument changes
    useEffect(() => {
        const series = mainSeriesRef.current;
        if (!series) return;
        series.applyOptions({ priceFormat: getPriceFormat(instrument) });
    }, [instrument]);

    // Sync full dataset ONLY on datasetVersion, chartType, or instrument.id changes (NEVER on liveTick!)
    useEffect(() => {
        const chart = chartRef.current;
        const volumeSeries = volumeSeriesRef.current;
        if (!chart || !volumeSeries) return;

        const datasetChanged = prevDatasetVersionRef.current !== datasetVersion;
        const styleChanged = activeChartTypeRef.current !== chartType;
        const sourceBars = datasetChanged ? candlesPropRef.current : orderedCandlesRef.current;

        // Recreate main series when chartType changes
        if (styleChanged && mainSeriesRef.current) {
            for (const line of alertPriceLinesRef.current) {
                try {
                    mainSeriesRef.current.removePriceLine(line);
                } catch {
                    // Ignore if already removed
                }
            }
            alertPriceLinesRef.current = [];
            for (const line of positionPriceLinesRef.current) {
                try {
                    mainSeriesRef.current.removePriceLine(line);
                } catch {
                    // Ignore if already removed
                }
            }
            positionPriceLinesRef.current = [];
            entryPositionMetaRef.current = [];
            try {
                markersPluginRef.current?.detach();
            } catch {
                // Ignore if already detached
            }
            markersPluginRef.current = null;
            if (positionZonePrimitiveRef.current) {
                mainSeriesRef.current.detachPrimitive(positionZonePrimitiveRef.current);
            }
            if (drawingPrimitiveRef.current) {
                mainSeriesRef.current.detachPrimitive(drawingPrimitiveRef.current);
            }
            chart.removeSeries(mainSeriesRef.current);
            const baselinePrice = computeBaselinePrice(sourceBars);
            mainSeriesRef.current = createMainSeries(chart, chartType, instrumentRef.current, baselinePrice);
            if (positionZonePrimitiveRef.current) {
                mainSeriesRef.current.attachPrimitive(positionZonePrimitiveRef.current);
            }
            if (drawingPrimitiveRef.current) {
                mainSeriesRef.current.attachPrimitive(drawingPrimitiveRef.current);
            }
            markersPluginRef.current = createSeriesMarkers(mainSeriesRef.current, []);
            activeChartTypeRef.current = chartType;
        }

        const series = mainSeriesRef.current;
        if (!series) return;

        if (chartType === 'baseline' && sourceBars.length > 0) {
            (series as ISeriesApi<'Baseline', Time>).applyOptions({
                baseValue: { type: 'price', price: computeBaselinePrice(sourceBars) },
            });
        }

        if (datasetChanged) {
            const nextMap = new Map<number, CandleData>();
            for (const bar of sourceBars) {
                nextMap.set(bar.time, bar);
            }
            candlesByTimeRef.current = nextMap;
            orderedCandlesRef.current = [...sourceBars];
            prevDatasetVersionRef.current = datasetVersion;
        }

        const activeBars = orderedCandlesRef.current;

        if (activeBars.length === 0) {
            setMainSeriesData(series, chartType, []);
            volumeSeries.setData([]);
            lastBarTimeRef.current = null;
            prevClosedHaBarRef.current = null;
            lastHaBarRef.current = null;
            prevFirstTimeRef.current = null;
            prevCandlesLenRef.current = 0;
            return;
        }

        const firstTime = activeBars[0].time;
        const lastTime = activeBars[activeBars.length - 1].time;
        const instrumentKey = `${instrument.id}:${timeframe}`;
        const isPrepended =
            datasetChanged &&
            prevInstrumentKeyRef.current === instrumentKey &&
            prevFirstTimeRef.current !== null &&
            firstTime < prevFirstTimeRef.current &&
            activeBars.length > prevCandlesLenRef.current;

        const prependedCount = isPrepended ? activeBars.length - prevCandlesLenRef.current : 0;
        const prevRange = isPrepended ? chart.timeScale().getVisibleLogicalRange() : null;

        setMainSeriesData(series, chartType, activeBars);
        if (datasetChanged) {
            volumeSeries.setData(activeBars.map(toVolumeBar));
        }

        if (chartType === 'heikin_ashi') {
            const haBars = toHeikinAshi(activeBars);
            lastHaBarRef.current = haBars[haBars.length - 1] ?? null;
            prevClosedHaBarRef.current = haBars.length >= 2 ? haBars[haBars.length - 2] : null;
        } else {
            lastHaBarRef.current = null;
            prevClosedHaBarRef.current = null;
        }

        lastBarTimeRef.current = lastTime;

        if (isPrepended && prevRange && prependedCount > 0) {
            chart.timeScale().setVisibleLogicalRange({
                from: prevRange.from + prependedCount,
                to: prevRange.to + prependedCount,
            });
        } else if (
            datasetChanged &&
            (prevInstrumentKeyRef.current !== instrumentKey || prevCandlesLenRef.current === 0)
        ) {
            chart.timeScale().fitContent();
        }

        prevInstrumentKeyRef.current = instrumentKey;
        prevFirstTimeRef.current = firstTime;
        prevCandlesLenRef.current = activeBars.length;
    }, [datasetVersion, chartType, instrument.id, timeframe]);

    // Apply live WebSocket tick via series.update() ONLY (zero setData calls)
    useEffect(() => {
        const series = mainSeriesRef.current;
        const volumeSeries = volumeSeriesRef.current;
        if (!series || !volumeSeries || !liveTick) return;

        const lastBarTime = lastBarTimeRef.current;
        if (lastBarTime !== null && liveTick.time < lastBarTime) {
            return;
        }

        // Update O(1) lookup map and ordered array in-place
        candlesByTimeRef.current.set(liveTick.time, liveTick);
        const ordered = orderedCandlesRef.current;
        if (ordered.length === 0 || liveTick.time > ordered[ordered.length - 1].time) {
            ordered.push(liveTick);
        } else if (liveTick.time === ordered[ordered.length - 1].time) {
            ordered[ordered.length - 1] = liveTick;
        }

        const currentType = activeChartTypeRef.current;
        if (currentType === 'heikin_ashi') {
            if (lastBarTime !== null && liveTick.time > lastBarTime) {
                prevClosedHaBarRef.current = lastHaBarRef.current;
            }
            const nextHa = nextHeikinAshiBar(prevClosedHaBarRef.current, liveTick);
            lastHaBarRef.current = nextHa;
            updateMainSeriesBar(series, currentType, nextHa);
        } else {
            updateMainSeriesBar(series, currentType, liveTick);
        }

        volumeSeries.update(toVolumeBar(liveTick));
        lastBarTimeRef.current = liveTick.time;
    }, [liveTick]);

    // Live candle countdown timer (1s interval)
    useEffect(() => {
        if (!showCountdown) {
            setCountdownText('');
            return;
        }

        const updateTimer = () => {
            const tfSec = getTimeframeSeconds(timeframe);
            const nowSec = Math.floor(Date.now() / 1000);
            const bucketStart = lastBarTimeRef.current ?? Math.floor(nowSec / tfSec) * tfSec;
            let remaining = bucketStart + tfSec - nowSec;
            if (remaining < 0) {
                remaining = tfSec - (nowSec % tfSec);
            }
            setCountdownText(formatCountdown(remaining));
        };

        updateTimer();
        const interval = window.setInterval(updateTimer, 1000);
        return () => window.clearInterval(interval);
    }, [showCountdown, timeframe]);

    // Sync indicator series and panes
    useEffect(() => {
        const chart = chartRef.current;
        if (!chart) return;

        const desiredKeys = new Set<string>();

        for (const indicator of indicatorOutputs) {
            for (const s of indicator.series) {
                const fullKey = `${indicator.indicatorId}:${s.key}`;
                desiredKeys.add(fullKey);

                const existing = indicatorSeriesMapRef.current.get(fullKey);
                if (existing && (existing.paneIndex !== indicator.paneIndex || existing.seriesType !== s.seriesType)) {
                    chart.removeSeries(existing.series);
                    indicatorSeriesMapRef.current.delete(fullKey);
                }

                let entry = indicatorSeriesMapRef.current.get(fullKey);
                if (!entry) {
                    const created =
                        s.seriesType === 'histogram'
                            ? chart.addSeries(
                                  HistogramSeries,
                                  {
                                      color: s.color,
                                      priceLineVisible: false,
                                      lastValueVisible: true,
                                  },
                                  indicator.paneIndex,
                              )
                            : chart.addSeries(
                                  LineSeries,
                                  {
                                      color: s.color,
                                      lineWidth: Math.min(4, Math.max(1, s.lineWidth)) as LineWidth,
                                      priceLineVisible: false,
                                      lastValueVisible: true,
                                  },
                                  indicator.paneIndex,
                              );

                    entry = {
                        series: created,
                        paneIndex: indicator.paneIndex,
                        seriesType: s.seriesType,
                    };
                    indicatorSeriesMapRef.current.set(fullKey, entry);
                } else if (s.seriesType === 'line') {
                    entry.series.applyOptions({
                        color: s.color,
                        lineWidth: Math.min(4, Math.max(1, s.lineWidth)) as LineWidth,
                    });
                }

                if (s.seriesType === 'histogram') {
                    const histData: HistogramData<Time>[] = s.data.map((pt) => ({
                        time: toUtcTime(pt.time),
                        value: pt.value,
                        color: pt.color,
                    }));
                    entry.series.setData(histData);
                } else {
                    const lineData: LineData<Time>[] = s.data.map((pt) =>
                        pt.color !== undefined
                            ? {
                                  time: toUtcTime(pt.time),
                                  value: pt.value,
                                  color: pt.color,
                              }
                            : {
                                  time: toUtcTime(pt.time),
                                  value: pt.value,
                              },
                    );
                    entry.series.setData(lineData);
                }
            }
        }

        // Remove stale indicator series
        for (const [key, entry] of indicatorSeriesMapRef.current.entries()) {
            if (!desiredKeys.has(key)) {
                chart.removeSeries(entry.series);
                indicatorSeriesMapRef.current.delete(key);
            }
        }

        // Clean up empty extra panes from highest index down
        const activePanes = new Set<number>([0]);
        for (const indicator of indicatorOutputs) {
            activePanes.add(indicator.paneIndex);
        }
        const panes = chart.panes();
        for (let idx = panes.length - 1; idx >= 1; idx -= 1) {
            if (!activePanes.has(idx)) {
                chart.removePane(idx);
            }
        }
    }, [indicatorOutputs]);

    // Sync active price alert horizontal lines
    useEffect(() => {
        const series = mainSeriesRef.current;
        if (!series) return;

        for (const line of alertPriceLinesRef.current) {
            try {
                series.removePriceLine(line);
            } catch {
                // Ignore if series was recreated
            }
        }
        alertPriceLinesRef.current = [];

        const activeAlerts = alerts.filter((a) => a.is_active && a.instrument_id === instrument.id);
        for (const alert of activeAlerts) {
            const price = Number(alert.target_price);
            if (!Number.isFinite(price)) continue;

            const color =
                alert.condition === 'crossing_up'
                    ? '#22E58B'
                    : alert.condition === 'crossing_down'
                      ? '#F43F5E'
                      : '#FACC15';

            const line = series.createPriceLine({
                price,
                color,
                lineWidth: 1,
                lineStyle: LineStyle.Dashed,
                axisLabelVisible: true,
                title: alert.message ? `Alert: ${alert.message.slice(0, 18)}` : 'Alert',
            });
            alertPriceLinesRef.current.push(line);
        }
    }, [alerts, instrument.id, chartType]);

    // Sync active trade position price lines (Entry, SL, remaining TPs)
    useEffect(() => {
        const series = mainSeriesRef.current;
        if (!series) return;

        for (const line of positionPriceLinesRef.current) {
            try {
                series.removePriceLine(line);
            } catch {
                // Ignore if series was recreated
            }
        }
        positionPriceLinesRef.current = [];
        entryPositionMetaRef.current = [];

        if (replayActive || !showPositions) {
            return;
        }

        const bars = orderedCandlesRef.current;
        const currentPrice = liveTickRef.current?.close ?? bars[bars.length - 1]?.close ?? null;
        const overlays = buildPositionOverlays({
            trades: activeTrades,
            instrumentId: instrument.id,
            currentPrice,
            candles: bars,
            timeframe,
        });

        for (const pos of overlays) {
            const entryLine = series.createPriceLine(pos.entryLine.options);
            positionPriceLinesRef.current.push(entryLine);
            entryPositionMetaRef.current.push({
                line: entryLine,
                isOpen: pos.isOpen,
                sideLabel: pos.sideLabel,
                leverage: pos.leverage,
                entryPrice: pos.entryPrice,
                remainingQty: pos.remainingQty,
                prefix: pos.prefix,
            });

            for (const spec of pos.otherLines) {
                const line = series.createPriceLine(spec.options);
                positionPriceLinesRef.current.push(line);
            }
        }
    }, [activeTrades, showPositions, replayActive, instrument.id, chartType, timeframe]);

    // Update existing Entry price line titles with live unrealized PnL without recreating lines
    useEffect(() => {
        if (replayActive || !showPositions || entryPositionMetaRef.current.length === 0) return;

        const bars = orderedCandlesRef.current;
        const currentPrice = liveTick?.close ?? bars[bars.length - 1]?.close ?? null;
        if (currentPrice === null) return;

        for (const meta of entryPositionMetaRef.current) {
            if (!meta.isOpen) continue;
            meta.line.applyOptions({
                title: buildEntryLineTitle({
                    isOpen: meta.isOpen,
                    sideLabel: meta.sideLabel,
                    leverage: meta.leverage,
                    entryPrice: meta.entryPrice,
                    remainingQty: meta.remainingQty,
                    currentPrice,
                    prefix: meta.prefix,
                }),
            });
        }
    }, [liveTick, datasetVersion, showPositions, replayActive]);

    // Sync Phase 2 shaded R/R zones and entry candle markers
    useEffect(() => {
        const primitive = positionZonePrimitiveRef.current;
        const markersPlugin = markersPluginRef.current;

        if (replayActive || !showPositions) {
            primitive?.setHidden(true);
            primitive?.setZones([]);
            markersPlugin?.setMarkers([]);
            return;
        }

        const bars = orderedCandlesRef.current;
        const overlays = buildPositionOverlays({
            trades: activeTrades,
            instrumentId: instrument.id,
            currentPrice: liveTickRef.current?.close ?? bars[bars.length - 1]?.close ?? null,
            candles: bars,
            timeframe,
        });

        primitive?.setHidden(false);
        primitive?.setZones(overlays.map((o) => o.zone));

        const markers = buildPositionMarkers({
            trades: activeTrades,
            instrumentId: instrument.id,
            candles: bars,
            timeframe,
        });
        markersPlugin?.setMarkers(markers);
    }, [activeTrades, showPositions, replayActive, instrument.id, chartType, timeframe, datasetVersion]);

    // Sync drawing primitive state
    useEffect(() => {
        const primitive = drawingPrimitiveRef.current;
        if (!primitive) return;
        primitive.setDrawings(drawings);
        primitive.setSelectedId(selectedDrawingId);
        primitive.setHiddenAll(isHiddenAll);
        primitive.setPriceScale(instrument.price_scale);
    }, [drawings, selectedDrawingId, isHiddenAll, instrument.price_scale]);

    // Reset active draft when tool changes
    useEffect(() => {
        draftRef.current = null;
        rulerFrozenRef.current = false;
        drawingPrimitiveRef.current?.setDraft(null);
    }, [activeTool, instrument.id, timeframe]);

    // Pointer interactions for drafting, selecting, and dragging drawings
    useEffect(() => {
        const container = containerRef.current;
        if (!container) return;

        const clientToChartPoint = (clientX: number, clientY: number): DrawingPoint | null => {
            const chart = chartRef.current;
            const series = mainSeriesRef.current;
            if (!chart || !series) return null;

            const rect = container.getBoundingClientRect();
            const x = clientX - rect.left;
            const y = clientY - rect.top;

            const rawPrice = series.coordinateToPrice(y);
            if (rawPrice === null || !Number.isFinite(rawPrice)) return null;
            let price = Number(rawPrice);

            let time: number | null = null;
            const directTime = chart.timeScale().coordinateToTime(x);
            if (typeof directTime === 'number' && Number.isFinite(directTime)) {
                time = directTime;
            } else {
                const logical = chart.timeScale().coordinateToLogical(x);
                const bars = orderedCandlesRef.current;
                if (logical !== null && bars.length > 0) {
                    const tfSec = getTimeframeSeconds(timeframeRef.current);
                    const idx = Math.round(logical);
                    if (idx >= 0 && idx < bars.length) {
                        time = bars[idx].time;
                    } else if (idx >= bars.length) {
                        time = bars[bars.length - 1].time + (idx - (bars.length - 1)) * tfSec;
                    } else {
                        time = bars[0].time + idx * tfSec;
                    }
                }
            }

            if (time === null || !Number.isFinite(time)) return null;
            const safeTime = Math.max(1, Math.round(time));

            if (magnetModeRef.current) {
                const bar = candlesByTimeRef.current.get(safeTime);
                if (bar) {
                    const candidates = [bar.open, bar.high, bar.low, bar.close];
                    let bestPrice = price;
                    let bestDist = Infinity;
                    for (const candidate of candidates) {
                        const cy = series.priceToCoordinate(candidate);
                        const dist = cy !== null ? Math.abs(cy - y) : Math.abs(candidate - price);
                        if (dist < bestDist) {
                            bestDist = dist;
                            bestPrice = candidate;
                        }
                    }
                    price = bestPrice;
                }
            }

            return { time: safeTime, price };
        };

        const handlePointerDown = (e: PointerEvent) => {
            if (e.button !== 0) return;
            const chart = chartRef.current;
            const primitive = drawingPrimitiveRef.current;
            if (!chart || !primitive) return;

            if (replayPickModeRef.current && onPickReplayTimeRef.current) {
                const pt = clientToChartPoint(e.clientX, e.clientY);
                if (pt) {
                    onPickReplayTimeRef.current(pt.time);
                }
                return;
            }

            const rect = container.getBoundingClientRect();
            const x = e.clientX - rect.left;
            const y = e.clientY - rect.top;
            const tool = activeToolRef.current;

            if (tool !== 'select') {
                const pt = clientToChartPoint(e.clientX, e.clientY);
                if (!pt) return;

                if (isSinglePointTool(tool)) {
                    const style: DrawingStyle = getDefaultStyleForTool(tool);
                    void onCreateDrawingRef.current({
                        tool_type: tool as Exclude<DrawingToolType, 'select' | 'ruler'>,
                        points: [pt],
                        style,
                    });
                    onSelectToolRef.current('select');
                    return;
                }

                if (tool === 'ruler' && rulerFrozenRef.current) {
                    draftRef.current = null;
                    rulerFrozenRef.current = false;
                    primitive.setDraft(null);
                }

                if (!draftRef.current) {
                    draftRef.current = {
                        toolType: tool,
                        points: [pt, pt],
                        style: getDefaultStyleForTool(tool),
                    };
                    rulerFrozenRef.current = false;
                    primitive.setDraft(draftRef.current);
                    return;
                }

                // Second click completes 2-point tool
                const p0 = draftRef.current.points[0];
                if (draftRef.current.toolType === 'ruler') {
                    draftRef.current = {
                        ...draftRef.current,
                        points: [p0, pt],
                    };
                    rulerFrozenRef.current = true;
                    primitive.setDraft(draftRef.current);
                    return;
                }

                let finalPoints: DrawingPoint[] = [p0, pt];
                if (tool === 'long_position' || tool === 'short_position') {
                    const isLong = tool === 'long_position';
                    const delta = pt.price - p0.price;
                    const movedInProfitDir = isLong ? delta >= 0 : delta <= 0;
                    if (movedInProfitDir) {
                        const tpPrice = pt.price;
                        const slPrice = p0.price - (tpPrice - p0.price) * 0.5;
                        finalPoints = [p0, { time: pt.time, price: tpPrice }, { time: pt.time, price: slPrice }];
                    } else {
                        const slPrice = pt.price;
                        const tpPrice = p0.price + (p0.price - slPrice) * 2;
                        finalPoints = [p0, { time: pt.time, price: tpPrice }, { time: pt.time, price: slPrice }];
                    }
                }

                const completedTool = draftRef.current.toolType;
                const completedStyle = draftRef.current.style;
                draftRef.current = null;
                primitive.setDraft(null);

                void onCreateDrawingRef.current({
                    tool_type: completedTool,
                    points: finalPoints,
                    style: completedStyle,
                });
                onSelectToolRef.current('select');
                return;
            }

            // Select / drag mode
            const hit = hitTestDrawings(
                x,
                y,
                drawingsRef.current,
                selectedDrawingIdRef.current,
                primitive.getCoordConverter(),
            );

            if (!hit) {
                onSelectDrawingRef.current(null);
                return;
            }

            onSelectDrawingRef.current(hit.drawingId);
            const target = drawingsRef.current.find((d) => d.id === hit.drawingId);
            if (!target || target.is_locked || isLockedAllRef.current) {
                return;
            }

            const pt = clientToChartPoint(e.clientX, e.clientY);
            if (!pt) return;

            dragStateRef.current = {
                drawingId: hit.drawingId,
                anchorIndex: hit.anchorIndex,
                startPoint: pt,
                originalSnapshot: target,
                hasMoved: false,
            };
            chart.applyOptions({ handleScroll: false, handleScale: false });
            try {
                container.setPointerCapture(e.pointerId);
            } catch {
                // Ignore if pointer capture is unsupported
            }
        };

        const handlePointerMove = (e: PointerEvent) => {
            const primitive = drawingPrimitiveRef.current;
            if (!primitive) return;

            if (draftRef.current && !rulerFrozenRef.current) {
                const pt = clientToChartPoint(e.clientX, e.clientY);
                if (!pt) return;
                draftRef.current = {
                    ...draftRef.current,
                    points: [draftRef.current.points[0], pt],
                };
                primitive.setDraft(draftRef.current);
                return;
            }

            const drag = dragStateRef.current;
            if (!drag) return;

            const pt = clientToChartPoint(e.clientX, e.clientY);
            if (!pt) return;

            drag.hasMoved = true;
            const orig = drag.originalSnapshot;
            let nextPoints: DrawingPoint[];

            if (drag.anchorIndex !== null && orig.points[drag.anchorIndex]) {
                nextPoints = orig.points.map((p, idx) => (idx === drag.anchorIndex ? pt : p));
            } else {
                const dt = pt.time - drag.startPoint.time;
                const dp = pt.price - drag.startPoint.price;
                nextPoints = orig.points.map((p) => ({
                    time: Math.max(1, Math.round(p.time + dt)),
                    price: p.price + dp,
                }));
            }

            onUpdateDrawingRef.current(drag.drawingId, { points: nextPoints }, { immediate: false });
        };

        const finishDrag = (e: PointerEvent) => {
            const drag = dragStateRef.current;
            if (!drag) return;

            dragStateRef.current = null;
            chartRef.current?.applyOptions({ handleScroll: true, handleScale: true });
            try {
                if (container.hasPointerCapture(e.pointerId)) {
                    container.releasePointerCapture(e.pointerId);
                }
            } catch {
                // Ignore
            }

            if (drag.hasMoved) {
                const latest = drawingsRef.current.find((d) => d.id === drag.drawingId);
                if (latest) {
                    onUpdateDrawingRef.current(
                        drag.drawingId,
                        { points: latest.points },
                        { immediate: true, pushUndo: true, prevSnapshot: drag.originalSnapshot },
                    );
                }
            }
        };

        container.addEventListener('pointerdown', handlePointerDown);
        container.addEventListener('pointermove', handlePointerMove);
        container.addEventListener('pointerup', finishDrag);
        container.addEventListener('pointercancel', finishDrag);

        return () => {
            container.removeEventListener('pointerdown', handlePointerDown);
            container.removeEventListener('pointermove', handlePointerMove);
            container.removeEventListener('pointerup', finishDrag);
            container.removeEventListener('pointercancel', finishDrag);
        };
    }, []);

    // O(1) lookup map for indicator series values on crosshair hover
    const indicatorLookup = useMemo(() => {
        const byIndicator = new Map<
            string,
            Array<{
                key: string;
                color: string;
                valuesByTime: Map<number, number>;
                lastValue: number | null;
            }>
        >();

        for (const out of indicatorOutputs) {
            const entries = out.series.map((s) => {
                const map = new Map<number, number>();
                for (const pt of s.data) {
                    map.set(pt.time, pt.value);
                }
                const lastPt = s.data[s.data.length - 1];
                return {
                    key: s.key,
                    color: s.color,
                    valuesByTime: map,
                    lastValue: lastPt ? lastPt.value : null,
                };
            });
            byIndicator.set(out.indicatorId, entries);
        }

        return byIndicator;
    }, [indicatorOutputs]);

    const displayBar = hoveredBar ?? liveTick ?? candles[candles.length - 1] ?? null;
    const isUp = displayBar ? displayBar.close >= displayBar.open : true;
    const changeDelta = displayBar ? displayBar.close - displayBar.open : 0;
    const changePct = displayBar && displayBar.open !== 0 ? (changeDelta / displayBar.open) * 100 : 0;
    const selectedDrawing = useMemo(
        () => drawings.find((d) => d.id === selectedDrawingId) ?? null,
        [drawings, selectedDrawingId],
    );

    return (
        <div className="relative flex h-full w-full flex-col overflow-hidden bg-canvas">
            {/* Top-Left HUD: OHLCV + Countdown + Interactive Indicator Legend */}
            <div className="pointer-events-none absolute left-2 top-2 z-10 flex max-w-[calc(100%-64px)] flex-col gap-1 sm:left-3 sm:top-2.5 sm:max-w-[calc(100%-84px)] sm:gap-1.5">
                {/* OHLCV Row */}
                <div className="flex flex-col gap-0.5 rounded-lg border border-white/[0.07] bg-[rgba(11,12,16,0.78)] px-2 py-1 backdrop-blur-md sm:flex-row sm:flex-wrap sm:items-center sm:gap-x-3 sm:gap-y-1 sm:px-3 sm:py-1.5">
                    <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-xs font-semibold tracking-tight text-fg-primary">
                            {instrument.ticker}
                        </span>
                        <span className="rounded bg-accent-500/15 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wider text-accent-300">
                            {timeframe}
                        </span>
                        <span className="hidden rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] font-medium uppercase text-fg-secondary sm:inline">
                            {instrument.exchange_code}
                        </span>
                        {displayBar && (
                            <span
                                className={[
                                    'tabular-metric text-[10px] font-medium sm:hidden',
                                    isUp ? 'text-success-text' : 'text-danger-text',
                                ].join(' ')}
                            >
                                {changeDelta >= 0 ? '+' : ''}
                                {changePct.toFixed(2)}%
                            </span>
                        )}
                        {showCountdown && countdownText && (
                            <span
                                title="Time remaining until current candle closes"
                                className="tabular-metric inline-flex items-center gap-1 rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] font-medium text-accent-200 sm:hidden"
                            >
                                <ClockIcon className="h-2.5 w-2.5 text-accent-300" />
                                {countdownText}
                            </span>
                        )}
                    </div>

                    {displayBar ? (
                        <div className="tabular-metric flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] sm:gap-x-2.5 sm:text-[11px]">
                            <span>
                                <span className="text-fg-muted">O </span>
                                <span className={isUp ? 'text-success-text' : 'text-danger-text'}>
                                    {formatPrice(displayBar.open, instrument.price_scale)}
                                </span>
                            </span>
                            <span>
                                <span className="text-fg-muted">H </span>
                                <span className={isUp ? 'text-success-text' : 'text-danger-text'}>
                                    {formatPrice(displayBar.high, instrument.price_scale)}
                                </span>
                            </span>
                            <span>
                                <span className="text-fg-muted">L </span>
                                <span className={isUp ? 'text-success-text' : 'text-danger-text'}>
                                    {formatPrice(displayBar.low, instrument.price_scale)}
                                </span>
                            </span>
                            <span>
                                <span className="text-fg-muted">C </span>
                                <span className={isUp ? 'text-success-text' : 'text-danger-text'}>
                                    {formatPrice(displayBar.close, instrument.price_scale)}
                                </span>
                            </span>
                            <span
                                className={['hidden sm:inline', isUp ? 'text-success-text' : 'text-danger-text'].join(
                                    ' ',
                                )}
                            >
                                {changeDelta >= 0 ? '+' : ''}
                                {changePct.toFixed(2)}%
                            </span>
                            <span>
                                <span className="text-fg-muted">V </span>
                                <span className="text-fg-secondary sm:hidden">
                                    {formatCompactVolume(displayBar.volume)}
                                </span>
                                <span className="hidden text-fg-secondary sm:inline">
                                    {formatVolume(displayBar.volume, instrument.volume_scale)}
                                </span>
                            </span>
                        </div>
                    ) : (
                        <span className="text-[10px] text-fg-muted sm:text-[11px]">No candle data</span>
                    )}

                    {showCountdown && countdownText && (
                        <span
                            title="Time remaining until current candle closes"
                            className="tabular-metric hidden items-center gap-1 rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] font-medium text-accent-200 sm:inline-flex"
                        >
                            <ClockIcon className="h-3 w-3 text-accent-300" />
                            {countdownText}
                        </span>
                    )}
                </div>

                {/* Interactive On-Canvas Indicator Legend */}
                {indicators.length > 0 && (
                    <div className="flex max-w-full flex-col items-start gap-1">
                        {indicators.map((ind) => {
                            const def = INDICATOR_REGISTRY[ind.indicator_type];
                            if (!def) return null;
                            const seriesEntries = indicatorLookup.get(ind.id) ?? [];
                            const paramsStr = formatIndicatorParams(ind);
                            const isOscillator = def.paneMode === 'separate';
                            const valueDecimals = isOscillator ? 2 : Math.min(4, instrument.price_scale);

                            return (
                                <div
                                    key={ind.id}
                                    className={[
                                        'pointer-events-auto group flex max-w-full flex-wrap items-center gap-1.5 rounded-md border border-white/[0.06] bg-[rgba(11,12,16,0.72)] px-1.5 py-0.5 text-[10px] backdrop-blur-sm transition-colors hover:border-white/[0.14] hover:bg-[rgba(18,19,26,0.9)] sm:gap-2 sm:px-2 sm:text-[11px]',
                                        ind.is_visible ? 'opacity-100' : 'opacity-50',
                                    ].join(' ')}
                                >
                                    <span className="font-medium text-fg-secondary">
                                        {def.shortLabel}
                                        {paramsStr ? <span className="ml-1 text-fg-muted">({paramsStr})</span> : null}
                                    </span>

                                    {ind.is_visible && seriesEntries.length > 0 && (
                                        <span className="tabular-metric flex flex-wrap items-center gap-1.5 font-mono text-[10px] sm:gap-2 sm:text-[11px]">
                                            {seriesEntries.map((entry) => {
                                                const val = hoveredBar
                                                    ? (entry.valuesByTime.get(hoveredBar.time) ?? null)
                                                    : entry.lastValue;
                                                return (
                                                    <span key={entry.key} style={{ color: entry.color }}>
                                                        {val !== null ? formatPrice(val, valueDecimals) : '—'}
                                                    </span>
                                                );
                                            })}
                                        </span>
                                    )}

                                    <div className="flex items-center gap-0.5 pl-1 opacity-70 transition-opacity group-hover:opacity-100">
                                        <button
                                            type="button"
                                            onClick={() => onToggleIndicatorVisibility(ind.id)}
                                            aria-label={
                                                ind.is_visible ? `Hide ${def.shortLabel}` : `Show ${def.shortLabel}`
                                            }
                                            title={ind.is_visible ? 'Hide indicator' : 'Show indicator'}
                                            className="inline-flex h-5 w-5 items-center justify-center rounded text-fg-secondary transition-colors hover:bg-white/[0.08] hover:text-fg-primary"
                                        >
                                            {ind.is_visible ? (
                                                <EyeIcon className="h-3 w-3" />
                                            ) : (
                                                <EyeOffIcon className="h-3 w-3 text-fg-disabled" />
                                            )}
                                        </button>
                                        <button
                                            type="button"
                                            onClick={() => onEditIndicator(ind.id)}
                                            aria-label={`Configure ${def.shortLabel}`}
                                            title="Indicator settings"
                                            className="inline-flex h-5 w-5 items-center justify-center rounded text-fg-secondary transition-colors hover:bg-white/[0.08] hover:text-fg-primary"
                                        >
                                            <SlidersIcon className="h-3 w-3" />
                                        </button>
                                        <button
                                            type="button"
                                            onClick={() => onRemoveIndicator(ind.id)}
                                            aria-label={`Remove ${def.shortLabel}`}
                                            title="Remove indicator"
                                            className="inline-flex h-5 w-5 items-center justify-center rounded text-fg-secondary transition-colors hover:bg-[rgba(244,63,94,0.16)] hover:text-danger-text"
                                        >
                                            <TrashIcon className="h-3 w-3" />
                                        </button>
                                    </div>
                                </div>
                            );
                        })}
                    </div>
                )}
            </div>

            {loadingOlder && (
                <div className="pointer-events-none absolute left-1/2 top-2.5 z-10 -translate-x-1/2 rounded-full border border-white/[0.10] bg-surface-alt/90 px-3 py-1 text-[11px] font-medium text-fg-secondary backdrop-blur-md">
                    Loading older candles...
                </div>
            )}

            {loading && (
                <div className="absolute inset-0 z-20 flex items-center justify-center bg-canvas/80 backdrop-blur-xs">
                    <div className="flex items-center gap-2.5 rounded-[12px] border border-white/[0.10] bg-surface px-4 py-2.5 text-sm text-fg-secondary">
                        <span className="h-2 w-2 animate-pulse rounded-full bg-accent-400" />
                        <span>Loading market history...</span>
                    </div>
                </div>
            )}

            {selectedDrawing && !isHiddenAll && (
                <DrawingToolbar
                    drawing={selectedDrawing}
                    onUpdateStyle={(id, style) => onUpdateDrawing(id, { style }, { immediate: true, pushUndo: true })}
                    onToggleLock={(id, isLocked) =>
                        onUpdateDrawing(id, { is_locked: isLocked }, { immediate: true, pushUndo: true })
                    }
                    onDelete={onDeleteDrawing}
                />
            )}

            <div
                ref={containerRef}
                className={['h-full w-full flex-1', activeTool !== 'select' ? 'cursor-crosshair' : ''].join(' ')}
            />
        </div>
    );
});

export default TradingChart;
