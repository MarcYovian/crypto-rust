import { useEffect, useRef, useState } from 'react';
import {
    AreaChartIcon,
    BarChartIcon,
    BaselineChartIcon,
    BellIcon,
    BookmarkIcon,
    CameraIcon,
    CandlestickChartIcon,
    CheckIcon,
    ChevronDownIcon,
    ClockIcon,
    CloseIcon,
    GridIcon,
    LayersIcon,
    LineChartIcon,
    ListIcon,
    MagnetIcon,
    MaximizeIcon,
    MinimizeIcon,
    MoreHorizontalIcon,
    NebulaLogoIcon,
    PanelRightCloseIcon,
    PanelRightIcon,
    PlusIcon,
    RewindIcon,
    SearchIcon,
    SettingsIcon,
    SlidersIcon,
    TrashIcon,
    TrendingUpIcon,
} from '@/components/Icons';
import type { ChartLayoutDto, ChartStyleType, ChartTimeframe, InstrumentDto } from '@/types';

const ALL_TIMEFRAMES: ChartTimeframe[] = ['1m', '3m', '5m', '15m', '30m', '1h', '2h', '4h', '1d', '1w'];
const FAVORITE_TIMEFRAMES: ChartTimeframe[] = ['1m', '5m', '15m', '1h', '4h', '1d'];

interface ChartStyleOption {
    value: ChartStyleType;
    label: string;
    shortLabel: string;
    icon: typeof CandlestickChartIcon;
}

const CHART_STYLE_OPTIONS: ChartStyleOption[] = [
    { value: 'candlestick', label: 'Candles', shortLabel: 'Candles', icon: CandlestickChartIcon },
    { value: 'hollow', label: 'Hollow Candles', shortLabel: 'Hollow', icon: CandlestickChartIcon },
    { value: 'heikin_ashi', label: 'Heikin Ashi', shortLabel: 'Heikin Ashi', icon: CandlestickChartIcon },
    { value: 'bar', label: 'OHLC Bars', shortLabel: 'Bars', icon: BarChartIcon },
    { value: 'line', label: 'Line', shortLabel: 'Line', icon: LineChartIcon },
    { value: 'area', label: 'Area', shortLabel: 'Area', icon: AreaChartIcon },
    { value: 'baseline', label: 'Baseline', shortLabel: 'Baseline', icon: BaselineChartIcon },
];

export interface TopToolbarProps {
    selectedInstrument: InstrumentDto | null;
    hasInstruments: boolean;
    timeframe: ChartTimeframe;
    chartType: ChartStyleType;
    activeIndicatorCount: number;
    showVolume: boolean;
    showGrid: boolean;
    magnetMode: boolean;
    showCountdown: boolean;
    showPositions: boolean;
    layoutName: string;
    savedLayouts: ChartLayoutDto[];
    activeLayoutId: string | null;
    savingLayout: boolean;
    wsStatus: 'connected' | 'connecting';
    isFullscreen: boolean;
    rightPanelOpen: boolean;
    replayActive?: boolean;
    activeAlertCount?: number;
    activePositionCount?: number;
    onOpenDrawer: () => void;
    onOpenSymbolModal: () => void;
    onChangeTimeframe: (tf: ChartTimeframe) => void;
    onChangeChartType: (type: ChartStyleType) => void;
    onOpenIndicatorModal: () => void;
    onOpenAlertModal: () => void;
    onToggleReplay: () => void;
    onToggleVolume: () => void;
    onToggleGrid: () => void;
    onToggleMagnet: () => void;
    onToggleCountdown: () => void;
    onTogglePositions: () => void;
    onChangeLayoutName: (name: string) => void;
    onNewLayout: () => void;
    onLoadLayout: (layout: ChartLayoutDto) => void;
    onDeleteLayout: (id: string) => void;
    onSaveLayout: () => void;
    onTakeScreenshot: () => void;
    onToggleFullscreen: () => void;
    onToggleRightPanel: () => void;
}

type OpenMenu = 'tf' | 'tf-all' | 'style' | 'settings' | 'layouts' | 'mobile-tools' | null;

export default function TopToolbar({
    selectedInstrument,
    hasInstruments,
    timeframe,
    chartType,
    activeIndicatorCount,
    showVolume,
    showGrid,
    magnetMode,
    showCountdown,
    showPositions,
    layoutName,
    savedLayouts,
    activeLayoutId,
    savingLayout,
    wsStatus,
    isFullscreen,
    rightPanelOpen,
    replayActive = false,
    activeAlertCount = 0,
    activePositionCount = 0,
    onOpenDrawer,
    onOpenSymbolModal,
    onChangeTimeframe,
    onChangeChartType,
    onOpenIndicatorModal,
    onOpenAlertModal,
    onToggleReplay,
    onToggleVolume,
    onToggleGrid,
    onToggleMagnet,
    onToggleCountdown,
    onTogglePositions,
    onChangeLayoutName,
    onNewLayout,
    onLoadLayout,
    onDeleteLayout,
    onSaveLayout,
    onTakeScreenshot,
    onToggleFullscreen,
    onToggleRightPanel,
}: TopToolbarProps) {
    const [openMenu, setOpenMenu] = useState<OpenMenu>(null);
    const toolbarRef = useRef<HTMLDivElement | null>(null);

    useEffect(() => {
        if (!openMenu) return;

        const handleMouseDown = (event: MouseEvent) => {
            if (toolbarRef.current && !toolbarRef.current.contains(event.target as Node)) {
                setOpenMenu(null);
            }
        };

        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                setOpenMenu(null);
            }
        };

        document.addEventListener('mousedown', handleMouseDown);
        window.addEventListener('keydown', handleKeyDown);
        return () => {
            document.removeEventListener('mousedown', handleMouseDown);
            window.removeEventListener('keydown', handleKeyDown);
        };
    }, [openMenu]);

    const currentStyleOption = CHART_STYLE_OPTIONS.find((opt) => opt.value === chartType) ?? CHART_STYLE_OPTIONS[0];
    const CurrentStyleIcon = currentStyleOption.icon;

    const toggleMenu = (menu: Exclude<OpenMenu, null>) => {
        setOpenMenu((prev) => (prev === menu ? null : menu));
    };

    return (
        <div
            ref={toolbarRef}
            className="flex h-12 w-full items-center justify-between gap-1.5 border-b border-white/[0.06] bg-surface px-2 md:gap-2 md:px-2.5"
        >
            {/* Left Group */}
            <div className="flex min-w-0 flex-1 items-center gap-1.5">
                {/* 1. App Drawer Trigger */}
                <button
                    type="button"
                    onClick={onOpenDrawer}
                    aria-label="Open application menu"
                    title="Navigation Menu"
                    className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent-500/15 text-accent-300 ring-1 ring-accent-400/25 transition-colors hover:bg-accent-500/25 hover:text-accent-200"
                >
                    <NebulaLogoIcon className="h-4 w-4" strokeWidth={1.75} />
                </button>

                <div className="mx-0.5 hidden h-5 w-px bg-white/[0.08] md:block" aria-hidden="true" />

                {/* 2. Symbol Selector */}
                <button
                    type="button"
                    onClick={onOpenSymbolModal}
                    disabled={!hasInstruments}
                    title="Search symbol (Press /)"
                    className="inline-flex h-8 min-w-0 max-w-[140px] items-center gap-1.5 rounded-lg border border-white/[0.08] bg-surface-alt px-2 text-xs font-semibold text-fg-primary transition-colors hover:border-accent-400/40 hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-50 md:max-w-[180px] xl:max-w-none xl:px-2.5"
                >
                    <SearchIcon className="h-3.5 w-3.5 shrink-0 text-accent-300" />
                    <span className="truncate">{selectedInstrument ? selectedInstrument.ticker : 'Symbol'}</span>
                    {selectedInstrument && (
                        <span className="hidden rounded bg-white/[0.06] px-1 py-0.5 text-[9px] font-semibold uppercase text-fg-secondary md:inline">
                            {selectedInstrument.exchange_code}
                        </span>
                    )}
                    <kbd className="hidden rounded border border-white/[0.10] bg-void/70 px-1 py-0.2 font-mono text-[10px] text-fg-muted xl:inline">
                        /
                    </kbd>
                </button>

                {/* 3a. Mobile Timeframe Dropdown (< md) */}
                <div className="relative md:hidden">
                    <button
                        type="button"
                        onClick={() => toggleMenu('tf')}
                        aria-expanded={openMenu === 'tf'}
                        aria-label={`Timeframe ${timeframe}`}
                        className={[
                            'inline-flex h-8 shrink-0 items-center gap-1 rounded-lg border px-2 text-[11px] font-semibold uppercase transition-colors',
                            openMenu === 'tf'
                                ? 'border-accent-400/40 bg-elevated text-fg-primary'
                                : 'border-white/[0.08] bg-input text-fg-primary hover:border-white/[0.15]',
                        ].join(' ')}
                    >
                        <span>{timeframe}</span>
                        <ChevronDownIcon className="h-3 w-3 text-fg-muted" />
                    </button>

                    {openMenu === 'tf' && (
                        <div className="glass-overlay absolute left-0 z-40 mt-1.5 w-36 max-w-[calc(100vw-16px)] overflow-hidden rounded-xl p-1.5">
                            <div className="grid grid-cols-2 gap-1">
                                {ALL_TIMEFRAMES.map((tf) => {
                                    const active = tf === timeframe;
                                    return (
                                        <button
                                            key={tf}
                                            type="button"
                                            onClick={() => {
                                                onChangeTimeframe(tf);
                                                setOpenMenu(null);
                                            }}
                                            aria-pressed={active}
                                            className={[
                                                'flex items-center justify-between rounded-lg px-2 py-1.5 text-left text-xs font-semibold transition-colors',
                                                active
                                                    ? 'bg-accent-600 text-white'
                                                    : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
                                            ].join(' ')}
                                        >
                                            <span>{tf}</span>
                                            {active && <CheckIcon className="h-3 w-3 text-white" />}
                                        </button>
                                    );
                                })}
                            </div>
                        </div>
                    )}
                </div>

                <div className="mx-0.5 hidden h-5 w-px bg-white/[0.08] md:block" aria-hidden="true" />

                {/* 3b. Desktop Timeframe Segmented Control + All Timeframes Dropdown (>= md) */}
                <div className="relative hidden shrink-0 items-center md:inline-flex">
                    <div
                        role="group"
                        aria-label="Chart timeframe"
                        className="inline-flex h-8 shrink-0 items-center rounded-lg border border-white/[0.07] bg-input p-0.5"
                    >
                        {FAVORITE_TIMEFRAMES.map((tf) => {
                            const active = tf === timeframe;
                            return (
                                <button
                                    key={tf}
                                    type="button"
                                    onClick={() => onChangeTimeframe(tf)}
                                    aria-pressed={active}
                                    className={[
                                        'h-7 rounded-md px-1.5 text-[11px] font-semibold transition-colors xl:px-2',
                                        active
                                            ? 'bg-accent-600 text-white shadow-xs'
                                            : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                                    ].join(' ')}
                                >
                                    {tf}
                                </button>
                            );
                        })}

                        <div className="mx-0.5 h-4 w-px bg-white/[0.08]" aria-hidden="true" />

                        <button
                            type="button"
                            onClick={() => toggleMenu('tf-all')}
                            aria-expanded={openMenu === 'tf-all'}
                            aria-label="All timeframes"
                            title="All timeframes"
                            className={[
                                'inline-flex h-7 items-center gap-1 rounded-md px-1.5 text-[11px] font-semibold transition-colors',
                                !FAVORITE_TIMEFRAMES.includes(timeframe)
                                    ? 'bg-accent-600 text-white shadow-xs'
                                    : openMenu === 'tf-all'
                                      ? 'bg-white/[0.08] text-fg-primary'
                                      : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                            ].join(' ')}
                        >
                            {!FAVORITE_TIMEFRAMES.includes(timeframe) && <span>{timeframe}</span>}
                            <ChevronDownIcon className="h-3 w-3" />
                        </button>
                    </div>

                    {openMenu === 'tf-all' && (
                        <div className="glass-overlay absolute left-0 top-full z-40 mt-1.5 w-44 overflow-hidden rounded-xl p-1.5">
                            <p className="px-2 pb-1 pt-0.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                All Intervals
                            </p>
                            <div className="grid grid-cols-2 gap-1">
                                {ALL_TIMEFRAMES.map((tf) => {
                                    const active = tf === timeframe;
                                    return (
                                        <button
                                            key={tf}
                                            type="button"
                                            onClick={() => {
                                                onChangeTimeframe(tf);
                                                setOpenMenu(null);
                                            }}
                                            aria-pressed={active}
                                            className={[
                                                'flex items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-xs font-semibold transition-colors',
                                                active
                                                    ? 'bg-accent-500/20 text-accent-200 ring-1 ring-accent-400/35'
                                                    : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
                                            ].join(' ')}
                                        >
                                            <span>{tf}</span>
                                            {active && <CheckIcon className="h-3 w-3 text-accent-300" />}
                                        </button>
                                    );
                                })}
                            </div>
                        </div>
                    )}
                </div>

                <div className="mx-0.5 hidden h-5 w-px bg-white/[0.08] md:block" aria-hidden="true" />

                {/* Desktop Chart Style Dropdown (>= md) */}
                <div className="relative hidden shrink-0 md:block">
                    <button
                        type="button"
                        onClick={() => toggleMenu('style')}
                        aria-expanded={openMenu === 'style'}
                        title={`Chart Style: ${currentStyleOption.label}`}
                        className={[
                            'inline-flex h-8 items-center gap-1.5 rounded-lg border px-2 text-xs font-medium transition-colors',
                            openMenu === 'style'
                                ? 'border-accent-400/40 bg-elevated text-fg-primary'
                                : 'border-white/[0.07] bg-surface-alt text-fg-secondary hover:border-white/[0.14] hover:text-fg-primary',
                        ].join(' ')}
                    >
                        <CurrentStyleIcon className="h-3.5 w-3.5 text-accent-300" />
                        <span className="hidden 2xl:inline">{currentStyleOption.label}</span>
                        <ChevronDownIcon className="h-3 w-3 text-fg-muted" />
                    </button>

                    {openMenu === 'style' && (
                        <div className="glass-overlay absolute left-0 z-40 mt-1.5 w-48 max-w-[calc(100vw-16px)] overflow-hidden rounded-xl p-1.5">
                            {CHART_STYLE_OPTIONS.map((opt) => {
                                const Icon = opt.icon;
                                const active = opt.value === chartType;
                                return (
                                    <button
                                        key={opt.value}
                                        type="button"
                                        onClick={() => {
                                            onChangeChartType(opt.value);
                                            setOpenMenu(null);
                                        }}
                                        className={[
                                            'flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium transition-colors',
                                            active
                                                ? 'bg-accent-500/15 text-fg-primary'
                                                : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
                                        ].join(' ')}
                                    >
                                        <span className="flex items-center gap-2">
                                            <Icon className="h-3.5 w-3.5 text-accent-300" />
                                            <span>{opt.label}</span>
                                        </span>
                                        {active && <CheckIcon className="h-3.5 w-3.5 text-accent-300" />}
                                    </button>
                                );
                            })}
                        </div>
                    )}
                </div>

                {/* Desktop Indicators Trigger (>= md) */}
                <button
                    type="button"
                    onClick={onOpenIndicatorModal}
                    title="Indicators"
                    className="hidden h-8 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.07] bg-surface-alt px-2 text-xs font-medium text-fg-primary transition-colors hover:border-white/[0.15] hover:bg-elevated md:inline-flex xl:px-2.5"
                >
                    <SlidersIcon className="h-3.5 w-3.5 text-accent-300" />
                    <span className="hidden xl:inline">Indicators</span>
                    {activeIndicatorCount > 0 && (
                        <span className="tabular-metric rounded-full bg-accent-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-accent-200">
                            {activeIndicatorCount}
                        </span>
                    )}
                </button>

                {/* Desktop Alert & Replay Triggers (>= md) */}
                <button
                    type="button"
                    onClick={onOpenAlertModal}
                    disabled={!selectedInstrument}
                    title="Create Price Alert (Alt+A)"
                    className="hidden h-8 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.07] bg-surface-alt px-2 text-xs font-medium text-fg-primary transition-colors hover:border-white/[0.15] hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-40 md:inline-flex 2xl:px-2.5"
                >
                    <BellIcon className="h-3.5 w-3.5 text-accent-300" />
                    <span className="hidden 2xl:inline">Alert</span>
                    {activeAlertCount > 0 && (
                        <span className="tabular-metric rounded-full bg-accent-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-accent-200">
                            {activeAlertCount}
                        </span>
                    )}
                </button>

                <button
                    type="button"
                    onClick={onToggleReplay}
                    disabled={!selectedInstrument}
                    aria-pressed={replayActive}
                    title="Bar Replay Mode"
                    className={[
                        'hidden h-8 shrink-0 items-center gap-1.5 rounded-lg border px-2 text-xs font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-40 md:inline-flex 2xl:px-2.5',
                        replayActive
                            ? 'border-accent-400/50 bg-accent-500/20 text-accent-200'
                            : 'border-white/[0.07] bg-surface-alt text-fg-primary hover:border-white/[0.15] hover:bg-elevated',
                    ].join(' ')}
                >
                    <RewindIcon className="h-3.5 w-3.5 text-accent-300" />
                    <span className="hidden 2xl:inline">Replay</span>
                </button>
            </div>

            {/* Right Group */}
            <div className="flex shrink-0 items-center gap-1.5">
                {/* 4. Mobile Compact Indicators Trigger (< md) */}
                <button
                    type="button"
                    onClick={onOpenIndicatorModal}
                    aria-label="Indicators"
                    title="Indicators"
                    className="inline-flex h-8 shrink-0 items-center gap-1 rounded-lg border border-white/[0.07] bg-surface-alt px-2 text-xs font-medium text-fg-primary transition-colors hover:border-white/[0.15] hover:bg-elevated md:hidden"
                >
                    <SlidersIcon className="h-3.5 w-3.5 text-accent-300" />
                    {activeIndicatorCount > 0 && (
                        <span className="tabular-metric rounded-full bg-accent-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-accent-200">
                            {activeIndicatorCount}
                        </span>
                    )}
                </button>

                {/* 4b. Mobile Compact Watchlist / Right Panel Trigger (< md) */}
                <button
                    type="button"
                    onClick={onToggleRightPanel}
                    aria-pressed={rightPanelOpen}
                    aria-label="Toggle watchlist and details"
                    title="Watchlist & Details"
                    className={[
                        'inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border transition-colors md:hidden',
                        rightPanelOpen
                            ? 'border-accent-400/40 bg-accent-500/15 text-accent-300'
                            : 'border-white/[0.07] bg-surface-alt text-fg-secondary hover:border-white/[0.14] hover:text-fg-primary',
                    ].join(' ')}
                >
                    <ListIcon className="h-3.5 w-3.5" />
                </button>

                {/* 5. Mobile More / Tools Sheet Trigger (< md) */}
                <button
                    type="button"
                    onClick={() => toggleMenu('mobile-tools')}
                    aria-expanded={openMenu === 'mobile-tools'}
                    aria-label="Chart tools and settings"
                    title="Chart Tools"
                    className={[
                        'inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border transition-colors md:hidden',
                        openMenu === 'mobile-tools'
                            ? 'border-accent-400/40 bg-elevated text-accent-300'
                            : 'border-white/[0.07] bg-surface-alt text-fg-secondary hover:border-white/[0.14] hover:text-fg-primary',
                    ].join(' ')}
                >
                    <MoreHorizontalIcon className="h-4 w-4" />
                </button>

                {/* Desktop Right Controls (>= md) */}
                <div className="hidden items-center gap-1.5 md:flex">
                    {/* Chart Settings Popover */}
                    <div className="relative">
                        <button
                            type="button"
                            onClick={() => toggleMenu('settings')}
                            aria-expanded={openMenu === 'settings'}
                            aria-label="Chart settings"
                            title="Chart Settings"
                            className={[
                                'inline-flex h-8 w-8 items-center justify-center rounded-lg border transition-colors',
                                openMenu === 'settings'
                                    ? 'border-accent-400/40 bg-elevated text-accent-300'
                                    : 'border-white/[0.07] bg-surface-alt text-fg-secondary hover:border-white/[0.14] hover:text-fg-primary',
                            ].join(' ')}
                        >
                            <SettingsIcon className="h-3.5 w-3.5" />
                        </button>

                        {openMenu === 'settings' && (
                            <div className="glass-overlay absolute right-0 z-40 mt-1.5 w-60 max-w-[calc(100vw-16px)] overflow-hidden rounded-xl p-2">
                                <p className="px-2 pb-1.5 pt-0.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                    Chart Display
                                </p>
                                <div className="space-y-0.5">
                                    <button
                                        type="button"
                                        onClick={onToggleVolume}
                                        aria-pressed={showVolume}
                                        className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-xs text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                                    >
                                        <span className="flex items-center gap-2">
                                            <BarChartIcon className="h-3.5 w-3.5 text-fg-muted" />
                                            <span>Volume Histogram</span>
                                        </span>
                                        <span
                                            className={[
                                                'h-4 w-7 rounded-full p-0.5 transition-colors',
                                                showVolume ? 'bg-accent-600' : 'bg-white/[0.12]',
                                            ].join(' ')}
                                        >
                                            <span
                                                className={[
                                                    'block h-3 w-3 rounded-full bg-white transition-transform',
                                                    showVolume ? 'translate-x-3' : 'translate-x-0',
                                                ].join(' ')}
                                            />
                                        </span>
                                    </button>

                                    <button
                                        type="button"
                                        onClick={onToggleGrid}
                                        aria-pressed={showGrid}
                                        className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-xs text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                                    >
                                        <span className="flex items-center gap-2">
                                            <GridIcon className="h-3.5 w-3.5 text-fg-muted" />
                                            <span>Grid Lines</span>
                                        </span>
                                        <span
                                            className={[
                                                'h-4 w-7 rounded-full p-0.5 transition-colors',
                                                showGrid ? 'bg-accent-600' : 'bg-white/[0.12]',
                                            ].join(' ')}
                                        >
                                            <span
                                                className={[
                                                    'block h-3 w-3 rounded-full bg-white transition-transform',
                                                    showGrid ? 'translate-x-3' : 'translate-x-0',
                                                ].join(' ')}
                                            />
                                        </span>
                                    </button>

                                    <button
                                        type="button"
                                        onClick={onToggleMagnet}
                                        aria-pressed={magnetMode}
                                        className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-xs text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                                    >
                                        <span className="flex items-center gap-2">
                                            <MagnetIcon className="h-3.5 w-3.5 text-fg-muted" />
                                            <span>Magnet Crosshair</span>
                                        </span>
                                        <span
                                            className={[
                                                'h-4 w-7 rounded-full p-0.5 transition-colors',
                                                magnetMode ? 'bg-accent-600' : 'bg-white/[0.12]',
                                            ].join(' ')}
                                        >
                                            <span
                                                className={[
                                                    'block h-3 w-3 rounded-full bg-white transition-transform',
                                                    magnetMode ? 'translate-x-3' : 'translate-x-0',
                                                ].join(' ')}
                                            />
                                        </span>
                                    </button>

                                    <button
                                        type="button"
                                        onClick={onToggleCountdown}
                                        aria-pressed={showCountdown}
                                        className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-xs text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                                    >
                                        <span className="flex items-center gap-2">
                                            <ClockIcon className="h-3.5 w-3.5 text-fg-muted" />
                                            <span>Candle Countdown</span>
                                        </span>
                                        <span
                                            className={[
                                                'h-4 w-7 rounded-full p-0.5 transition-colors',
                                                showCountdown ? 'bg-accent-600' : 'bg-white/[0.12]',
                                            ].join(' ')}
                                        >
                                            <span
                                                className={[
                                                    'block h-3 w-3 rounded-full bg-white transition-transform',
                                                    showCountdown ? 'translate-x-3' : 'translate-x-0',
                                                ].join(' ')}
                                            />
                                        </span>
                                    </button>

                                    <button
                                        type="button"
                                        onClick={onTogglePositions}
                                        aria-pressed={showPositions}
                                        className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-xs text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                                    >
                                        <span className="flex items-center gap-2">
                                            <TrendingUpIcon className="h-3.5 w-3.5 text-fg-muted" />
                                            <span>Positions</span>
                                            {activePositionCount > 0 && (
                                                <span className="tabular-metric rounded-full bg-accent-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-accent-200">
                                                    {activePositionCount}
                                                </span>
                                            )}
                                        </span>
                                        <span
                                            className={[
                                                'h-4 w-7 rounded-full p-0.5 transition-colors',
                                                showPositions ? 'bg-accent-600' : 'bg-white/[0.12]',
                                            ].join(' ')}
                                        >
                                            <span
                                                className={[
                                                    'block h-3 w-3 rounded-full bg-white transition-transform',
                                                    showPositions ? 'translate-x-3' : 'translate-x-0',
                                                ].join(' ')}
                                            />
                                        </span>
                                    </button>
                                </div>
                            </div>
                        )}
                    </div>

                    <div className="mx-0.5 h-5 w-px bg-white/[0.08]" aria-hidden="true" />

                    {/* Layout Name + Layouts Dropdown + Save */}
                    <input
                        type="text"
                        value={layoutName}
                        onChange={(e) => onChangeLayoutName(e.target.value)}
                        aria-label="Layout name"
                        placeholder="Layout name..."
                        className="hidden h-8 w-24 rounded-lg border border-white/[0.07] bg-input px-2.5 text-xs font-medium text-fg-primary placeholder:text-fg-muted focus:border-accent-400 focus:outline-none lg:block xl:w-32 2xl:w-40"
                    />

                    <div className="relative">
                        <button
                            type="button"
                            onClick={() => toggleMenu('layouts')}
                            aria-expanded={openMenu === 'layouts'}
                            title="Saved Layouts"
                            className={[
                                'inline-flex h-8 items-center gap-1.5 rounded-lg border px-2 text-xs font-medium transition-colors',
                                openMenu === 'layouts'
                                    ? 'border-accent-400/40 bg-elevated text-fg-primary'
                                    : 'border-white/[0.07] bg-surface-alt text-fg-secondary hover:border-white/[0.14] hover:text-fg-primary',
                            ].join(' ')}
                        >
                            <LayersIcon className="h-3.5 w-3.5" />
                            <span className="hidden xl:inline">Layouts</span>
                            <ChevronDownIcon className="h-3 w-3 text-fg-muted" />
                        </button>

                        {openMenu === 'layouts' && (
                            <div className="glass-overlay absolute right-0 z-40 mt-1.5 w-72 max-w-[calc(100vw-16px)] overflow-hidden rounded-xl p-2">
                                <button
                                    type="button"
                                    onClick={() => {
                                        onNewLayout();
                                        setOpenMenu(null);
                                    }}
                                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium text-accent-200 transition-colors hover:bg-white/[0.06]"
                                >
                                    <PlusIcon className="h-3.5 w-3.5" />
                                    <span>New Blank Layout</span>
                                </button>

                                <div className="my-1.5 border-t border-white/[0.08]" />

                                {savedLayouts.length === 0 ? (
                                    <p className="px-3 py-4 text-center text-xs text-fg-muted">No saved layouts yet.</p>
                                ) : (
                                    <ul className="max-h-60 space-y-1 overflow-y-auto">
                                        {savedLayouts.map((layout) => {
                                            const isCurrent = layout.id === activeLayoutId;
                                            return (
                                                <li
                                                    key={layout.id}
                                                    className={[
                                                        'flex items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 transition-colors',
                                                        isCurrent
                                                            ? 'bg-accent-500/15 ring-1 ring-accent-400/35'
                                                            : 'hover:bg-white/[0.05]',
                                                    ].join(' ')}
                                                >
                                                    <button
                                                        type="button"
                                                        onClick={() => {
                                                            onLoadLayout(layout);
                                                            setOpenMenu(null);
                                                        }}
                                                        className="min-w-0 flex-1 text-left"
                                                    >
                                                        <p className="truncate text-xs font-medium text-fg-primary">
                                                            {layout.name}
                                                        </p>
                                                        <p className="text-[10px] text-fg-muted">
                                                            {layout.timeframe} · {layout.indicators.length} indicators
                                                        </p>
                                                    </button>
                                                    <button
                                                        type="button"
                                                        onClick={() => onDeleteLayout(layout.id)}
                                                        aria-label={`Delete layout ${layout.name}`}
                                                        className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-fg-muted transition-colors hover:bg-[rgba(244,63,94,0.14)] hover:text-danger-text"
                                                    >
                                                        <TrashIcon className="h-3.5 w-3.5" />
                                                    </button>
                                                </li>
                                            );
                                        })}
                                    </ul>
                                )}
                            </div>
                        )}
                    </div>

                    <button
                        type="button"
                        onClick={onSaveLayout}
                        disabled={savingLayout || !selectedInstrument}
                        title="Save current layout"
                        className="btn-nebula-primary inline-flex h-8 items-center gap-1.5 rounded-lg px-2 text-xs font-medium disabled:cursor-not-allowed disabled:opacity-50 xl:px-2.5"
                    >
                        <BookmarkIcon className="h-3.5 w-3.5" />
                        <span className="hidden xl:inline">{savingLayout ? 'Saving...' : 'Save'}</span>
                    </button>

                    <div className="mx-0.5 h-5 w-px bg-white/[0.08]" aria-hidden="true" />

                    {/* Screenshot PNG */}
                    <button
                        type="button"
                        onClick={onTakeScreenshot}
                        disabled={!selectedInstrument}
                        aria-label="Download chart screenshot"
                        title="Screenshot PNG"
                        className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-white/[0.07] bg-surface-alt text-fg-secondary transition-colors hover:border-white/[0.15] hover:text-fg-primary disabled:cursor-not-allowed disabled:opacity-40"
                    >
                        <CameraIcon className="h-3.5 w-3.5" />
                    </button>

                    {/* Fullscreen Toggle */}
                    <button
                        type="button"
                        onClick={onToggleFullscreen}
                        aria-label={isFullscreen ? 'Exit fullscreen' : 'Enter fullscreen'}
                        title={isFullscreen ? 'Exit Fullscreen' : 'Fullscreen'}
                        className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-white/[0.07] bg-surface-alt text-fg-secondary transition-colors hover:border-white/[0.15] hover:text-fg-primary"
                    >
                        {isFullscreen ? (
                            <MinimizeIcon className="h-3.5 w-3.5" />
                        ) : (
                            <MaximizeIcon className="h-3.5 w-3.5" />
                        )}
                    </button>

                    {/* Compact WS Status Pill */}
                    <span
                        title={wsStatus === 'connected' ? 'WebSocket Live Stream Connected' : 'WebSocket Reconnecting'}
                        className={[
                            'inline-flex h-7 items-center gap-1.5 rounded-full border px-2 text-[11px] font-medium',
                            wsStatus === 'connected'
                                ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.10)] text-success-text'
                                : 'border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.10)] text-warning-text',
                        ].join(' ')}
                    >
                        <span
                            className={[
                                'h-1.5 w-1.5 rounded-full',
                                wsStatus === 'connected' ? 'bg-success' : 'animate-pulse bg-warning',
                            ].join(' ')}
                        />
                        <span>{wsStatus === 'connected' ? 'Live' : 'Reconnecting'}</span>
                    </span>

                    {/* Right Dock Panel Toggle */}
                    <button
                        type="button"
                        onClick={onToggleRightPanel}
                        aria-pressed={rightPanelOpen}
                        aria-label={rightPanelOpen ? 'Hide watchlist panel' : 'Show watchlist panel'}
                        title={rightPanelOpen ? 'Hide Watchlist & Details' : 'Show Watchlist & Details'}
                        className={[
                            'inline-flex h-8 w-8 items-center justify-center rounded-lg border transition-colors',
                            rightPanelOpen
                                ? 'border-accent-400/40 bg-accent-500/15 text-accent-300'
                                : 'border-white/[0.07] bg-surface-alt text-fg-secondary hover:border-white/[0.15] hover:text-fg-primary',
                        ].join(' ')}
                    >
                        {rightPanelOpen ? (
                            <PanelRightCloseIcon className="h-3.5 w-3.5" />
                        ) : (
                            <PanelRightIcon className="h-3.5 w-3.5" />
                        )}
                    </button>
                </div>
            </div>

            {/* Mobile Tools Bottom Sheet (< md) */}
            {openMenu === 'mobile-tools' && (
                <div className="fixed inset-0 z-50 md:hidden" role="dialog" aria-modal="true" aria-label="Chart tools">
                    <div
                        className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[4px]"
                        onClick={() => setOpenMenu(null)}
                        aria-hidden="true"
                    />
                    <div className="fixed inset-x-2 bottom-2 z-50 max-h-[82dvh] overflow-y-auto rounded-2xl border border-white/[0.10] bg-surface p-3.5 shadow-(--shadow-floating)">
                        {/* Sheet Header + WS Status Pill */}
                        <div className="mb-3 flex items-center justify-between gap-2 border-b border-white/[0.06] pb-2.5">
                            <div className="flex items-center gap-2">
                                <span className="text-xs font-semibold tracking-tight text-fg-primary">
                                    Chart Tools
                                </span>
                                <span
                                    className={[
                                        'inline-flex h-6 items-center gap-1.5 rounded-full border px-2 text-[10px] font-medium',
                                        wsStatus === 'connected'
                                            ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.10)] text-success-text'
                                            : 'border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.10)] text-warning-text',
                                    ].join(' ')}
                                >
                                    <span
                                        className={[
                                            'h-1.5 w-1.5 rounded-full',
                                            wsStatus === 'connected' ? 'bg-success' : 'animate-pulse bg-warning',
                                        ].join(' ')}
                                    />
                                    <span>{wsStatus === 'connected' ? 'Live' : 'Connecting'}</span>
                                </span>
                            </div>
                            <button
                                type="button"
                                onClick={() => setOpenMenu(null)}
                                aria-label="Close chart tools"
                                className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                            >
                                <CloseIcon className="h-4 w-4" />
                            </button>
                        </div>

                        <div className="space-y-4">
                            {/* Chart Style Grid */}
                            <section>
                                <p className="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                    Chart Style
                                </p>
                                <div className="grid grid-cols-3 gap-1.5">
                                    {CHART_STYLE_OPTIONS.map((opt) => {
                                        const Icon = opt.icon;
                                        const active = opt.value === chartType;
                                        return (
                                            <button
                                                key={opt.value}
                                                type="button"
                                                onClick={() => onChangeChartType(opt.value)}
                                                aria-pressed={active}
                                                className={[
                                                    'flex items-center gap-1.5 rounded-lg border px-2 py-2 text-left text-[11px] font-medium transition-colors',
                                                    active
                                                        ? 'border-accent-400/40 bg-accent-500/15 text-fg-primary'
                                                        : 'border-white/[0.06] bg-surface-alt text-fg-secondary hover:border-white/[0.14] hover:text-fg-primary',
                                                ].join(' ')}
                                            >
                                                <Icon className="h-3.5 w-3.5 shrink-0 text-accent-300" />
                                                <span className="truncate">{opt.shortLabel}</span>
                                            </button>
                                        );
                                    })}
                                </div>
                            </section>

                            {/* Chart Settings Toggles */}
                            <section>
                                <p className="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                    Chart Settings
                                </p>
                                <div className="grid grid-cols-2 gap-1.5">
                                    {[
                                        {
                                            label: 'Volume',
                                            active: showVolume,
                                            onClick: onToggleVolume,
                                            Icon: BarChartIcon,
                                        },
                                        {
                                            label: 'Gridlines',
                                            active: showGrid,
                                            onClick: onToggleGrid,
                                            Icon: GridIcon,
                                        },
                                        {
                                            label: 'Magnet',
                                            active: magnetMode,
                                            onClick: onToggleMagnet,
                                            Icon: MagnetIcon,
                                        },
                                        {
                                            label: 'Countdown',
                                            active: showCountdown,
                                            onClick: onToggleCountdown,
                                            Icon: ClockIcon,
                                            badge: 0,
                                        },
                                        {
                                            label: 'Positions',
                                            active: showPositions,
                                            onClick: onTogglePositions,
                                            Icon: TrendingUpIcon,
                                            badge: activePositionCount,
                                        },
                                    ].map(({ label, active, onClick, Icon, badge }) => (
                                        <button
                                            key={label}
                                            type="button"
                                            onClick={onClick}
                                            aria-pressed={active}
                                            className="flex items-center justify-between gap-2 rounded-lg border border-white/[0.06] bg-surface-alt px-2.5 py-2 text-xs text-fg-secondary transition-colors hover:border-white/[0.14] hover:text-fg-primary"
                                        >
                                            <span className="flex items-center gap-1.5 truncate">
                                                <Icon className="h-3.5 w-3.5 shrink-0 text-fg-muted" />
                                                <span className="truncate">{label}</span>
                                                {badge != null && badge > 0 && (
                                                    <span className="tabular-metric rounded-full bg-accent-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-accent-200">
                                                        {badge}
                                                    </span>
                                                )}
                                            </span>
                                            <span
                                                className={[
                                                    'h-4 w-7 shrink-0 rounded-full p-0.5 transition-colors',
                                                    active ? 'bg-accent-600' : 'bg-white/[0.12]',
                                                ].join(' ')}
                                            >
                                                <span
                                                    className={[
                                                        'block h-3 w-3 rounded-full bg-white transition-transform',
                                                        active ? 'translate-x-3' : 'translate-x-0',
                                                    ].join(' ')}
                                                />
                                            </span>
                                        </button>
                                    ))}
                                </div>
                            </section>

                            {/* Layouts Section */}
                            <section>
                                <p className="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                    Layouts
                                </p>
                                <div className="space-y-2 rounded-xl border border-white/[0.06] bg-surface-alt p-2.5">
                                    <input
                                        type="text"
                                        value={layoutName}
                                        onChange={(e) => onChangeLayoutName(e.target.value)}
                                        aria-label="Layout name"
                                        placeholder="Layout name..."
                                        className="h-8 w-full rounded-lg border border-white/[0.08] bg-input px-2.5 text-xs font-medium text-fg-primary placeholder:text-fg-muted focus:border-accent-400 focus:outline-none"
                                    />
                                    <div className="grid grid-cols-2 gap-1.5">
                                        <button
                                            type="button"
                                            onClick={() => {
                                                onNewLayout();
                                                setOpenMenu(null);
                                            }}
                                            className="inline-flex h-8 items-center justify-center gap-1.5 rounded-lg border border-white/[0.08] bg-surface px-2.5 text-xs font-medium text-accent-200 transition-colors hover:bg-white/[0.06]"
                                        >
                                            <PlusIcon className="h-3.5 w-3.5" />
                                            <span>New</span>
                                        </button>
                                        <button
                                            type="button"
                                            onClick={onSaveLayout}
                                            disabled={savingLayout || !selectedInstrument}
                                            className="btn-nebula-primary inline-flex h-8 items-center justify-center gap-1.5 rounded-lg px-2.5 text-xs font-medium disabled:cursor-not-allowed disabled:opacity-50"
                                        >
                                            <BookmarkIcon className="h-3.5 w-3.5" />
                                            <span>{savingLayout ? 'Saving...' : 'Save Layout'}</span>
                                        </button>
                                    </div>

                                    {savedLayouts.length === 0 ? (
                                        <p className="py-2 text-center text-[11px] text-fg-muted">
                                            No saved layouts yet.
                                        </p>
                                    ) : (
                                        <ul className="max-h-36 space-y-1 overflow-y-auto pt-1">
                                            {savedLayouts.map((layout) => {
                                                const isCurrent = layout.id === activeLayoutId;
                                                return (
                                                    <li
                                                        key={layout.id}
                                                        className={[
                                                            'flex items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 transition-colors',
                                                            isCurrent
                                                                ? 'bg-accent-500/15 ring-1 ring-accent-400/35'
                                                                : 'bg-surface hover:bg-white/[0.05]',
                                                        ].join(' ')}
                                                    >
                                                        <button
                                                            type="button"
                                                            onClick={() => {
                                                                onLoadLayout(layout);
                                                                setOpenMenu(null);
                                                            }}
                                                            className="min-w-0 flex-1 text-left"
                                                        >
                                                            <p className="truncate text-xs font-medium text-fg-primary">
                                                                {layout.name}
                                                            </p>
                                                            <p className="text-[10px] text-fg-muted">
                                                                {layout.timeframe} · {layout.indicators.length}{' '}
                                                                indicators
                                                            </p>
                                                        </button>
                                                        <button
                                                            type="button"
                                                            onClick={() => onDeleteLayout(layout.id)}
                                                            aria-label={`Delete layout ${layout.name}`}
                                                            className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-fg-muted transition-colors hover:bg-[rgba(244,63,94,0.14)] hover:text-danger-text"
                                                        >
                                                            <TrashIcon className="h-3.5 w-3.5" />
                                                        </button>
                                                    </li>
                                                );
                                            })}
                                        </ul>
                                    )}
                                </div>
                            </section>

                            {/* Quick Actions */}
                            <section>
                                <p className="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                    Quick Actions
                                </p>
                                <div className="grid grid-cols-2 gap-1.5">
                                    <button
                                        type="button"
                                        onClick={() => {
                                            onOpenAlertModal();
                                            setOpenMenu(null);
                                        }}
                                        disabled={!selectedInstrument}
                                        className="inline-flex h-9 items-center justify-center gap-1.5 rounded-lg border border-white/[0.08] bg-surface-alt px-3 text-xs font-medium text-fg-primary transition-colors hover:border-white/[0.15] hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-40"
                                    >
                                        <BellIcon className="h-3.5 w-3.5 text-accent-300" />
                                        <span>Price Alert</span>
                                    </button>
                                    <button
                                        type="button"
                                        onClick={() => {
                                            onToggleReplay();
                                            setOpenMenu(null);
                                        }}
                                        disabled={!selectedInstrument}
                                        aria-pressed={replayActive}
                                        className={[
                                            'inline-flex h-9 items-center justify-center gap-1.5 rounded-lg border px-3 text-xs font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-40',
                                            replayActive
                                                ? 'border-accent-400/50 bg-accent-500/20 text-accent-200'
                                                : 'border-white/[0.08] bg-surface-alt text-fg-primary hover:border-white/[0.15] hover:bg-elevated',
                                        ].join(' ')}
                                    >
                                        <RewindIcon className="h-3.5 w-3.5 text-accent-300" />
                                        <span>{replayActive ? 'Exit Replay' : 'Bar Replay'}</span>
                                    </button>
                                    <button
                                        type="button"
                                        onClick={() => {
                                            onTakeScreenshot();
                                            setOpenMenu(null);
                                        }}
                                        disabled={!selectedInstrument}
                                        className="inline-flex h-9 items-center justify-center gap-1.5 rounded-lg border border-white/[0.08] bg-surface-alt px-3 text-xs font-medium text-fg-primary transition-colors hover:border-white/[0.15] hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-40"
                                    >
                                        <CameraIcon className="h-3.5 w-3.5 text-accent-300" />
                                        <span>Screenshot PNG</span>
                                    </button>
                                    <button
                                        type="button"
                                        onClick={() => {
                                            onToggleFullscreen();
                                            setOpenMenu(null);
                                        }}
                                        className="inline-flex h-9 items-center justify-center gap-1.5 rounded-lg border border-white/[0.08] bg-surface-alt px-3 text-xs font-medium text-fg-primary transition-colors hover:border-white/[0.15] hover:bg-elevated"
                                    >
                                        {isFullscreen ? (
                                            <MinimizeIcon className="h-3.5 w-3.5 text-accent-300" />
                                        ) : (
                                            <MaximizeIcon className="h-3.5 w-3.5 text-accent-300" />
                                        )}
                                        <span>{isFullscreen ? 'Exit Fullscreen' : 'Fullscreen'}</span>
                                    </button>
                                </div>
                            </section>
                        </div>
                    </div>
                </div>
            )}
        </div>
    );
}
