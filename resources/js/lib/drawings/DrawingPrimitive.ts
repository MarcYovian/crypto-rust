import type {
    IChartApiBase,
    IPrimitivePaneRenderer,
    IPrimitivePaneView,
    ISeriesApi,
    ISeriesPrimitive,
    PrimitivePaneViewZOrder,
    SeriesAttachedParameter,
    SeriesType,
    Time,
} from 'lightweight-charts';

type CanvasTarget = Parameters<IPrimitivePaneRenderer['draw']>[0];
import { FIB_DEFAULT_LEVELS } from '@/lib/drawings/types';
import type { DrawingCoordConverter, DrawingDraft, HitTestResult } from '@/lib/drawings/types';
import type { ChartDrawingDto, DrawingPoint, DrawingStyle, PersistedDrawingToolType } from '@/types';

const HIT_TOLERANCE_PX = 8;
const ANCHOR_RADIUS_PX = 4.5;

function hexToRgba(hex: string, alpha: number): string {
    const clean = hex.replace('#', '').trim();
    if (clean.length === 3) {
        const r = Number.parseInt(clean[0] + clean[0], 16);
        const g = Number.parseInt(clean[1] + clean[1], 16);
        const b = Number.parseInt(clean[2] + clean[2], 16);
        if (Number.isFinite(r) && Number.isFinite(g) && Number.isFinite(b)) {
            return `rgba(${r}, ${g}, ${b}, ${alpha})`;
        }
    }
    if (clean.length === 6) {
        const r = Number.parseInt(clean.slice(0, 2), 16);
        const g = Number.parseInt(clean.slice(2, 4), 16);
        const b = Number.parseInt(clean.slice(4, 6), 16);
        if (Number.isFinite(r) && Number.isFinite(g) && Number.isFinite(b)) {
            return `rgba(${r}, ${g}, ${b}, ${alpha})`;
        }
    }
    return `rgba(155, 130, 255, ${alpha})`;
}

function formatPrice(value: number, scale: number): string {
    if (!Number.isFinite(value)) return '—';
    const safeScale = Math.max(0, Math.min(8, scale));
    return value.toLocaleString('en-US', {
        minimumFractionDigits: safeScale,
        maximumFractionDigits: safeScale,
    });
}

function formatDurationSpan(seconds: number): string {
    const abs = Math.abs(Math.round(seconds));
    if (abs < 60) return `${abs}s`;
    const mins = Math.floor(abs / 60);
    if (mins < 60) return `${mins}m`;
    const hours = Math.floor(mins / 60);
    const remMins = mins % 60;
    if (hours < 24) return remMins > 0 ? `${hours}h ${remMins}m` : `${hours}h`;
    const days = Math.floor(hours / 24);
    const remHours = hours % 24;
    return remHours > 0 ? `${days}d ${remHours}h` : `${days}d`;
}

function distToSegment(px: number, py: number, x1: number, y1: number, x2: number, y2: number): number {
    const dx = x2 - x1;
    const dy = y2 - y1;
    const lenSq = dx * dx + dy * dy;
    if (lenSq === 0) return Math.hypot(px - x1, py - y1);
    const t = Math.max(0, Math.min(1, ((px - x1) * dx + (py - y1) * dy) / lenSq));
    const projX = x1 + t * dx;
    const projY = y1 + t * dy;
    return Math.hypot(px - projX, py - projY);
}

function distToRay(px: number, py: number, x1: number, y1: number, x2: number, y2: number): number {
    const dx = x2 - x1;
    const dy = y2 - y1;
    const lenSq = dx * dx + dy * dy;
    if (lenSq === 0) return Math.hypot(px - x1, py - y1);
    const t = Math.max(0, ((px - x1) * dx + (py - y1) * dy) / lenSq);
    const projX = x1 + t * dx;
    const projY = y1 + t * dy;
    return Math.hypot(px - projX, py - projY);
}

function drawRoundedRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number): void {
    const radius = Math.min(r, w / 2, h / 2);
    ctx.beginPath();
    ctx.moveTo(x + radius, y);
    ctx.lineTo(x + w - radius, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + radius);
    ctx.lineTo(x + w, y + h - radius);
    ctx.quadraticCurveTo(x + w, y + h, x + w - radius, y + h);
    ctx.lineTo(x + radius, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - radius);
    ctx.lineTo(x, y + radius);
    ctx.quadraticCurveTo(x, y, x + radius, y);
    ctx.closePath();
}

function resolvePositionPoints(
    toolType: 'long_position' | 'short_position',
    points: DrawingPoint[],
): { entry: DrawingPoint; tp: DrawingPoint; sl: DrawingPoint } | null {
    if (points.length < 2) return null;
    const p0 = points[0];
    const p1 = points[1];
    if (points.length >= 3) {
        return { entry: p0, tp: p1, sl: points[2] };
    }
    const isLong = toolType === 'long_position';
    const delta = p1.price - p0.price;
    const movedInProfitDir = isLong ? delta >= 0 : delta <= 0;
    if (movedInProfitDir) {
        const tpPrice = p1.price;
        const slPrice = p0.price - (tpPrice - p0.price) * 0.5;
        return {
            entry: p0,
            tp: { time: p1.time, price: tpPrice },
            sl: { time: p1.time, price: slPrice },
        };
    }
    const slPrice = p1.price;
    const tpPrice = p0.price + (p0.price - slPrice) * 2;
    return {
        entry: p0,
        tp: { time: p1.time, price: tpPrice },
        sl: { time: p1.time, price: slPrice },
    };
}

export function hitTestDrawings(
    x: number,
    y: number,
    drawings: ChartDrawingDto[],
    selectedId: string | null,
    coords: DrawingCoordConverter,
): HitTestResult | null {
    // 1. Prioritize anchor handles of currently selected drawing
    if (selectedId) {
        const selected = drawings.find((d) => d.id === selectedId && d.is_visible);
        if (selected) {
            const anchors = getDrawingAnchors(selected);
            for (let i = 0; i < anchors.length; i++) {
                const ax = coords.timeToX(anchors[i].time);
                const ay = coords.priceToY(anchors[i].price);
                if (ax !== null && ay !== null && Math.hypot(x - ax, y - ay) <= HIT_TOLERANCE_PX + 2) {
                    return { drawingId: selected.id, anchorIndex: i };
                }
            }
        }
    }

    // 2. Check all visible drawings top-to-bottom (reverse array order)
    for (let i = drawings.length - 1; i >= 0; i--) {
        const d = drawings[i];
        if (!d.is_visible || d.points.length === 0) continue;

        const anchors = getDrawingAnchors(d);
        for (let a = 0; a < anchors.length; a++) {
            const ax = coords.timeToX(anchors[a].time);
            const ay = coords.priceToY(anchors[a].price);
            if (ax !== null && ay !== null && Math.hypot(x - ax, y - ay) <= HIT_TOLERANCE_PX) {
                return { drawingId: d.id, anchorIndex: a };
            }
        }

        const p0 = d.points[0];
        const x1 = coords.timeToX(p0.time);
        const y1 = coords.priceToY(p0.price);

        switch (d.tool_type) {
            case 'hline': {
                if (y1 !== null && Math.abs(y - y1) <= HIT_TOLERANCE_PX) {
                    return { drawingId: d.id, anchorIndex: null };
                }
                break;
            }
            case 'vline': {
                if (x1 !== null && Math.abs(x - x1) <= HIT_TOLERANCE_PX) {
                    return { drawingId: d.id, anchorIndex: null };
                }
                break;
            }
            case 'text': {
                if (x1 !== null && y1 !== null) {
                    const label = (typeof d.style?.text === 'string' && d.style.text.trim()) || 'Note';
                    const boxW = Math.max(48, label.length * 7.5 + 18);
                    const boxH = 24;
                    if (x >= x1 - 4 && x <= x1 + boxW + 4 && y >= y1 - boxH / 2 - 4 && y <= y1 + boxH / 2 + 4) {
                        return { drawingId: d.id, anchorIndex: null };
                    }
                }
                break;
            }
            case 'trendline': {
                const p1 = d.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = coords.timeToX(p1.time);
                const y2 = coords.priceToY(p1.price);
                if (x2 !== null && y2 !== null && distToSegment(x, y, x1, y1, x2, y2) <= HIT_TOLERANCE_PX) {
                    return { drawingId: d.id, anchorIndex: null };
                }
                break;
            }
            case 'ray': {
                const p1 = d.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = coords.timeToX(p1.time);
                const y2 = coords.priceToY(p1.price);
                if (x2 !== null && y2 !== null && distToRay(x, y, x1, y1, x2, y2) <= HIT_TOLERANCE_PX) {
                    return { drawingId: d.id, anchorIndex: null };
                }
                break;
            }
            case 'rectangle': {
                const p1 = d.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = coords.timeToX(p1.time);
                const y2 = coords.priceToY(p1.price);
                if (x2 === null || y2 === null) break;
                const minX = Math.min(x1, x2) - 4;
                const maxX = Math.max(x1, x2) + 4;
                const minY = Math.min(y1, y2) - 4;
                const maxY = Math.max(y1, y2) + 4;
                if (x >= minX && x <= maxX && y >= minY && y <= maxY) {
                    return { drawingId: d.id, anchorIndex: null };
                }
                break;
            }
            case 'fib_retracement': {
                const p1 = d.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = coords.timeToX(p1.time);
                const y2 = coords.priceToY(p1.price);
                if (x2 === null || y2 === null) break;
                const minX = Math.min(x1, x2) - 4;
                const maxX = Math.max(x1, x2) + 4;
                const minY = Math.min(y1, y2) - 6;
                const maxY = Math.max(y1, y2) + 6;
                if (x >= minX && x <= maxX && y >= minY && y <= maxY) {
                    return { drawingId: d.id, anchorIndex: null };
                }
                break;
            }
            case 'long_position':
            case 'short_position': {
                const pos = resolvePositionPoints(d.tool_type, d.points);
                if (!pos) break;
                const ex = coords.timeToX(pos.entry.time);
                const tx = coords.timeToX(pos.tp.time);
                const ey = coords.priceToY(pos.entry.price);
                const ty = coords.priceToY(pos.tp.price);
                const sy = coords.priceToY(pos.sl.price);
                if (ex === null || tx === null || ey === null || ty === null || sy === null) break;
                const leftX = Math.min(ex, tx) - 4;
                const rightX = Math.max(ex, tx) + 4;
                const minY = Math.min(ey, ty, sy) - 4;
                const maxY = Math.max(ey, ty, sy) + 4;
                if (x >= leftX && x <= rightX && y >= minY && y <= maxY) {
                    return { drawingId: d.id, anchorIndex: null };
                }
                break;
            }
        }
    }

    return null;
}

function getDrawingAnchors(d: ChartDrawingDto): DrawingPoint[] {
    if (d.tool_type === 'long_position' || d.tool_type === 'short_position') {
        const pos = resolvePositionPoints(d.tool_type, d.points);
        if (pos) {
            return [pos.entry, pos.tp, pos.sl];
        }
    }
    return d.points;
}

interface RenderableItem {
    id: string | null;
    toolType: PersistedDrawingToolType | 'ruler';
    points: DrawingPoint[];
    style: DrawingStyle;
    isSelected: boolean;
    isDraft: boolean;
}

class DrawingPaneRenderer implements IPrimitivePaneRenderer {
    private readonly items: RenderableItem[];
    private readonly coords: DrawingCoordConverter;
    private readonly priceScale: number;

    constructor(items: RenderableItem[], coords: DrawingCoordConverter, priceScale: number) {
        this.items = items;
        this.coords = coords;
        this.priceScale = priceScale;
    }

    draw(target: CanvasTarget): void {
        target.useMediaCoordinateSpace(({ context: ctx, mediaSize }) => {
            for (const item of this.items) {
                if (item.points.length === 0) continue;
                ctx.save();
                this.renderItem(ctx, item, mediaSize.width, mediaSize.height);
                ctx.restore();
            }
        });
    }

    private renderItem(ctx: CanvasRenderingContext2D, item: RenderableItem, width: number, height: number): void {
        const color = typeof item.style.color === 'string' && item.style.color ? item.style.color : '#9B82FF';
        const lineWidth =
            typeof item.style.lineWidth === 'number' && item.style.lineWidth > 0 ? item.style.lineWidth : 2;
        const lineStyle = item.style.lineStyle ?? 'solid';

        const applyStrokeStyle = (strokeColor = color, lw = lineWidth, ls = lineStyle) => {
            ctx.strokeStyle = strokeColor;
            ctx.lineWidth = lw;
            if (ls === 'dashed') {
                ctx.setLineDash([6, 4]);
            } else if (ls === 'dotted') {
                ctx.setLineDash([2, 3]);
            } else {
                ctx.setLineDash([]);
            }
        };

        const p0 = item.points[0];
        const x1 = this.coords.timeToX(p0.time);
        const y1 = this.coords.priceToY(p0.price);

        switch (item.toolType) {
            case 'trendline': {
                const p1 = item.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = this.coords.timeToX(p1.time);
                const y2 = this.coords.priceToY(p1.price);
                if (x2 === null || y2 === null) break;

                applyStrokeStyle();
                ctx.beginPath();
                ctx.moveTo(x1, y1);
                ctx.lineTo(x2, y2);
                ctx.stroke();
                break;
            }

            case 'ray': {
                const p1 = item.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = this.coords.timeToX(p1.time);
                const y2 = this.coords.priceToY(p1.price);
                if (x2 === null || y2 === null) break;

                const dx = x2 - x1;
                const dy = y2 - y1;
                const len = Math.hypot(dx, dy);
                applyStrokeStyle();
                ctx.beginPath();
                ctx.moveTo(x1, y1);
                if (len > 0.5) {
                    const maxDim = Math.hypot(width, height) + 2000;
                    const scale = maxDim / len;
                    ctx.lineTo(x1 + dx * scale, y1 + dy * scale);
                } else {
                    ctx.lineTo(x2, y2);
                }
                ctx.stroke();
                break;
            }

            case 'hline': {
                if (y1 === null) break;
                applyStrokeStyle();
                ctx.beginPath();
                ctx.moveTo(0, y1);
                ctx.lineTo(width, y1);
                ctx.stroke();

                // Right-aligned price pill
                const label = formatPrice(p0.price, this.priceScale);
                ctx.font = "600 10px 'JetBrains Mono', 'Inter', monospace";
                const textW = ctx.measureText(label).width;
                const pillW = textW + 12;
                const pillH = 18;
                const pillX = Math.max(4, width - pillW - 6);
                const pillY = y1 - pillH / 2;

                ctx.setLineDash([]);
                ctx.fillStyle = 'rgba(11, 12, 16, 0.92)';
                drawRoundedRect(ctx, pillX, pillY, pillW, pillH, 4);
                ctx.fill();
                ctx.strokeStyle = color;
                ctx.lineWidth = 1;
                ctx.stroke();

                ctx.fillStyle = color;
                ctx.textBaseline = 'middle';
                ctx.fillText(label, pillX + 6, y1 + 0.5);
                break;
            }

            case 'vline': {
                if (x1 === null) break;
                applyStrokeStyle();
                ctx.beginPath();
                ctx.moveTo(x1, 0);
                ctx.lineTo(x1, height);
                ctx.stroke();
                break;
            }

            case 'rectangle': {
                const p1 = item.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = this.coords.timeToX(p1.time);
                const y2 = this.coords.priceToY(p1.price);
                if (x2 === null || y2 === null) break;

                const rx = Math.min(x1, x2);
                const ry = Math.min(y1, y2);
                const rw = Math.abs(x2 - x1);
                const rh = Math.abs(y2 - y1);

                const opacity = typeof item.style.fillOpacity === 'number' ? item.style.fillOpacity : 0.14;
                ctx.fillStyle = hexToRgba(color, opacity);
                ctx.fillRect(rx, ry, rw, rh);

                applyStrokeStyle();
                ctx.strokeRect(rx, ry, rw, rh);
                break;
            }

            case 'fib_retracement': {
                const p1 = item.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = this.coords.timeToX(p1.time);
                const y2 = this.coords.priceToY(p1.price);
                if (x2 === null || y2 === null) break;

                const leftX = Math.min(x1, x2);
                const rightX = Math.max(x1, x2);
                const spanW = Math.max(rightX - leftX, 2);

                const levels =
                    Array.isArray(item.style.levels) && item.style.levels.length > 0
                        ? item.style.levels
                        : FIB_DEFAULT_LEVELS;

                const bandColors = [
                    'rgba(155, 130, 255, 0.07)',
                    'rgba(56, 189, 248, 0.07)',
                    'rgba(34, 229, 139, 0.07)',
                    'rgba(250, 204, 21, 0.07)',
                    'rgba(244, 63, 94, 0.07)',
                    'rgba(155, 130, 255, 0.05)',
                ];

                const computed = levels
                    .map((lvl) => {
                        const price = p0.price + (p1.price - p0.price) * lvl;
                        const y = this.coords.priceToY(price);
                        return { lvl, price, y };
                    })
                    .filter((entry): entry is { lvl: number; price: number; y: number } => entry.y !== null);

                // Shaded bands between adjacent levels
                for (let i = 0; i < computed.length - 1; i++) {
                    const topY = Math.min(computed[i].y, computed[i + 1].y);
                    const bandH = Math.abs(computed[i + 1].y - computed[i].y);
                    ctx.fillStyle = bandColors[i % bandColors.length];
                    ctx.fillRect(leftX, topY, spanW, bandH);
                }

                // Level lines + labels
                ctx.font = "500 10px 'JetBrains Mono', 'Inter', monospace";
                ctx.textBaseline = 'bottom';
                for (const entry of computed) {
                    const isBoundary = entry.lvl === 0 || entry.lvl === 1;
                    applyStrokeStyle(
                        entry.lvl === 0.618 ? '#FACC15' : color,
                        isBoundary ? Math.max(1, lineWidth) : 1,
                        isBoundary ? 'solid' : 'dashed',
                    );
                    ctx.beginPath();
                    ctx.moveTo(leftX, entry.y);
                    ctx.lineTo(leftX + spanW, entry.y);
                    ctx.stroke();

                    ctx.setLineDash([]);
                    ctx.fillStyle = entry.lvl === 0.618 ? '#FACC15' : '#D4D7E5';
                    const text = `${entry.lvl} (${formatPrice(entry.price, this.priceScale)})`;
                    ctx.fillText(text, leftX + 6, entry.y - 3);
                }
                break;
            }

            case 'long_position':
            case 'short_position': {
                const pos = resolvePositionPoints(item.toolType, item.points);
                if (!pos) break;
                const ex = this.coords.timeToX(pos.entry.time);
                const tx = this.coords.timeToX(pos.tp.time);
                const ey = this.coords.priceToY(pos.entry.price);
                const ty = this.coords.priceToY(pos.tp.price);
                const sy = this.coords.priceToY(pos.sl.price);
                if (ex === null || tx === null || ey === null || ty === null || sy === null) break;

                const leftX = Math.min(ex, tx);
                const rightX = Math.max(ex, tx);
                const boxW = Math.max(40, rightX - leftX);

                // TP zone (Emerald)
                const tpTop = Math.min(ey, ty);
                const tpH = Math.abs(ty - ey);
                ctx.fillStyle = 'rgba(34, 229, 139, 0.16)';
                ctx.fillRect(leftX, tpTop, boxW, tpH);
                ctx.strokeStyle = 'rgba(34, 229, 139, 0.65)';
                ctx.lineWidth = 1;
                ctx.strokeRect(leftX, tpTop, boxW, tpH);

                // SL zone (Rose)
                const slTop = Math.min(ey, sy);
                const slH = Math.abs(sy - ey);
                ctx.fillStyle = 'rgba(244, 63, 94, 0.16)';
                ctx.fillRect(leftX, slTop, boxW, slH);
                ctx.strokeStyle = 'rgba(244, 63, 94, 0.65)';
                ctx.lineWidth = 1;
                ctx.strokeRect(leftX, slTop, boxW, slH);

                // Entry line
                ctx.strokeStyle = '#F4F5FA';
                ctx.lineWidth = 1.5;
                ctx.beginPath();
                ctx.moveTo(leftX, ey);
                ctx.lineTo(leftX + boxW, ey);
                ctx.stroke();

                // R:R & % Badge
                const reward = Math.abs(pos.tp.price - pos.entry.price);
                const risk = Math.abs(pos.entry.price - pos.sl.price);
                const rr = risk > 0 ? reward / risk : 0;
                const tpPct = pos.entry.price !== 0 ? (reward / pos.entry.price) * 100 : 0;
                const slPct = pos.entry.price !== 0 ? (risk / pos.entry.price) * 100 : 0;
                const badgeText = `R:R ${rr.toFixed(2)}  |  TP +${tpPct.toFixed(2)}%  |  SL -${slPct.toFixed(2)}%`;

                ctx.font = "600 10px 'JetBrains Mono', 'Inter', monospace";
                const badgeW = ctx.measureText(badgeText).width + 14;
                const badgeH = 18;
                const badgeX = leftX + 4;
                const badgeY = ey - badgeH - 4;

                ctx.fillStyle = 'rgba(11, 12, 16, 0.90)';
                drawRoundedRect(ctx, badgeX, badgeY, badgeW, badgeH, 4);
                ctx.fill();
                ctx.strokeStyle = 'rgba(255, 255, 255, 0.14)';
                ctx.lineWidth = 1;
                ctx.stroke();

                ctx.fillStyle = '#F4F5FA';
                ctx.textBaseline = 'middle';
                ctx.fillText(badgeText, badgeX + 7, badgeY + badgeH / 2 + 0.5);
                break;
            }

            case 'text': {
                if (x1 === null || y1 === null) break;
                const label = (typeof item.style.text === 'string' && item.style.text.trim()) || 'Note';
                ctx.font = "500 12px 'Inter', ui-sans-serif, system-ui, sans-serif";
                const textW = ctx.measureText(label).width;
                const pillW = textW + 18;
                const pillH = 24;
                const pillX = x1;
                const pillY = y1 - pillH / 2;

                ctx.fillStyle = 'rgba(19, 20, 28, 0.90)';
                drawRoundedRect(ctx, pillX, pillY, pillW, pillH, 6);
                ctx.fill();
                ctx.strokeStyle = item.isSelected ? '#9B82FF' : color;
                ctx.lineWidth = item.isSelected ? 1.5 : 1;
                ctx.stroke();

                ctx.fillStyle = color;
                ctx.textBaseline = 'middle';
                ctx.fillText(label, pillX + 9, y1 + 0.5);
                break;
            }

            case 'ruler': {
                const p1 = item.points[1];
                if (!p1 || x1 === null || y1 === null) break;
                const x2 = this.coords.timeToX(p1.time);
                const y2 = this.coords.priceToY(p1.price);
                if (x2 === null || y2 === null) break;

                const rx = Math.min(x1, x2);
                const ry = Math.min(y1, y2);
                const rw = Math.abs(x2 - x1);
                const rh = Math.abs(y2 - y1);

                const delta = p1.price - p0.price;
                const pct = p0.price !== 0 ? (delta / p0.price) * 100 : 0;
                const isUp = delta >= 0;
                const rulerColor = isUp ? '#22E58B' : '#F43F5E';

                ctx.fillStyle = hexToRgba(rulerColor, 0.14);
                ctx.fillRect(rx, ry, rw, rh);
                ctx.strokeStyle = rulerColor;
                ctx.lineWidth = 1;
                ctx.setLineDash([4, 3]);
                ctx.strokeRect(rx, ry, rw, rh);
                ctx.setLineDash([]);

                const sign = delta >= 0 ? '+' : '';
                const timeSpan = formatDurationSpan(p1.time - p0.time);
                const info = `${sign}${formatPrice(delta, this.priceScale)} (${sign}${pct.toFixed(2)}%)  •  ${timeSpan}`;

                ctx.font = "600 10px 'JetBrains Mono', 'Inter', monospace";
                const badgeW = ctx.measureText(info).width + 14;
                const badgeH = 20;
                const badgeX = Math.max(4, Math.min(width - badgeW - 4, rx + rw / 2 - badgeW / 2));
                const badgeY = Math.max(4, Math.min(height - badgeH - 4, ry + rh + 6));

                ctx.fillStyle = 'rgba(11, 12, 16, 0.92)';
                drawRoundedRect(ctx, badgeX, badgeY, badgeW, badgeH, 5);
                ctx.fill();
                ctx.strokeStyle = rulerColor;
                ctx.lineWidth = 1;
                ctx.stroke();

                ctx.fillStyle = '#F4F5FA';
                ctx.textBaseline = 'middle';
                ctx.fillText(info, badgeX + 7, badgeY + badgeH / 2 + 0.5);
                break;
            }
        }

        // Render anchor handles when selected
        if (item.isSelected && !item.isDraft) {
            const anchors =
                item.toolType === 'long_position' || item.toolType === 'short_position'
                    ? (() => {
                          const pos = resolvePositionPoints(item.toolType, item.points);
                          return pos ? [pos.entry, pos.tp, pos.sl] : item.points;
                      })()
                    : item.points;

            ctx.setLineDash([]);
            for (const anchor of anchors) {
                const ax = this.coords.timeToX(anchor.time);
                const ay = this.coords.priceToY(anchor.price);
                if (ax === null || ay === null) continue;

                ctx.beginPath();
                ctx.arc(ax, ay, ANCHOR_RADIUS_PX, 0, Math.PI * 2);
                ctx.fillStyle = '#0B0C10';
                ctx.fill();
                ctx.strokeStyle = '#9B82FF';
                ctx.lineWidth = 2;
                ctx.stroke();
            }
        }
    }
}

export class DrawingPrimitive implements ISeriesPrimitive<Time> {
    private chart: IChartApiBase<Time> | null = null;
    private series: ISeriesApi<SeriesType, Time> | null = null;
    private requestUpdateCb: (() => void) | null = null;

    private drawings: ChartDrawingDto[] = [];
    private draft: DrawingDraft | null = null;
    private selectedId: string | null = null;
    private hiddenAll = false;
    private priceScale = 2;

    private readonly coordConverter: DrawingCoordConverter = {
        timeToX: (time: number): number | null => {
            if (!this.chart) return null;
            const timeScale = this.chart.timeScale();
            const direct = timeScale.timeToCoordinate(time as Time);
            if (direct !== null) return direct;

            const visibleRange = timeScale.getVisibleRange();
            if (visibleRange && typeof visibleRange.from === 'number' && typeof visibleRange.to === 'number') {
                const fromX = timeScale.timeToCoordinate(visibleRange.from as Time);
                const toX = timeScale.timeToCoordinate(visibleRange.to as Time);
                if (fromX !== null && toX !== null && visibleRange.to !== visibleRange.from) {
                    const ratio = (time - visibleRange.from) / (visibleRange.to - visibleRange.from);
                    return fromX + ratio * (toX - fromX);
                }
                const width = timeScale.width() || 1200;
                if (time < visibleRange.from) return -width;
                if (time > visibleRange.to) return width * 2;
            }
            return null;
        },
        priceToY: (price: number): number | null => {
            if (!this.series) return null;
            return this.series.priceToCoordinate(price);
        },
    };

    private readonly paneView: IPrimitivePaneView = {
        zOrder: (): PrimitivePaneViewZOrder => 'top',
        renderer: (): IPrimitivePaneRenderer | null => {
            const items: RenderableItem[] = [];

            if (!this.hiddenAll) {
                for (const d of this.drawings) {
                    if (!d.is_visible) continue;
                    items.push({
                        id: d.id,
                        toolType: d.tool_type,
                        points: d.points,
                        style: d.style ?? {},
                        isSelected: d.id === this.selectedId,
                        isDraft: false,
                    });
                }
            }

            if (this.draft && this.draft.points.length > 0) {
                items.push({
                    id: null,
                    toolType: this.draft.toolType,
                    points: this.draft.points,
                    style: this.draft.style,
                    isSelected: false,
                    isDraft: true,
                });
            }

            if (items.length === 0) return null;
            return new DrawingPaneRenderer(items, this.coordConverter, this.priceScale);
        },
    };

    attached(param: SeriesAttachedParameter<Time, SeriesType>): void {
        this.chart = param.chart;
        this.series = param.series;
        this.requestUpdateCb = param.requestUpdate;
    }

    detached(): void {
        this.chart = null;
        this.series = null;
        this.requestUpdateCb = null;
    }

    updateAllViews(): void {
        // Coordinates are resolved dynamically during draw() for zero stale viewport state
    }

    paneViews(): readonly IPrimitivePaneView[] {
        return [this.paneView];
    }

    getCoordConverter(): DrawingCoordConverter {
        return this.coordConverter;
    }

    setDrawings(drawings: ChartDrawingDto[]): void {
        this.drawings = drawings;
        this.requestUpdate();
    }

    setDraft(draft: DrawingDraft | null): void {
        this.draft = draft;
        this.requestUpdate();
    }

    setSelectedId(id: string | null): void {
        this.selectedId = id;
        this.requestUpdate();
    }

    setHiddenAll(hidden: boolean): void {
        this.hiddenAll = hidden;
        this.requestUpdate();
    }

    setPriceScale(scale: number): void {
        this.priceScale = scale;
        this.requestUpdate();
    }

    requestUpdate(): void {
        this.requestUpdateCb?.();
    }
}
