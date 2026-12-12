import type { CandleData, SeriesDataPoint } from './types';

export function calculateSMA(candles: CandleData[], period: number): SeriesDataPoint[] {
    const safePeriod = Math.max(1, Math.floor(period));
    if (candles.length < safePeriod) return [];

    const result: SeriesDataPoint[] = [];
    let rollingSum = 0;

    for (let i = 0; i < candles.length; i += 1) {
        rollingSum += candles[i].close;
        if (i >= safePeriod) {
            rollingSum -= candles[i - safePeriod].close;
        }
        if (i >= safePeriod - 1) {
            result.push({
                time: candles[i].time,
                value: rollingSum / safePeriod,
            });
        }
    }

    return result;
}

export function calculateEMA(candles: CandleData[], period: number): SeriesDataPoint[] {
    const safePeriod = Math.max(1, Math.floor(period));
    if (candles.length < safePeriod) return [];

    const multiplier = 2 / (safePeriod + 1);
    const result: SeriesDataPoint[] = [];

    let sum = 0;
    for (let i = 0; i < safePeriod; i += 1) {
        sum += candles[i].close;
    }

    let ema = sum / safePeriod;
    result.push({
        time: candles[safePeriod - 1].time,
        value: ema,
    });

    for (let i = safePeriod; i < candles.length; i += 1) {
        ema = (candles[i].close - ema) * multiplier + ema;
        result.push({
            time: candles[i].time,
            value: ema,
        });
    }

    return result;
}

export interface BollingerBandsResult {
    upper: SeriesDataPoint[];
    middle: SeriesDataPoint[];
    lower: SeriesDataPoint[];
}

export function calculateBB(candles: CandleData[], period: number, stdDevMultiplier: number): BollingerBandsResult {
    const safePeriod = Math.max(1, Math.floor(period));
    if (candles.length < safePeriod) {
        return { upper: [], middle: [], lower: [] };
    }

    const upper: SeriesDataPoint[] = [];
    const middle: SeriesDataPoint[] = [];
    const lower: SeriesDataPoint[] = [];

    for (let i = safePeriod - 1; i < candles.length; i += 1) {
        let sum = 0;
        for (let j = i - safePeriod + 1; j <= i; j += 1) {
            sum += candles[j].close;
        }
        const mean = sum / safePeriod;

        let varianceSum = 0;
        for (let j = i - safePeriod + 1; j <= i; j += 1) {
            const diff = candles[j].close - mean;
            varianceSum += diff * diff;
        }
        const stdDev = Math.sqrt(varianceSum / safePeriod);
        const time = candles[i].time;

        middle.push({ time, value: mean });
        upper.push({ time, value: mean + stdDevMultiplier * stdDev });
        lower.push({ time, value: mean - stdDevMultiplier * stdDev });
    }

    return { upper, middle, lower };
}

export function calculateRSI(candles: CandleData[], period: number): SeriesDataPoint[] {
    const safePeriod = Math.max(1, Math.floor(period));
    if (candles.length <= safePeriod) return [];

    const result: SeriesDataPoint[] = [];
    let gainSum = 0;
    let lossSum = 0;

    for (let i = 1; i <= safePeriod; i += 1) {
        const change = candles[i].close - candles[i - 1].close;
        if (change > 0) {
            gainSum += change;
        } else {
            lossSum -= change;
        }
    }

    let avgGain = gainSum / safePeriod;
    let avgLoss = lossSum / safePeriod;

    const toRsi = (gain: number, loss: number): number => {
        if (loss === 0) return gain === 0 ? 50 : 100;
        const rs = gain / loss;
        return 100 - 100 / (1 + rs);
    };

    result.push({
        time: candles[safePeriod].time,
        value: toRsi(avgGain, avgLoss),
    });

    for (let i = safePeriod + 1; i < candles.length; i += 1) {
        const change = candles[i].close - candles[i - 1].close;
        const gain = change > 0 ? change : 0;
        const loss = change < 0 ? -change : 0;

        avgGain = (avgGain * (safePeriod - 1) + gain) / safePeriod;
        avgLoss = (avgLoss * (safePeriod - 1) + loss) / safePeriod;

        result.push({
            time: candles[i].time,
            value: toRsi(avgGain, avgLoss),
        });
    }

    return result;
}

export interface MacdResult {
    macd: SeriesDataPoint[];
    signal: SeriesDataPoint[];
    histogram: SeriesDataPoint[];
}

export function calculateMACD(
    candles: CandleData[],
    fastPeriod: number,
    slowPeriod: number,
    signalPeriod: number,
    upColor = '#22E58B',
    downColor = '#F43F5E',
): MacdResult {
    const safeFast = Math.max(1, Math.floor(fastPeriod));
    const safeSlow = Math.max(safeFast + 1, Math.floor(slowPeriod));
    const safeSignal = Math.max(1, Math.floor(signalPeriod));

    if (candles.length < safeSlow) {
        return { macd: [], signal: [], histogram: [] };
    }

    const fastEma = calculateEMA(candles, safeFast);
    const slowEma = calculateEMA(candles, safeSlow);

    const fastByTime = new Map<number, number>();
    for (const point of fastEma) {
        fastByTime.set(point.time, point.value);
    }

    const macd: SeriesDataPoint[] = [];
    for (const slowPoint of slowEma) {
        const fastValue = fastByTime.get(slowPoint.time);
        if (fastValue !== undefined) {
            macd.push({
                time: slowPoint.time,
                value: fastValue - slowPoint.value,
            });
        }
    }

    if (macd.length < safeSignal) {
        return { macd, signal: [], histogram: [] };
    }

    const signal: SeriesDataPoint[] = [];
    const histogram: SeriesDataPoint[] = [];
    const signalMultiplier = 2 / (safeSignal + 1);

    let signalSum = 0;
    for (let i = 0; i < safeSignal; i += 1) {
        signalSum += macd[i].value;
    }

    let signalValue = signalSum / safeSignal;
    const firstTime = macd[safeSignal - 1].time;
    const firstHist = macd[safeSignal - 1].value - signalValue;

    signal.push({ time: firstTime, value: signalValue });
    histogram.push({
        time: firstTime,
        value: firstHist,
        color: firstHist >= 0 ? upColor : downColor,
    });

    for (let i = safeSignal; i < macd.length; i += 1) {
        signalValue = (macd[i].value - signalValue) * signalMultiplier + signalValue;
        const histValue = macd[i].value - signalValue;
        signal.push({ time: macd[i].time, value: signalValue });
        histogram.push({
            time: macd[i].time,
            value: histValue,
            color: histValue >= 0 ? upColor : downColor,
        });
    }

    return { macd, signal, histogram };
}

export function calculateVWAP(candles: CandleData[]): SeriesDataPoint[] {
    if (candles.length === 0) return [];

    const result: SeriesDataPoint[] = [];
    let currentDay = -1;
    let cumPV = 0;
    let cumVol = 0;

    for (const candle of candles) {
        const day = Math.floor(candle.time / 86400);
        if (day !== currentDay) {
            currentDay = day;
            cumPV = 0;
            cumVol = 0;
        }

        const typicalPrice = (candle.high + candle.low + candle.close) / 3;
        const vol = Math.max(0, candle.volume);
        cumPV += typicalPrice * vol;
        cumVol += vol;

        result.push({
            time: candle.time,
            value: cumVol > 0 ? cumPV / cumVol : typicalPrice,
        });
    }

    return result;
}

export function calculateATR(candles: CandleData[], period: number): SeriesDataPoint[] {
    const safePeriod = Math.max(1, Math.floor(period));
    if (candles.length < safePeriod) return [];

    const tr: number[] = [];
    for (let i = 0; i < candles.length; i += 1) {
        const highLow = candles[i].high - candles[i].low;
        if (i === 0) {
            tr.push(highLow);
        } else {
            const prevClose = candles[i - 1].close;
            tr.push(Math.max(highLow, Math.abs(candles[i].high - prevClose), Math.abs(candles[i].low - prevClose)));
        }
    }

    let trSum = 0;
    for (let i = 0; i < safePeriod; i += 1) {
        trSum += tr[i];
    }

    let atr = trSum / safePeriod;
    const result: SeriesDataPoint[] = [
        {
            time: candles[safePeriod - 1].time,
            value: atr,
        },
    ];

    for (let i = safePeriod; i < candles.length; i += 1) {
        atr = (atr * (safePeriod - 1) + tr[i]) / safePeriod;
        result.push({
            time: candles[i].time,
            value: atr,
        });
    }

    return result;
}

export interface StochasticResult {
    k: SeriesDataPoint[];
    d: SeriesDataPoint[];
}

export function calculateStoch(
    candles: CandleData[],
    kPeriod: number,
    kSmooth: number,
    dPeriod: number,
): StochasticResult {
    const safeKPeriod = Math.max(1, Math.floor(kPeriod));
    const safeKSmooth = Math.max(1, Math.floor(kSmooth));
    const safeDPeriod = Math.max(1, Math.floor(dPeriod));

    if (candles.length < safeKPeriod) {
        return { k: [], d: [] };
    }

    const rawK: SeriesDataPoint[] = [];
    for (let i = safeKPeriod - 1; i < candles.length; i += 1) {
        let highestHigh = -Infinity;
        let lowestLow = Infinity;
        for (let j = i - safeKPeriod + 1; j <= i; j += 1) {
            if (candles[j].high > highestHigh) highestHigh = candles[j].high;
            if (candles[j].low < lowestLow) lowestLow = candles[j].low;
        }
        const range = highestHigh - lowestLow;
        const val = range === 0 ? 50 : ((candles[i].close - lowestLow) / range) * 100;
        rawK.push({ time: candles[i].time, value: val });
    }

    if (rawK.length < safeKSmooth) {
        return { k: [], d: [] };
    }

    const k: SeriesDataPoint[] = [];
    let kSum = 0;
    for (let i = 0; i < rawK.length; i += 1) {
        kSum += rawK[i].value;
        if (i >= safeKSmooth) {
            kSum -= rawK[i - safeKSmooth].value;
        }
        if (i >= safeKSmooth - 1) {
            k.push({
                time: rawK[i].time,
                value: kSum / safeKSmooth,
            });
        }
    }

    if (k.length < safeDPeriod) {
        return { k, d: [] };
    }

    const d: SeriesDataPoint[] = [];
    let dSum = 0;
    for (let i = 0; i < k.length; i += 1) {
        dSum += k[i].value;
        if (i >= safeDPeriod) {
            dSum -= k[i - safeDPeriod].value;
        }
        if (i >= safeDPeriod - 1) {
            d.push({
                time: k[i].time,
                value: dSum / safeDPeriod,
            });
        }
    }

    return { k, d };
}

export function calculateSupertrend(
    candles: CandleData[],
    period: number,
    multiplier: number,
    upColor = '#22E58B',
    downColor = '#F43F5E',
): SeriesDataPoint[] {
    const safePeriod = Math.max(1, Math.floor(period));
    if (candles.length < safePeriod) return [];

    const atrSeries = calculateATR(candles, safePeriod);
    if (atrSeries.length === 0) return [];

    const result: SeriesDataPoint[] = [];
    const startIdx = safePeriod - 1;

    let finalUpper = 0;
    let finalLower = 0;
    let isUpTrend = true;

    for (let offset = 0; offset < atrSeries.length; offset += 1) {
        const i = startIdx + offset;
        const candle = candles[i];
        const atr = atrSeries[offset].value;
        const hl2 = (candle.high + candle.low) / 2;
        const basicUpper = hl2 + multiplier * atr;
        const basicLower = hl2 - multiplier * atr;

        if (offset === 0) {
            finalUpper = basicUpper;
            finalLower = basicLower;
            isUpTrend = candle.close >= hl2;
        } else {
            const prevClose = candles[i - 1].close;
            const prevFinalUpper = finalUpper;
            const prevFinalLower = finalLower;

            finalUpper = basicUpper < prevFinalUpper || prevClose > prevFinalUpper ? basicUpper : prevFinalUpper;
            finalLower = basicLower > prevFinalLower || prevClose < prevFinalLower ? basicLower : prevFinalLower;

            if (isUpTrend) {
                isUpTrend = candle.close >= finalLower;
            } else {
                isUpTrend = candle.close > finalUpper;
            }
        }

        result.push({
            time: candle.time,
            value: isUpTrend ? finalLower : finalUpper,
            color: isUpTrend ? upColor : downColor,
        });
    }

    return result;
}
