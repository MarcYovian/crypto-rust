import {
    calculateATR,
    calculateBB,
    calculateEMA,
    calculateMACD,
    calculateRSI,
    calculateSMA,
    calculateStoch,
    calculateSupertrend,
    calculateVWAP,
} from './calculations';
import type {
    CandleData,
    ComputedIndicatorOutput,
    IndicatorDefinition,
    IndicatorType,
    LayoutIndicatorItem,
    SeriesDataPoint,
    SeriesOutput,
} from './types';

function readParam(params: Record<string, number>, key: string, fallback: number): number {
    const value = params[key];
    return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function readColor(style: Record<string, string | number>, key: string, fallback: string): string {
    const value = style[key];
    return typeof value === 'string' && value.trim().length > 0 ? value : fallback;
}

function readLineWidth(style: Record<string, string | number>, fallback = 2): number {
    const value = style.lineWidth;
    return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function upsertPoint(data: SeriesDataPoint[], point: SeriesDataPoint): SeriesDataPoint[] {
    if (data.length === 0) return [point];
    const last = data[data.length - 1];
    if (last.time === point.time) {
        return [...data.slice(0, -1), point];
    }
    if (point.time > last.time) {
        return [...data, point];
    }
    return data;
}

export const INDICATOR_REGISTRY: Record<IndicatorType, IndicatorDefinition> = {
    EMA: {
        type: 'EMA',
        label: 'Exponential Moving Average',
        shortLabel: 'EMA',
        paneMode: 'overlay',
        defaultParams: { period: 20 },
        defaultStyle: { color: '#9B82FF', lineWidth: 2 },
        paramSchemas: [{ key: 'period', label: 'Period', min: 2, max: 500, step: 1 }],
        styleSchemas: [{ key: 'color', label: 'Line Color' }],
        calculate(candles, params, style) {
            const period = readParam(params, 'period', 20);
            const color = readColor(style, 'color', '#9B82FF');
            const lineWidth = readLineWidth(style, 2);
            return [
                {
                    key: 'ema',
                    label: `EMA (${period})`,
                    seriesType: 'line',
                    color,
                    lineWidth,
                    data: calculateEMA(candles, period),
                },
            ];
        },
        updateLastPoint(candles, prevSeries, params, style) {
            const period = Math.max(1, Math.floor(readParam(params, 'period', 20)));
            const color = readColor(style, 'color', '#9B82FF');
            const lineWidth = readLineWidth(style, 2);

            if (candles.length < period) return [];
            const prevData = prevSeries[0]?.data ?? [];
            const lastCandle = candles[candles.length - 1];

            if (prevData.length === 0) {
                return this.calculate(candles, params, style);
            }

            const prevPoint =
                prevData[prevData.length - 1].time === lastCandle.time
                    ? prevData[prevData.length - 2]
                    : prevData[prevData.length - 1];

            if (!prevPoint) {
                return this.calculate(candles, params, style);
            }

            const multiplier = 2 / (period + 1);
            const nextValue = (lastCandle.close - prevPoint.value) * multiplier + prevPoint.value;
            return [
                {
                    key: 'ema',
                    label: `EMA (${period})`,
                    seriesType: 'line',
                    color,
                    lineWidth,
                    data: upsertPoint(prevData, { time: lastCandle.time, value: nextValue }),
                },
            ];
        },
    },

    SMA: {
        type: 'SMA',
        label: 'Simple Moving Average',
        shortLabel: 'SMA',
        paneMode: 'overlay',
        defaultParams: { period: 50 },
        defaultStyle: { color: '#38BDF8', lineWidth: 2 },
        paramSchemas: [{ key: 'period', label: 'Period', min: 2, max: 500, step: 1 }],
        styleSchemas: [{ key: 'color', label: 'Line Color' }],
        calculate(candles, params, style) {
            const period = readParam(params, 'period', 50);
            const color = readColor(style, 'color', '#38BDF8');
            const lineWidth = readLineWidth(style, 2);
            return [
                {
                    key: 'sma',
                    label: `SMA (${period})`,
                    seriesType: 'line',
                    color,
                    lineWidth,
                    data: calculateSMA(candles, period),
                },
            ];
        },
        updateLastPoint(candles, prevSeries, params, style) {
            const period = Math.max(1, Math.floor(readParam(params, 'period', 50)));
            const color = readColor(style, 'color', '#38BDF8');
            const lineWidth = readLineWidth(style, 2);

            if (candles.length < period) return [];
            const prevData = prevSeries[0]?.data ?? [];
            if (prevData.length === 0) {
                return this.calculate(candles, params, style);
            }

            let sum = 0;
            for (let i = candles.length - period; i < candles.length; i += 1) {
                sum += candles[i].close;
            }
            const lastCandle = candles[candles.length - 1];

            return [
                {
                    key: 'sma',
                    label: `SMA (${period})`,
                    seriesType: 'line',
                    color,
                    lineWidth,
                    data: upsertPoint(prevData, { time: lastCandle.time, value: sum / period }),
                },
            ];
        },
    },

    BB: {
        type: 'BB',
        label: 'Bollinger Bands',
        shortLabel: 'BB',
        paneMode: 'overlay',
        defaultParams: { period: 20, stdDev: 2 },
        defaultStyle: { upperColor: '#38BDF8', middleColor: '#9B82FF', lowerColor: '#38BDF8', lineWidth: 1 },
        paramSchemas: [
            { key: 'period', label: 'Period', min: 2, max: 200, step: 1 },
            { key: 'stdDev', label: 'Std Dev', min: 0.5, max: 5, step: 0.5 },
        ],
        styleSchemas: [
            { key: 'upperColor', label: 'Upper Band' },
            { key: 'middleColor', label: 'Basis (Middle)' },
            { key: 'lowerColor', label: 'Lower Band' },
        ],
        calculate(candles, params, style) {
            const period = readParam(params, 'period', 20);
            const stdDev = readParam(params, 'stdDev', 2);
            const upperColor = readColor(style, 'upperColor', '#38BDF8');
            const middleColor = readColor(style, 'middleColor', '#9B82FF');
            const lowerColor = readColor(style, 'lowerColor', '#38BDF8');
            const lineWidth = readLineWidth(style, 1);

            const bb = calculateBB(candles, period, stdDev);
            return [
                {
                    key: 'bb_upper',
                    label: `BB Upper (${period}, ${stdDev})`,
                    seriesType: 'line',
                    color: upperColor,
                    lineWidth,
                    data: bb.upper,
                },
                {
                    key: 'bb_middle',
                    label: `BB Basis (${period})`,
                    seriesType: 'line',
                    color: middleColor,
                    lineWidth,
                    data: bb.middle,
                },
                {
                    key: 'bb_lower',
                    label: `BB Lower (${period}, ${stdDev})`,
                    seriesType: 'line',
                    color: lowerColor,
                    lineWidth,
                    data: bb.lower,
                },
            ];
        },
        updateLastPoint(candles, prevSeries, params, style) {
            const period = Math.max(1, Math.floor(readParam(params, 'period', 20)));
            const stdDevMult = readParam(params, 'stdDev', 2);
            if (candles.length < period) return [];
            if (prevSeries.length < 3 || prevSeries[0].data.length === 0) {
                return this.calculate(candles, params, style);
            }

            let sum = 0;
            for (let i = candles.length - period; i < candles.length; i += 1) {
                sum += candles[i].close;
            }
            const mean = sum / period;
            let varianceSum = 0;
            for (let i = candles.length - period; i < candles.length; i += 1) {
                const diff = candles[i].close - mean;
                varianceSum += diff * diff;
            }
            const stdDev = Math.sqrt(varianceSum / period);
            const time = candles[candles.length - 1].time;

            return [
                {
                    ...prevSeries[0],
                    color: readColor(style, 'upperColor', '#38BDF8'),
                    data: upsertPoint(prevSeries[0].data, { time, value: mean + stdDevMult * stdDev }),
                },
                {
                    ...prevSeries[1],
                    color: readColor(style, 'middleColor', '#9B82FF'),
                    data: upsertPoint(prevSeries[1].data, { time, value: mean }),
                },
                {
                    ...prevSeries[2],
                    color: readColor(style, 'lowerColor', '#38BDF8'),
                    data: upsertPoint(prevSeries[2].data, { time, value: mean - stdDevMult * stdDev }),
                },
            ];
        },
    },

    RSI: {
        type: 'RSI',
        label: 'Relative Strength Index',
        shortLabel: 'RSI',
        paneMode: 'separate',
        defaultParams: { period: 14 },
        defaultStyle: { color: '#B8A9FF', lineWidth: 2 },
        paramSchemas: [{ key: 'period', label: 'Period', min: 2, max: 100, step: 1 }],
        styleSchemas: [{ key: 'color', label: 'Line Color' }],
        calculate(candles, params, style) {
            const period = readParam(params, 'period', 14);
            const color = readColor(style, 'color', '#B8A9FF');
            const lineWidth = readLineWidth(style, 2);
            return [
                {
                    key: 'rsi',
                    label: `RSI (${period})`,
                    seriesType: 'line',
                    color,
                    lineWidth,
                    data: calculateRSI(candles, period),
                },
            ];
        },
        updateLastPoint(candles, _prevSeries, params, style) {
            // Wilder's smoothing depends on prior smoothed averages; full calculation is O(n) and fast
            return this.calculate(candles, params, style);
        },
    },

    MACD: {
        type: 'MACD',
        label: 'Moving Average Convergence Divergence',
        shortLabel: 'MACD',
        paneMode: 'separate',
        defaultParams: { fastPeriod: 12, slowPeriod: 26, signalPeriod: 9 },
        defaultStyle: {
            macdColor: '#38BDF8',
            signalColor: '#FACC15',
            upColor: '#22E58B',
            downColor: '#F43F5E',
            lineWidth: 2,
        },
        paramSchemas: [
            { key: 'fastPeriod', label: 'Fast EMA', min: 2, max: 100, step: 1 },
            { key: 'slowPeriod', label: 'Slow EMA', min: 3, max: 200, step: 1 },
            { key: 'signalPeriod', label: 'Signal', min: 2, max: 100, step: 1 },
        ],
        styleSchemas: [
            { key: 'macdColor', label: 'MACD Line' },
            { key: 'signalColor', label: 'Signal Line' },
            { key: 'upColor', label: 'Histogram Up' },
            { key: 'downColor', label: 'Histogram Down' },
        ],
        calculate(candles, params, style) {
            const fast = readParam(params, 'fastPeriod', 12);
            const slow = readParam(params, 'slowPeriod', 26);
            const signal = readParam(params, 'signalPeriod', 9);
            const macdColor = readColor(style, 'macdColor', '#38BDF8');
            const signalColor = readColor(style, 'signalColor', '#FACC15');
            const upColor = readColor(style, 'upColor', '#22E58B');
            const downColor = readColor(style, 'downColor', '#F43F5E');
            const lineWidth = readLineWidth(style, 2);

            const res = calculateMACD(candles, fast, slow, signal, upColor, downColor);
            return [
                {
                    key: 'macd_hist',
                    label: 'Histogram',
                    seriesType: 'histogram',
                    color: upColor,
                    lineWidth: 1,
                    data: res.histogram,
                },
                {
                    key: 'macd_line',
                    label: `MACD (${fast}, ${slow})`,
                    seriesType: 'line',
                    color: macdColor,
                    lineWidth,
                    data: res.macd,
                },
                {
                    key: 'macd_signal',
                    label: `Signal (${signal})`,
                    seriesType: 'line',
                    color: signalColor,
                    lineWidth,
                    data: res.signal,
                },
            ];
        },
        updateLastPoint(candles, _prevSeries, params, style) {
            return this.calculate(candles, params, style);
        },
    },

    VWAP: {
        type: 'VWAP',
        label: 'Volume Weighted Average Price',
        shortLabel: 'VWAP',
        paneMode: 'overlay',
        defaultParams: {},
        defaultStyle: { color: '#FACC15', lineWidth: 2 },
        paramSchemas: [],
        styleSchemas: [{ key: 'color', label: 'Line Color' }],
        calculate(candles, _params, style) {
            const color = readColor(style, 'color', '#FACC15');
            const lineWidth = readLineWidth(style, 2);
            return [
                {
                    key: 'vwap',
                    label: 'VWAP (UTC)',
                    seriesType: 'line',
                    color,
                    lineWidth,
                    data: calculateVWAP(candles),
                },
            ];
        },
        updateLastPoint(candles, _prevSeries, params, style) {
            return this.calculate(candles, params, style);
        },
    },

    ATR: {
        type: 'ATR',
        label: 'Average True Range',
        shortLabel: 'ATR',
        paneMode: 'separate',
        defaultParams: { period: 14 },
        defaultStyle: { color: '#FB923C', lineWidth: 2 },
        paramSchemas: [{ key: 'period', label: 'Period', min: 2, max: 200, step: 1 }],
        styleSchemas: [{ key: 'color', label: 'Line Color' }],
        calculate(candles, params, style) {
            const period = readParam(params, 'period', 14);
            const color = readColor(style, 'color', '#FB923C');
            const lineWidth = readLineWidth(style, 2);
            return [
                {
                    key: 'atr',
                    label: `ATR (${period})`,
                    seriesType: 'line',
                    color,
                    lineWidth,
                    data: calculateATR(candles, period),
                },
            ];
        },
        updateLastPoint(candles, _prevSeries, params, style) {
            return this.calculate(candles, params, style);
        },
    },

    STOCH: {
        type: 'STOCH',
        label: 'Stochastic Oscillator',
        shortLabel: 'STOCH',
        paneMode: 'separate',
        defaultParams: { kPeriod: 14, kSmooth: 3, dPeriod: 3 },
        defaultStyle: { kColor: '#38BDF8', dColor: '#F43F5E', lineWidth: 2 },
        paramSchemas: [
            { key: 'kPeriod', label: '%K Length', min: 2, max: 200, step: 1 },
            { key: 'kSmooth', label: '%K Smooth', min: 1, max: 50, step: 1 },
            { key: 'dPeriod', label: '%D Smooth', min: 1, max: 50, step: 1 },
        ],
        styleSchemas: [
            { key: 'kColor', label: '%K Line' },
            { key: 'dColor', label: '%D Line' },
        ],
        calculate(candles, params, style) {
            const kPeriod = readParam(params, 'kPeriod', 14);
            const kSmooth = readParam(params, 'kSmooth', 3);
            const dPeriod = readParam(params, 'dPeriod', 3);
            const kColor = readColor(style, 'kColor', '#38BDF8');
            const dColor = readColor(style, 'dColor', '#F43F5E');
            const lineWidth = readLineWidth(style, 2);

            const res = calculateStoch(candles, kPeriod, kSmooth, dPeriod);
            return [
                {
                    key: 'stoch_k',
                    label: `%K (${kPeriod}, ${kSmooth})`,
                    seriesType: 'line',
                    color: kColor,
                    lineWidth,
                    data: res.k,
                },
                {
                    key: 'stoch_d',
                    label: `%D (${dPeriod})`,
                    seriesType: 'line',
                    color: dColor,
                    lineWidth,
                    data: res.d,
                },
            ];
        },
        updateLastPoint(candles, _prevSeries, params, style) {
            return this.calculate(candles, params, style);
        },
    },

    SUPERTREND: {
        type: 'SUPERTREND',
        label: 'SuperTrend',
        shortLabel: 'SUPERTREND',
        paneMode: 'overlay',
        defaultParams: { period: 10, multiplier: 3 },
        defaultStyle: { upColor: '#22E58B', downColor: '#F43F5E', lineWidth: 2 },
        paramSchemas: [
            { key: 'period', label: 'ATR Period', min: 2, max: 100, step: 1 },
            { key: 'multiplier', label: 'Multiplier', min: 0.5, max: 10, step: 0.5 },
        ],
        styleSchemas: [
            { key: 'upColor', label: 'Uptrend Color' },
            { key: 'downColor', label: 'Downtrend Color' },
        ],
        calculate(candles, params, style) {
            const period = readParam(params, 'period', 10);
            const multiplier = readParam(params, 'multiplier', 3);
            const upColor = readColor(style, 'upColor', '#22E58B');
            const downColor = readColor(style, 'downColor', '#F43F5E');
            const lineWidth = readLineWidth(style, 2);

            return [
                {
                    key: 'supertrend',
                    label: `SuperTrend (${period}, ${multiplier})`,
                    seriesType: 'line',
                    color: upColor,
                    lineWidth,
                    data: calculateSupertrend(candles, period, multiplier, upColor, downColor),
                },
            ];
        },
        updateLastPoint(candles, _prevSeries, params, style) {
            return this.calculate(candles, params, style);
        },
    },
};

export function normalizeIndicatorPaneIndices(indicators: LayoutIndicatorItem[]): LayoutIndicatorItem[] {
    let nextSeparatePane = 1;
    return indicators.map((item) => {
        const def = INDICATOR_REGISTRY[item.indicator_type];
        if (!def || def.paneMode === 'overlay') {
            return { ...item, pane_index: 0 };
        }
        const paneIndex = nextSeparatePane;
        nextSeparatePane += 1;
        return { ...item, pane_index: paneIndex };
    });
}

export function computeIndicatorOutputs(
    candles: CandleData[],
    indicators: LayoutIndicatorItem[],
): ComputedIndicatorOutput[] {
    const normalized = normalizeIndicatorPaneIndices(indicators);
    const outputs: ComputedIndicatorOutput[] = [];

    for (const item of normalized) {
        if (!item.is_visible) continue;
        const def = INDICATOR_REGISTRY[item.indicator_type];
        if (!def) continue;

        const series: SeriesOutput[] = def.calculate(candles, item.params, item.style);
        outputs.push({
            indicatorId: item.id,
            indicatorType: item.indicator_type,
            paneMode: def.paneMode,
            paneIndex: item.pane_index,
            label: def.shortLabel,
            series,
        });
    }

    return outputs;
}
