import { LineStyle } from 'lightweight-charts';
import type { CreatePriceLineOptions, SeriesMarkerBar, Time, UTCTimestamp } from 'lightweight-charts';
import { getTimeframeSeconds } from '@/lib/chart/transforms';
import type { CandleData } from '@/lib/indicators/types';
import type { ChartTimeframe, TradeSummaryDto, TradeTargetDto } from '@/types';

const OPEN_STATUSES: ReadonlySet<string> = new Set(['OPEN', 'PARTIALLY_CLOSED']);
const PENDING_STATUSES: ReadonlySet<string> = new Set(['WAITING_ENTRY', 'EXECUTING']);
const HIDDEN_TARGET_STATUSES: ReadonlySet<string> = new Set(['HIT', 'CANCELLED', 'CANCELED']);

// Obsidian Nebula semantic palette tokens (from DESIGN.md)
const COLOR_ENTRY_OPEN = '#38BDF8';
const COLOR_ENTRY_PENDING = '#FACC15';
const COLOR_SL = '#F43F5E';
const COLOR_TP = '#22E58B';
const COLOR_TEXT_INVERSE = '#090A0F';
const COLOR_TEXT_LIGHT = '#FFFFFF';

export interface PositionPriceLineSpec {
    kind: 'entry' | 'sl' | 'tp';
    options: CreatePriceLineOptions;
}

export interface PositionZoneSpec {
    tradeId: string;
    isPending: boolean;
    entryPrice: number;
    stopLossPrice: number | null;
    furthestTpPrice: number | null;
    openedAtEpoch: number | null;
    snappedCandleTime: number | null;
}

export interface PositionOverlayDescriptor {
    tradeId: string;
    isOpen: boolean;
    isLong: boolean;
    sideLabel: string;
    leverage: number;
    entryPrice: number;
    remainingQty: number;
    prefix: string;
    entryLine: PositionPriceLineSpec;
    otherLines: PositionPriceLineSpec[];
    zone: PositionZoneSpec;
}

export function toFinitePositiveNumber(value: string | number | null | undefined): number | null {
    if (value === null || value === undefined || value === '') return null;
    const parsed = typeof value === 'number' ? value : Number(value);
    if (!Number.isFinite(parsed) || parsed <= 0) return null;
    return parsed;
}

export function toFiniteNumber(value: string | number | null | undefined): number | null {
    if (value === null || value === undefined || value === '') return null;
    const parsed = typeof value === 'number' ? value : Number(value);
    return Number.isFinite(parsed) ? parsed : null;
}

export function isOpenPositionStatus(status: string): boolean {
    return OPEN_STATUSES.has(status.trim().toUpperCase());
}

export function isPendingPositionStatus(status: string): boolean {
    return PENDING_STATUSES.has(status.trim().toUpperCase());
}

export function isVisiblePositionStatus(status: string): boolean {
    const normalized = status.trim().toUpperCase();
    return OPEN_STATUSES.has(normalized) || PENDING_STATUSES.has(normalized);
}

export function isLongSide(side: string): boolean {
    const normalized = side.trim().toUpperCase();
    return normalized === 'LONG' || normalized === 'BUY';
}

export function formatSideLabel(side: string): string {
    const normalized = side.trim().toUpperCase();
    if (normalized === 'LONG' || normalized === 'BUY') return 'LONG';
    if (normalized === 'SHORT' || normalized === 'SELL') return 'SHORT';
    return normalized;
}

export function resolveEntryPrice(trade: TradeSummaryDto): number | null {
    if (isOpenPositionStatus(trade.status)) {
        return toFinitePositiveNumber(trade.executed_entry) ?? toFinitePositiveNumber(trade.planned_entry);
    }
    if (isPendingPositionStatus(trade.status)) {
        return toFinitePositiveNumber(trade.planned_entry);
    }
    return null;
}

export function getVisibleActiveTrades(trades: readonly TradeSummaryDto[], instrumentId?: number): TradeSummaryDto[] {
    return trades.filter((trade) => {
        if (instrumentId !== undefined && trade.instrument.id !== instrumentId) {
            return false;
        }
        if (!isVisiblePositionStatus(trade.status)) {
            return false;
        }
        return resolveEntryPrice(trade) !== null;
    });
}

export function parseOpenedAtSeconds(openedAt: string | number | null | undefined): number | null {
    if (openedAt === null || openedAt === undefined || openedAt === '') return null;
    if (typeof openedAt === 'number') {
        if (!Number.isFinite(openedAt) || openedAt <= 0) return null;
        return openedAt > 1e12 ? Math.floor(openedAt / 1000) : Math.floor(openedAt);
    }
    const trimmed = openedAt.trim();
    if (/^\d+(\.\d+)?$/.test(trimmed)) {
        const numeric = Number(trimmed);
        if (!Number.isFinite(numeric) || numeric <= 0) return null;
        return numeric > 1e12 ? Math.floor(numeric / 1000) : Math.floor(numeric);
    }
    const ms = Date.parse(trimmed);
    if (!Number.isFinite(ms) || ms <= 0) return null;
    return Math.floor(ms / 1000);
}

export function snapTimeToCandle(
    targetSec: number,
    candles: readonly { time: number }[],
    timeframeSeconds: number,
): number | null {
    if (candles.length === 0 || !Number.isFinite(targetSec)) return null;

    const first = candles[0].time;
    const last = candles[candles.length - 1].time;

    if (targetSec < first) {
        return first - targetSec <= timeframeSeconds ? first : null;
    }
    if (targetSec >= last) {
        return targetSec - last <= timeframeSeconds * 2 ? last : null;
    }

    let lo = 0;
    let hi = candles.length - 1;
    while (lo < hi) {
        const mid = (lo + hi + 1) >> 1;
        if (candles[mid].time <= targetSec) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }

    const baseTime = candles[lo].time;
    if (targetSec - baseTime < timeframeSeconds) {
        return baseTime;
    }

    const nextTime = candles[lo + 1]?.time;
    if (nextTime === undefined) return baseTime;
    return Math.abs(targetSec - baseTime) <= Math.abs(nextTime - targetSec) ? baseTime : nextTime;
}

export function computeUnrealizedPnl(
    side: string,
    entryPrice: number,
    currentPrice: number | null,
    remainingQty: number,
): number | null {
    if (
        currentPrice === null ||
        !Number.isFinite(currentPrice) ||
        !Number.isFinite(entryPrice) ||
        !Number.isFinite(remainingQty) ||
        remainingQty <= 0
    ) {
        return null;
    }
    const isLong = isLongSide(side);
    return isLong ? (currentPrice - entryPrice) * remainingQty : (entryPrice - currentPrice) * remainingQty;
}

export function formatUnrealizedPnl(pnl: number): string {
    const normalized = Math.abs(pnl) < 0.005 ? 0 : pnl;
    const sign = normalized >= 0 ? '+' : '-';
    const formatted = Math.abs(normalized).toLocaleString('en-US', {
        minimumFractionDigits: 2,
        maximumFractionDigits: 2,
    });
    return `${sign}$${formatted}`;
}

export function buildEntryLineTitle(params: {
    isOpen: boolean;
    sideLabel: string;
    leverage: number;
    entryPrice: number;
    remainingQty: number;
    currentPrice: number | null;
    prefix: string;
}): string {
    const { isOpen, sideLabel, leverage, entryPrice, remainingQty, currentPrice, prefix } = params;
    const levTag = leverage > 0 ? ` ${leverage}x` : '';

    if (!isOpen) {
        return `${prefix}PENDING ${sideLabel}${levTag}`;
    }

    const pnl = computeUnrealizedPnl(sideLabel, entryPrice, currentPrice, remainingQty);
    const pnlTag = pnl !== null ? ` ${formatUnrealizedPnl(pnl)}` : '';
    return `${prefix}${sideLabel}${levTag}${pnlTag}`;
}

function isBreakEvenPrice(slPrice: number, entryPrice: number): boolean {
    const tolerance = 1e-9 * Math.max(1, Math.abs(entryPrice));
    return Math.abs(slPrice - entryPrice) <= tolerance;
}

function getActiveTargets(targets: readonly TradeTargetDto[] | undefined): TradeTargetDto[] {
    if (!Array.isArray(targets) || targets.length === 0) return [];
    return targets
        .filter((t) => !HIDDEN_TARGET_STATUSES.has(t.status.trim().toUpperCase()))
        .slice()
        .sort((a, b) => a.target_index - b.target_index);
}

function formatTargetAllocation(allocationPct: string): string {
    const parsed = toFiniteNumber(allocationPct);
    if (parsed === null || parsed <= 0) return '';
    return ` ${Number(parsed.toFixed(2))}%`;
}

function findFurthestTpPrice(
    activeTargets: readonly TradeTargetDto[],
    entryPrice: number,
    isLong: boolean,
): number | null {
    const prices = activeTargets
        .map((t) => toFinitePositiveNumber(t.target_price))
        .filter((p): p is number => p !== null);

    if (prices.length === 0) return null;

    const directional = prices.filter((p) => (isLong ? p > entryPrice : p < entryPrice));
    const pool = directional.length > 0 ? directional : prices;
    return isLong ? Math.max(...pool) : Math.min(...pool);
}

export function buildPositionOverlays(params: {
    trades: readonly TradeSummaryDto[];
    instrumentId: number;
    currentPrice: number | null;
    candles: readonly CandleData[];
    timeframe: ChartTimeframe;
}): PositionOverlayDescriptor[] {
    const { trades, instrumentId, currentPrice, candles, timeframe } = params;
    const visibleTrades = getVisibleActiveTrades(trades, instrumentId);
    if (visibleTrades.length === 0) return [];

    const usePrefix = visibleTrades.length > 1;
    const tfSec = getTimeframeSeconds(timeframe);

    const descriptors: PositionOverlayDescriptor[] = [];

    visibleTrades.forEach((trade, idx) => {
        const entryPrice = resolveEntryPrice(trade);
        if (entryPrice === null) return;

        const isOpen = isOpenPositionStatus(trade.status);
        const isLong = isLongSide(trade.side);
        const sideLabel = formatSideLabel(trade.side);
        const prefix = usePrefix ? `#${idx + 1} ` : '';
        const remainingQty = toFiniteNumber(trade.remaining_qty) ?? 0;

        const entryTitle = buildEntryLineTitle({
            isOpen,
            sideLabel,
            leverage: trade.leverage,
            entryPrice,
            remainingQty,
            currentPrice,
            prefix,
        });

        const entryLine: PositionPriceLineSpec = {
            kind: 'entry',
            options: {
                price: entryPrice,
                color: isOpen ? COLOR_ENTRY_OPEN : COLOR_ENTRY_PENDING,
                lineWidth: isOpen ? 2 : 1,
                lineStyle: isOpen ? LineStyle.Solid : LineStyle.Dotted,
                axisLabelVisible: true,
                axisLabelColor: isOpen ? COLOR_ENTRY_OPEN : COLOR_ENTRY_PENDING,
                axisLabelTextColor: COLOR_TEXT_INVERSE,
                title: entryTitle,
            },
        };

        const otherLines: PositionPriceLineSpec[] = [];
        const slPrice = toFinitePositiveNumber(trade.current_stop_loss);
        if (slPrice !== null) {
            const slTitle = isBreakEvenPrice(slPrice, entryPrice) ? `${prefix}SL (BEP)` : `${prefix}SL`;
            otherLines.push({
                kind: 'sl',
                options: {
                    price: slPrice,
                    color: COLOR_SL,
                    lineWidth: 1,
                    lineStyle: LineStyle.Dashed,
                    axisLabelVisible: true,
                    axisLabelColor: COLOR_SL,
                    axisLabelTextColor: COLOR_TEXT_LIGHT,
                    title: slTitle,
                },
            });
        }

        const activeTargets = getActiveTargets(trade.targets);
        for (const target of activeTargets) {
            const tpPrice = toFinitePositiveNumber(target.target_price);
            if (tpPrice === null) continue;
            const allocSuffix = formatTargetAllocation(target.allocation_pct);
            otherLines.push({
                kind: 'tp',
                options: {
                    price: tpPrice,
                    color: COLOR_TP,
                    lineWidth: 1,
                    lineStyle: LineStyle.Dashed,
                    axisLabelVisible: true,
                    axisLabelColor: COLOR_TP,
                    axisLabelTextColor: COLOR_TEXT_INVERSE,
                    title: `${prefix}TP${target.target_index}${allocSuffix}`,
                },
            });
        }

        const openedAtEpoch = isOpen ? parseOpenedAtSeconds(trade.opened_at) : null;
        const snappedCandleTime = openedAtEpoch !== null ? snapTimeToCandle(openedAtEpoch, candles, tfSec) : null;
        const furthestTpPrice = findFurthestTpPrice(activeTargets, entryPrice, isLong);

        descriptors.push({
            tradeId: trade.id,
            isOpen,
            isLong,
            sideLabel,
            leverage: trade.leverage,
            entryPrice,
            remainingQty,
            prefix,
            entryLine,
            otherLines,
            zone: {
                tradeId: trade.id,
                isPending: !isOpen,
                entryPrice,
                stopLossPrice: slPrice,
                furthestTpPrice,
                openedAtEpoch,
                snappedCandleTime,
            },
        });
    });

    return descriptors;
}

export function buildPositionMarkers(params: {
    trades: readonly TradeSummaryDto[];
    instrumentId: number;
    candles: readonly CandleData[];
    timeframe: ChartTimeframe;
}): SeriesMarkerBar<Time>[] {
    const { trades, instrumentId, candles, timeframe } = params;
    if (candles.length === 0) return [];

    const visibleTrades = getVisibleActiveTrades(trades, instrumentId);
    if (visibleTrades.length === 0) return [];

    const usePrefix = visibleTrades.length > 1;
    const tfSec = getTimeframeSeconds(timeframe);
    const markers: SeriesMarkerBar<Time>[] = [];

    visibleTrades.forEach((trade, idx) => {
        if (!isOpenPositionStatus(trade.status)) return;

        const openedAtEpoch = parseOpenedAtSeconds(trade.opened_at);
        if (openedAtEpoch === null) return;

        const snapped = snapTimeToCandle(openedAtEpoch, candles, tfSec);
        if (snapped === null) return;

        const isLong = isLongSide(trade.side);
        const sideLabel = formatSideLabel(trade.side);
        const prefix = usePrefix ? `#${idx + 1} ` : '';

        markers.push({
            id: `entry-${trade.id}`,
            time: snapped as UTCTimestamp,
            position: isLong ? 'belowBar' : 'aboveBar',
            shape: isLong ? 'arrowUp' : 'arrowDown',
            color: isLong ? COLOR_TP : COLOR_SL,
            text: `${prefix}${sideLabel}`,
            size: 1,
        });
    });

    markers.sort((a, b) => Number(a.time) - Number(b.time));
    return markers;
}
