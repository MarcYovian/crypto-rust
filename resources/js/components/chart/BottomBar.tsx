import { useEffect, useMemo, useRef, useState } from 'react';
import { CheckIcon, ChevronDownIcon, ClockIcon } from '@/components/Icons';
import { formatClockInTz, getTimezoneOptions, getUtcOffsetLabel } from '@/lib/chart/transforms';
import type { DateRangePreset, ScaleMode } from '@/types';

const DATE_RANGE_PRESETS: DateRangePreset[] = ['1D', '5D', '1M', '3M', '6M', 'YTD', '1Y', 'All'];

export interface BottomBarProps {
    timezone: string;
    scaleMode: ScaleMode;
    onApplyDateRange: (preset: DateRangePreset) => void;
    onChangeTimezone: (tz: string) => void;
    onTogglePercentScale: () => void;
    onToggleLogScale: () => void;
    onAutoScale: () => void;
}

type BottomMenu = 'range' | 'tz' | null;

export default function BottomBar({
    timezone,
    scaleMode,
    onApplyDateRange,
    onChangeTimezone,
    onTogglePercentScale,
    onToggleLogScale,
    onAutoScale,
}: BottomBarProps) {
    const [now, setNow] = useState<Date>(() => new Date());
    const [openMenu, setOpenMenu] = useState<BottomMenu>(null);
    const barRef = useRef<HTMLDivElement | null>(null);

    const timezoneOptions = useMemo(() => getTimezoneOptions(), []);

    useEffect(() => {
        const timer = window.setInterval(() => {
            setNow(new Date());
        }, 1000);
        return () => window.clearInterval(timer);
    }, []);

    useEffect(() => {
        if (!openMenu) return;

        const handleMouseDown = (event: MouseEvent) => {
            if (barRef.current && !barRef.current.contains(event.target as Node)) {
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

    const clockLabelFull = formatClockInTz(now, timezone, true);
    const clockLabelShort = formatClockInTz(now, timezone, false);

    return (
        <div
            ref={barRef}
            className="flex h-8 w-full items-center justify-between gap-2 border-t border-white/[0.06] bg-surface px-2 text-[11px] sm:px-2.5"
        >
            {/* Left: Quick Date Range Presets */}
            <div className="flex items-center">
                {/* Mobile Range Popover Trigger (< sm) */}
                <div className="relative sm:hidden">
                    <button
                        type="button"
                        onClick={() => setOpenMenu((prev) => (prev === 'range' ? null : 'range'))}
                        aria-expanded={openMenu === 'range'}
                        aria-label="Quick date range"
                        className={[
                            'inline-flex h-6 items-center gap-1 rounded px-2 font-medium transition-colors',
                            openMenu === 'range'
                                ? 'bg-white/[0.08] text-fg-primary'
                                : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
                        ].join(' ')}
                    >
                        <span>Range</span>
                        <ChevronDownIcon className="h-3 w-3 text-fg-muted" />
                    </button>

                    {openMenu === 'range' && (
                        <div className="glass-overlay absolute bottom-full left-0 z-40 mb-1.5 w-56 max-w-[calc(100vw-16px)] overflow-hidden rounded-xl p-2">
                            <p className="px-1 pb-1.5 pt-0.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                Quick Date Range
                            </p>
                            <div className="grid grid-cols-4 gap-1">
                                {DATE_RANGE_PRESETS.map((preset) => (
                                    <button
                                        key={preset}
                                        type="button"
                                        onClick={() => {
                                            onApplyDateRange(preset);
                                            setOpenMenu(null);
                                        }}
                                        className="h-8 rounded-lg border border-white/[0.06] bg-surface-alt text-xs font-medium text-fg-secondary transition-colors hover:border-accent-400/40 hover:bg-elevated hover:text-fg-primary"
                                    >
                                        {preset}
                                    </button>
                                ))}
                            </div>
                        </div>
                    )}
                </div>

                {/* Desktop Inline Quick Date Range Strip (>= sm) */}
                <div
                    role="group"
                    aria-label="Quick date range"
                    className="hidden items-center gap-0.5 overflow-x-auto sm:flex"
                >
                    {DATE_RANGE_PRESETS.map((preset) => (
                        <button
                            key={preset}
                            type="button"
                            onClick={() => onApplyDateRange(preset)}
                            className="h-6 rounded px-2 font-medium text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                        >
                            {preset}
                        </button>
                    ))}
                </div>
            </div>

            {/* Right: Live UTC Locale Clock & Scale Toggles */}
            <div className="flex shrink-0 items-center gap-1.5">
                {/* Timezone Picker Popover */}
                <div className="relative">
                    <button
                        type="button"
                        onClick={() => setOpenMenu((prev) => (prev === 'tz' ? null : 'tz'))}
                        aria-expanded={openMenu === 'tz'}
                        title={`Chart timezone: ${timezone}`}
                        className="tabular-metric inline-flex h-6 items-center gap-1 rounded px-1.5 font-mono text-[11px] text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary sm:gap-1.5 sm:px-2"
                    >
                        <ClockIcon className="h-3 w-3 shrink-0 text-fg-muted" />
                        <span className="sm:hidden">{clockLabelShort}</span>
                        <span className="hidden sm:inline">{clockLabelFull}</span>
                    </button>

                    {openMenu === 'tz' && (
                        <div className="glass-overlay absolute bottom-full right-0 z-40 mb-1.5 w-60 max-w-[calc(100vw-16px)] overflow-hidden rounded-xl p-1.5">
                            <p className="px-2 pb-1 pt-0.5 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
                                Chart Timezone
                            </p>
                            <div className="space-y-0.5">
                                {timezoneOptions.map((opt) => {
                                    const active = opt.value === timezone;
                                    const offset = getUtcOffsetLabel(opt.value, now);
                                    return (
                                        <button
                                            key={opt.value}
                                            type="button"
                                            onClick={() => {
                                                onChangeTimezone(opt.value);
                                                setOpenMenu(null);
                                            }}
                                            className={[
                                                'flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors',
                                                active
                                                    ? 'bg-accent-500/15 font-medium text-fg-primary'
                                                    : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
                                            ].join(' ')}
                                        >
                                            <span className="truncate">{opt.label}</span>
                                            <span className="flex shrink-0 items-center gap-1.5">
                                                <span className="font-mono text-[10px] text-fg-muted">{offset}</span>
                                                {active && <CheckIcon className="h-3 w-3 text-accent-300" />}
                                            </span>
                                        </button>
                                    );
                                })}
                            </div>
                        </div>
                    )}
                </div>

                <div className="h-3.5 w-px bg-white/[0.08]" aria-hidden="true" />

                {/* Scale Toggles: %, log, auto */}
                <div role="group" aria-label="Price scale mode" className="flex items-center gap-1 sm:gap-0.5">
                    <button
                        type="button"
                        onClick={onTogglePercentScale}
                        aria-pressed={scaleMode === 'percent'}
                        title="Toggle Percentage Scale"
                        className={[
                            'h-6 rounded px-2 font-mono text-[11px] font-medium transition-colors sm:px-1.5',
                            scaleMode === 'percent'
                                ? 'bg-accent-500/20 text-accent-200 ring-1 ring-accent-400/35'
                                : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
                        ].join(' ')}
                    >
                        %
                    </button>
                    <button
                        type="button"
                        onClick={onToggleLogScale}
                        aria-pressed={scaleMode === 'log'}
                        title="Toggle Logarithmic Scale"
                        className={[
                            'h-6 rounded px-2 font-mono text-[11px] font-medium transition-colors sm:px-1.5',
                            scaleMode === 'log'
                                ? 'bg-accent-500/20 text-accent-200 ring-1 ring-accent-400/35'
                                : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
                        ].join(' ')}
                    >
                        log
                    </button>
                    <button
                        type="button"
                        onClick={onAutoScale}
                        title="Auto-fit price scale"
                        className="h-6 rounded px-2 font-mono text-[11px] font-medium text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary sm:px-1.5"
                    >
                        auto
                    </button>
                </div>
            </div>
        </div>
    );
}
