export interface User {
    id: number;
    name: string;
    email: string | null;
    is_active: boolean;
    created_at?: string;
    updated_at?: string;
}

export interface TradingProfile {
    user_id: number;
    risk_per_trade_pct: string | number;
    risk_sizing_mode?: 'PERCENT' | 'STEP';
    risk_balance_step?: string | number | null;
    daily_loss_limit_pct: string | number;
    default_leverage: number;
    max_concurrent_trades: number;
    max_fomo_deviation_pct: string | number;
    default_tp_allocations: string[] | number[];
    is_bot_paused: boolean;
    created_at?: string;
    updated_at?: string;
}

export interface AccountEffectiveRiskPreview {
    exchange_account_id: string;
    exchange_code: string;
    label: string;
    mode: 'PERCENT' | 'STEP';
    risk_pct: string;
    step: string | null;
    snapshot_equity: string | null;
    risk_basis: string | null;
    risk_amount_usdt: string | null;
}

export interface TelegramIdentitySummary {
    user_id: number;
    telegram_user_id: number;
    telegram_username: string | null;
    is_active: boolean;
    linked_at: string;
}

export type CircuitBreakerStatus = 'NORMAL' | 'LOCKED';
export type PositionMode = 'ONE_WAY' | 'HEDGE';

export interface ExchangeOption {
    id: number;
    code: string;
    name: string;
    market_type: string;
    requires_passphrase: boolean;
}

export interface ExchangeAccountSummary {
    id: string;
    exchange_code: string;
    exchange_name?: string | null;
    label: string;
    is_testnet: boolean;
    is_default: boolean;
    is_active: boolean;
    position_mode: PositionMode;
    permissions_verified: boolean;
    api_key_masked: string | null;
    circuit_breaker_status: CircuitBreakerStatus;
    circuit_breaker_until: string | null;
    last_verified_at: string | null;
}

export interface RiskAccountStatus {
    exchange_account_id: string;
    exchange_code: string;
    label: string;
    trade_date: string;
    starting_equity: string;
    current_equity: string;
    cumulative_realized_loss: string;
    cumulative_loss_pct: string;
    daily_loss_limit_pct: string;
    circuit_breaker_status: CircuitBreakerStatus;
    circuit_breaker_until: string | null;
}

export interface AuditLogEntry {
    id: string;
    exchange_account_id: string | null;
    exchange_account_label: string | null;
    exchange_code: string | null;
    event_type: string;
    payload: Record<string, unknown>;
    created_at: string;
}

export interface FlashMessages {
    status?: string | null;
    success?: string | null;
    error?: string | null;
    warning?: string | null;
    info?: string | null;
    telegram_link_token?: string | null;
}

export interface RiskBanner {
    is_bot_paused: boolean;
    locked_accounts_count: number;
}

export interface SharedPageProps {
    [key: string]: unknown;
    name: string;
    auth: {
        user: User | null;
    };
    trading_profile?: TradingProfile | null;
    telegram_identity?: TelegramIdentitySummary | null;
    risk_banner?: RiskBanner | null;
    status?: string | null;
    flash?: FlashMessages;
    errors: Record<string, string>;
}

export type ChartTimeframe = '1m' | '3m' | '5m' | '15m' | '30m' | '1h' | '2h' | '4h' | '1d' | '1w';

export type ChartStyleType = 'candlestick' | 'hollow' | 'heikin_ashi' | 'bar' | 'line' | 'area' | 'baseline';

export type DateRangePreset = '1D' | '5D' | '1M' | '3M' | '6M' | 'YTD' | '1Y' | 'All';

export type ScaleMode = 'normal' | 'log' | 'percent';

export interface ChartLayoutSettings {
    theme: string;
    chartType: ChartStyleType;
    logScale: boolean;
    percentScale: boolean;
    showVolume: boolean;
    magnetMode: boolean;
    showGrid: boolean;
    showCountdown: boolean;
    showPositions: boolean;
    timezone: string;
}

const VALID_CHART_STYLES: ReadonlySet<ChartStyleType> = new Set<ChartStyleType>([
    'candlestick',
    'hollow',
    'heikin_ashi',
    'bar',
    'line',
    'area',
    'baseline',
]);

export function parseChartLayoutSettings(
    raw: Record<string, unknown> | null | undefined,
    fallbackTimezone = 'UTC',
): ChartLayoutSettings {
    const obj = raw ?? {};
    const rawChartType = typeof obj.chartType === 'string' ? (obj.chartType as ChartStyleType) : null;
    const chartType: ChartStyleType =
        rawChartType && VALID_CHART_STYLES.has(rawChartType) ? rawChartType : 'candlestick';

    const logScale = typeof obj.logScale === 'boolean' ? obj.logScale : false;
    const percentScale = typeof obj.percentScale === 'boolean' && !logScale ? obj.percentScale : false;

    return {
        theme: typeof obj.theme === 'string' && obj.theme.trim().length > 0 ? obj.theme : 'obsidian',
        chartType,
        logScale,
        percentScale,
        showVolume: typeof obj.showVolume === 'boolean' ? obj.showVolume : true,
        magnetMode: typeof obj.magnetMode === 'boolean' ? obj.magnetMode : false,
        showGrid: typeof obj.showGrid === 'boolean' ? obj.showGrid : true,
        showCountdown: typeof obj.showCountdown === 'boolean' ? obj.showCountdown : true,
        showPositions: typeof obj.showPositions === 'boolean' ? obj.showPositions : true,
        timezone: typeof obj.timezone === 'string' && obj.timezone.trim().length > 0 ? obj.timezone : fallbackTimezone,
    };
}

export interface InstrumentDto {
    id: number;
    exchange_id: number;
    exchange_code: string;
    timezone: string;
    is_24_7: boolean;
    ticker: string;
    name: string;
    asset_type: string;
    base_currency: string;
    quote_currency: string;
    price_scale: number;
    volume_scale: number;
    tick_size?: string | null;
    is_active: boolean;
    is_streaming?: boolean;
}

export interface RawCandleBar {
    time: number;
    open: string | number;
    high: string | number;
    low: string | number;
    close: string | number;
    volume: string | number;
    is_closed?: boolean;
}

export type IndicatorType = 'EMA' | 'SMA' | 'RSI' | 'MACD' | 'BB' | 'VWAP' | 'ATR' | 'STOCH' | 'SUPERTREND';

export interface LayoutIndicatorDto {
    id: string;
    layout_id: string;
    indicator_type: IndicatorType;
    pane_index: number;
    params: Record<string, number>;
    style: Record<string, string | number>;
    sort_order: number;
    is_visible: boolean;
    created_at?: string;
    updated_at?: string;
}

export interface ChartLayoutDto {
    id: string;
    user_id: number;
    name: string;
    instrument_id: number;
    timeframe: ChartTimeframe;
    settings: Record<string, unknown>;
    indicators: LayoutIndicatorDto[];
    created_at?: string;
    updated_at?: string;
}

export type WatchlistColor = 'violet' | 'emerald' | 'rose' | 'amber' | 'sky';

export interface TickerSnapshotDto {
    symbol: string;
    last_price: string;
    price_change: string;
    price_change_pct: string;
    high_24h: string;
    low_24h: string;
    volume_24h: string;
    quote_volume_24h: string;
    mark_price: string | null;
    funding_rate: string | null;
    next_funding_time: number | null;
    updated_at: number;
}

export interface WatchlistItemDto {
    id: string;
    watchlist_id: string;
    instrument_id: number;
    sort_order: number;
    created_at: string;
    instrument: InstrumentDto;
    ticker_snapshot: TickerSnapshotDto | null;
}

export interface WatchlistDto {
    id: string;
    user_id: number;
    name: string;
    color: string;
    is_default: boolean;
    sort_order: number;
    items: WatchlistItemDto[];
    created_at: string;
    updated_at: string;
}

export interface InstrumentStatsDto {
    instrument_id: number;
    ticker: string;
    ticker_snapshot: TickerSnapshotDto | null;
    high_52w: string | null;
    low_52w: string | null;
    avg_volume_30d: string | null;
}

export interface ApiSuccessEnvelope<T> {
    success: true;
    data: T;
    meta?: {
        timestamp?: string;
        trace_id?: string;
    };
}

export type PersistedDrawingToolType =
    | 'trendline'
    | 'ray'
    | 'hline'
    | 'vline'
    | 'fib_retracement'
    | 'rectangle'
    | 'long_position'
    | 'short_position'
    | 'text';

export type DrawingToolType = 'select' | PersistedDrawingToolType | 'ruler';

export interface DrawingPoint {
    time: number;
    price: number;
}

export interface DrawingStyle {
    color?: string;
    lineWidth?: number;
    lineStyle?: 'solid' | 'dashed' | 'dotted';
    fillColor?: string;
    fillOpacity?: number;
    text?: string;
    levels?: number[];
    [key: string]: unknown;
}

export interface ChartDrawingDto {
    id: string;
    user_id: number;
    layout_id: string | null;
    instrument_id: number;
    tool_type: PersistedDrawingToolType;
    points: DrawingPoint[];
    style: DrawingStyle;
    is_locked: boolean;
    is_visible: boolean;
    created_at: string;
    updated_at: string;
}

export type AlertCondition = 'crossing_up' | 'crossing_down' | 'crossing';

export interface PriceAlertDto {
    id: string;
    user_id: number;
    instrument_id: number;
    ticker?: string;
    condition: AlertCondition;
    target_price: string;
    message: string | null;
    is_active: boolean;
    is_repeating: boolean;
    notify_telegram: boolean;
    triggered_at: string | null;
    triggered_price: string | null;
    created_at: string;
    updated_at: string;
}

export interface TriggeredAlertEvent {
    type: 'alert';
    id: string;
    user_id: number;
    instrument_id: number;
    ticker: string;
    condition: AlertCondition;
    target_price: string;
    triggered_price: string;
    message: string | null;
    triggered_at: string;
}

export type InstrumentItem = InstrumentDto;

export interface PaginationMeta {
    total: number;
    page: number;
    limit: number;
    pages: number;
}

export interface HeartbeatStatusDto {
    online: boolean;
    last_seen_at: number | null;
    age_seconds: number | null;
}

export interface WorkerHealthDto {
    autopilot: HeartbeatStatusDto;
    market_ingest: HeartbeatStatusDto;
}

export interface SignalTargetDto {
    id: string;
    target_index: number;
    target_price: string;
    allocation_pct: string;
}

export interface SignalDto {
    id: string;
    exchange_id: number;
    exchange_code: string;
    instrument_id: number | null;
    symbol: string | null;
    raw_symbol: string;
    channel_source: string | null;
    side: string;
    entry_min: string | null;
    entry_max: string | null;
    entry_target: string;
    stop_loss: string;
    leverage: number;
    confidence_score: number;
    validation_status: string;
    rejection_reason: string | null;
    live_price_at_parse: string | null;
    price_deviation_pct: string | null;
    proposed_order_type: string;
    trade_id: string | null;
    targets: SignalTargetDto[];
    created_at: string;
}

export interface TradeInstrumentDto {
    id: number;
    exchange_code: string;
    symbol: string;
}

export interface TradeSummaryDto {
    id: string;
    signal_id: string;
    exchange_account_id: string;
    instrument: TradeInstrumentDto;
    status: string;
    side: string;
    position_mode: string;
    margin_mode: string;
    leverage: number;
    planned_entry: string;
    executed_entry: string | null;
    stop_loss: string;
    current_stop_loss: string;
    lot_size: string;
    remaining_qty: string;
    initial_margin: string;
    risk_amount_usdt: string;
    risk_pct_snapshot: string;
    realized_pnl: string;
    total_fee_usdt: string;
    net_roi_pct: string;
    exit_reason: string | null;
    approval_expires_at: string;
    opened_at: string | null;
    closed_at: string | null;
    created_at: string;
    updated_at: string;
    targets?: TradeTargetDto[];
}

export interface TradeTargetDto {
    id: string;
    target_index: number;
    target_price: string;
    allocation_pct: string;
    planned_qty: string;
    executed_qty: string;
    avg_fill_price: string | null;
    status: string;
    sl_action_on_hit: string;
    hit_at: string | null;
}

export interface TradeOrderFillDto {
    id: string;
    exchange_trade_id: string;
    price: string;
    quantity: string;
    quote_qty: string;
    commission: string;
    commission_asset: string;
    commission_usdt: string;
    realized_pnl: string;
    is_maker: boolean;
    filled_at: string;
}

export interface TradeOrderDto {
    id: string;
    purpose: string;
    target_id: string | null;
    parent_algo_order_id: string | null;
    order_category: 'REGULAR' | 'ALGO_CONDITIONAL' | (string & {});
    order_type: string;
    side: string;
    position_side: string;
    working_type: string | null;
    client_order_id: string;
    exchange_order_id: string | null;
    exchange_algo_id: string | null;
    price: string | null;
    trigger_price: string | null;
    activate_price: string | null;
    callback_rate: string | null;
    quantity: string;
    executed_quantity: string;
    avg_fill_price: string | null;
    status: string;
    reduce_only: boolean;
    close_position: boolean;
    executed_at: string | null;
    created_at: string;
    fills: TradeOrderFillDto[];
}

export interface TradeEventDto {
    id: string;
    event_type: string;
    payload: Record<string, unknown>;
    created_at: string;
}

export interface TradeDetailDto extends TradeSummaryDto {
    targets: TradeTargetDto[];
    orders: TradeOrderDto[];
    events: TradeEventDto[];
}

export interface FundingRateDto {
    instrument_id: number;
    ticker: string;
    funding_time_ms: number;
    funding_rate: string;
    mark_price: string;
}

export interface OpenInterestDto {
    instrument_id: number;
    ticker: string;
    sampled_at_ms: number;
    sum_open_interest: string;
    sum_open_interest_val: string;
}

export interface MarketDataIssueDto {
    id: number;
    instrument_id: number;
    ticker: string;
    tf: string;
    issue_type: string;
    start_time_ms: number | null;
    end_time_ms: number | null;
    detail: string | null;
    resolved_at_ms: number | null;
    detected_at_ms: number;
}

export type PnlPeriod = '24h' | '7d' | '30d';

export interface ExchangeBalanceAccountDto {
    id: string;
    exchange_code: string;
    exchange_name: string | null;
    label: string;
    is_testnet: boolean;
    is_default: boolean;
}

export interface ExchangeRealizedPnlDto {
    gross_realized_pnl: string;
    commission: string;
    funding_fee: string;
    net_realized_pnl: string;
    trade_count: number;
    truncated: boolean;
    non_usdt_fee_assets: string[];
}

export interface ExchangePositionDto {
    symbol: string;
    position_side: string;
    side_label: 'LONG' | 'SHORT' | (string & {});
    position_amt: string;
    entry_price: string;
    mark_price: string;
    break_even_price: string;
    liquidation_price: string;
    unrealized_pnl: string;
    unrealized_roe_pct: string | null;
    notional: string;
    initial_margin: string;
    isolated_margin: string;
    margin_asset: string;
    update_time_ms: number;
}

export interface ExchangeBalanceDataDto {
    account: ExchangeBalanceAccountDto | null;
    period: PnlPeriod;
    currency: string;
    wallet_balance: string;
    available_balance: string;
    total_margin_balance: string;
    total_initial_margin: string;
    total_maint_margin: string;
    unrealized_pnl: string;
    realized_pnl: ExchangeRealizedPnlDto;
    positions: ExchangePositionDto[];
    fetched_at: string;
    cached: boolean;
}
