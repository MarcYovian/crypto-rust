import { CloseIcon, PauseIcon, PlayIcon, RewindIcon, SkipForwardIcon } from '@/components/Icons';
import { formatTimestampInTz } from '@/lib/chart/transforms';

export type ReplaySpeed = 1 | 2 | 5 | 10;

interface ReplayControlBarProps {
    isPlaying: boolean;
    isPickingCutPoint: boolean;
    speed: ReplaySpeed;
    currentIndex: number;
    totalBars: number;
    currentTimestamp: number | null;
    timezone: string;
    onTogglePlay: () => void;
    onStepForward: () => void;
    onChangeSpeed: (speed: ReplaySpeed) => void;
    onTogglePickMode: () => void;
    onExit: () => void;
}

const SPEED_OPTIONS: ReplaySpeed[] = [1, 2, 5, 10];

export default function ReplayControlBar({
    isPlaying,
    isPickingCutPoint,
    speed,
    currentIndex,
    totalBars,
    currentTimestamp,
    timezone,
    onTogglePlay,
    onStepForward,
    onChangeSpeed,
    onTogglePickMode,
    onExit,
}: ReplayControlBarProps) {
    const atEnd = currentIndex >= totalBars - 1;

    return (
        <div
            role="region"
            aria-label="Bar replay controls"
            className="pointer-events-none absolute inset-x-0 bottom-3 z-30 flex justify-center px-3"
        >
            <div className="glass-overlay pointer-events-auto flex flex-wrap items-center gap-1.5 rounded-2xl border border-white/[0.12] px-3 py-1.5 shadow-(--shadow-floating) sm:gap-2">
                {/* Replay Badge / Pick Cut Point */}
                <button
                    type="button"
                    onClick={onTogglePickMode}
                    title="Click a candle on the chart to set replay cut point"
                    className={[
                        'inline-flex h-7 items-center gap-1.5 rounded-lg border px-2 text-[11px] font-semibold transition-colors',
                        isPickingCutPoint
                            ? 'border-amber-400/50 bg-amber-500/20 text-amber-200 animate-pulse'
                            : 'border-accent-400/35 bg-accent-500/15 text-accent-200 hover:bg-accent-500/25',
                    ].join(' ')}
                >
                    <RewindIcon className="h-3.5 w-3.5" />
                    <span>{isPickingCutPoint ? 'Click Candle...' : 'Pick Cut Point'}</span>
                </button>

                <div className="h-4 w-px bg-white/[0.10]" aria-hidden="true" />

                {/* Play / Pause */}
                <button
                    type="button"
                    onClick={onTogglePlay}
                    disabled={atEnd && !isPlaying}
                    aria-label={isPlaying ? 'Pause replay' : 'Play replay'}
                    title={isPlaying ? 'Pause' : 'Play'}
                    className="btn-nebula-primary inline-flex h-7 w-7 items-center justify-center rounded-lg disabled:cursor-not-allowed disabled:opacity-40"
                >
                    {isPlaying ? <PauseIcon className="h-3.5 w-3.5" /> : <PlayIcon className="h-3.5 w-3.5" />}
                </button>

                {/* Step Forward (+1) */}
                <button
                    type="button"
                    onClick={onStepForward}
                    disabled={atEnd}
                    aria-label="Step forward 1 bar"
                    title="Step Forward (+1)"
                    className="inline-flex h-7 items-center gap-1 rounded-lg border border-white/[0.08] bg-surface-alt px-2 text-[11px] font-semibold text-fg-primary transition-colors hover:border-white/[0.16] hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-40"
                >
                    <SkipForwardIcon className="h-3.5 w-3.5" />
                    <span className="hidden sm:inline">+1</span>
                </button>

                {/* Speed Selector */}
                <div
                    role="group"
                    aria-label="Replay speed"
                    className="inline-flex h-7 items-center rounded-lg border border-white/[0.08] bg-input p-0.5"
                >
                    {SPEED_OPTIONS.map((opt) => {
                        const active = speed === opt;
                        return (
                            <button
                                key={opt}
                                type="button"
                                onClick={() => onChangeSpeed(opt)}
                                aria-pressed={active}
                                className={[
                                    'h-6 rounded-md px-1.5 font-mono text-[11px] font-semibold transition-colors',
                                    active
                                        ? 'bg-accent-600 text-white'
                                        : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                                ].join(' ')}
                            >
                                {opt}x
                            </button>
                        );
                    })}
                </div>

                {/* Current Timestamp & Bar Counter */}
                <div className="hidden items-center gap-1.5 px-1 text-[11px] text-fg-secondary md:flex">
                    <span className="tabular-metric font-mono text-fg-primary">
                        {currentTimestamp !== null ? formatTimestampInTz(currentTimestamp, timezone) : '—'}
                    </span>
                    <span className="tabular-metric text-fg-muted">
                        ({Math.min(currentIndex + 1, totalBars)}/{totalBars})
                    </span>
                </div>

                <div className="h-4 w-px bg-white/[0.10]" aria-hidden="true" />

                {/* Exit Replay */}
                <button
                    type="button"
                    onClick={onExit}
                    aria-label="Exit bar replay"
                    title="Exit Replay (Esc)"
                    className="inline-flex h-7 items-center gap-1 rounded-lg border border-[rgba(244,63,94,0.28)] bg-[rgba(244,63,94,0.10)] px-2 text-[11px] font-semibold text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.18)]"
                >
                    <CloseIcon className="h-3.5 w-3.5" />
                    <span>Exit</span>
                </button>
            </div>
        </div>
    );
}
