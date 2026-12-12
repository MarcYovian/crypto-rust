export interface CandleData {
    time: number;
    open: number;
    high: number;
    low: number;
    close: number;
    volume: number;
    is_closed?: boolean;
}

export type IndicatorType = 'EMA' | 'SMA' | 'RSI' | 'MACD' | 'BB' | 'VWAP' | 'ATR' | 'STOCH' | 'SUPERTREND';

export type IndicatorPaneMode = 'overlay' | 'separate';

export interface IndicatorParamSchema {
    key: string;
    label: string;
    min: number;
    max: number;
    step: number;
}

export interface IndicatorStyleSchema {
    key: string;
    label: string;
}

export interface LayoutIndicatorItem {
    id: string;
    indicator_type: IndicatorType;
    pane_index: number;
    params: Record<string, number>;
    style: Record<string, string | number>;
    sort_order: number;
    is_visible: boolean;
}

export interface SeriesDataPoint {
    time: number;
    value: number;
    color?: string;
}

export interface SeriesOutput {
    key: string;
    label: string;
    seriesType: 'line' | 'histogram';
    color: string;
    lineWidth: number;
    data: SeriesDataPoint[];
}

export interface ComputedIndicatorOutput {
    indicatorId: string;
    indicatorType: IndicatorType;
    paneMode: IndicatorPaneMode;
    paneIndex: number;
    label: string;
    series: SeriesOutput[];
}

export interface IndicatorDefinition {
    type: IndicatorType;
    label: string;
    shortLabel: string;
    paneMode: IndicatorPaneMode;
    defaultParams: Record<string, number>;
    defaultStyle: Record<string, string | number>;
    paramSchemas: IndicatorParamSchema[];
    styleSchemas: IndicatorStyleSchema[];
    calculate: (
        candles: CandleData[],
        params: Record<string, number>,
        style: Record<string, string | number>,
    ) => SeriesOutput[];
    updateLastPoint: (
        candles: CandleData[],
        prevSeries: SeriesOutput[],
        params: Record<string, number>,
        style: Record<string, string | number>,
    ) => SeriesOutput[];
}
