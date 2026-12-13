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
import type { PositionZoneSpec } from '@/lib/chart/positionLines';

type CanvasTarget = Parameters<IPrimitivePaneRenderer['draw']>[0];

// Obsidian Nebula semantic fills (DESIGN.md Danger #F43F5E & Success #22E58B)
const RISK_FILL_OPEN = 'rgba(244, 63, 94, 0.11)';
const RISK_FILL_PENDING = 'rgba(244, 63, 94, 0.06)';
const REWARD_FILL_OPEN = 'rgba(34, 229, 139, 0.11)';
const REWARD_FILL_PENDING = 'rgba(34, 229, 139, 0.06)';

interface ZoneCoordResolver {
    resolveLeftX: (zone: PositionZoneSpec, width: number) => number | null;
    priceToY: (price: number) => number | null;
}

class PositionZonePaneRenderer implements IPrimitivePaneRenderer {
    private readonly zones: readonly PositionZoneSpec[];
    private readonly resolver: ZoneCoordResolver;

    constructor(zones: readonly PositionZoneSpec[], resolver: ZoneCoordResolver) {
        this.zones = zones;
        this.resolver = resolver;
    }

    draw(target: CanvasTarget): void {
        target.useMediaCoordinateSpace(({ context: ctx, mediaSize }) => {
            const width = mediaSize.width;
            if (width <= 0) return;

            for (const zone of this.zones) {
                const leftX = this.resolver.resolveLeftX(zone, width);
                if (leftX === null || leftX >= width) continue;

                const boxW = width - leftX;
                if (boxW <= 0) continue;

                const entryY = this.resolver.priceToY(zone.entryPrice);
                if (entryY === null) continue;

                ctx.save();

                if (zone.stopLossPrice !== null) {
                    const slY = this.resolver.priceToY(zone.stopLossPrice);
                    if (slY !== null) {
                        const riskTop = Math.min(entryY, slY);
                        const riskH = Math.abs(slY - entryY);
                        if (riskH > 0.5) {
                            ctx.fillStyle = zone.isPending ? RISK_FILL_PENDING : RISK_FILL_OPEN;
                            ctx.fillRect(leftX, riskTop, boxW, riskH);
                        }
                    }
                }

                if (zone.furthestTpPrice !== null) {
                    const tpY = this.resolver.priceToY(zone.furthestTpPrice);
                    if (tpY !== null) {
                        const rewardTop = Math.min(entryY, tpY);
                        const rewardH = Math.abs(tpY - entryY);
                        if (rewardH > 0.5) {
                            ctx.fillStyle = zone.isPending ? REWARD_FILL_PENDING : REWARD_FILL_OPEN;
                            ctx.fillRect(leftX, rewardTop, boxW, rewardH);
                        }
                    }
                }

                ctx.restore();
            }
        });
    }
}

export class PositionZonePrimitive implements ISeriesPrimitive<Time> {
    private chart: IChartApiBase<Time> | null = null;
    private series: ISeriesApi<SeriesType, Time> | null = null;
    private requestUpdateCb: (() => void) | null = null;

    private zones: PositionZoneSpec[] = [];
    private hidden = false;

    private readonly resolver: ZoneCoordResolver = {
        resolveLeftX: (zone: PositionZoneSpec, width: number): number | null => {
            if (zone.isPending || zone.openedAtEpoch === null) {
                return 0;
            }
            if (!this.chart) return 0;

            const targetTime = zone.snappedCandleTime ?? zone.openedAtEpoch;
            const timeScale = this.chart.timeScale();
            const direct = timeScale.timeToCoordinate(targetTime as Time);
            if (direct !== null && Number.isFinite(direct)) {
                return Math.max(0, direct);
            }

            const visibleRange = timeScale.getVisibleRange();
            if (visibleRange && typeof visibleRange.from === 'number' && typeof visibleRange.to === 'number') {
                if (targetTime <= visibleRange.from) {
                    return 0;
                }
                if (targetTime > visibleRange.to) {
                    return null;
                }
                const fromX = timeScale.timeToCoordinate(visibleRange.from as Time);
                const toX = timeScale.timeToCoordinate(visibleRange.to as Time);
                if (fromX !== null && toX !== null && visibleRange.to !== visibleRange.from) {
                    const ratio = (targetTime - visibleRange.from) / (visibleRange.to - visibleRange.from);
                    const interpolated = fromX + ratio * (toX - fromX);
                    if (interpolated >= width) return null;
                    return Math.max(0, interpolated);
                }
            }

            return 0;
        },
        priceToY: (price: number): number | null => {
            if (!this.series) return null;
            return this.series.priceToCoordinate(price);
        },
    };

    private readonly paneView: IPrimitivePaneView = {
        zOrder: (): PrimitivePaneViewZOrder => 'bottom',
        renderer: (): IPrimitivePaneRenderer | null => {
            if (this.hidden || this.zones.length === 0) {
                return null;
            }
            return new PositionZonePaneRenderer(this.zones, this.resolver);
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
        // Coordinates are computed dynamically on draw() so pan/zoom stay in sync.
    }

    paneViews(): readonly IPrimitivePaneView[] {
        return [this.paneView];
    }

    setZones(zones: PositionZoneSpec[]): void {
        this.zones = zones;
        this.requestUpdate();
    }

    setHidden(hidden: boolean): void {
        this.hidden = hidden;
        this.requestUpdate();
    }

    requestUpdate(): void {
        this.requestUpdateCb?.();
    }
}
