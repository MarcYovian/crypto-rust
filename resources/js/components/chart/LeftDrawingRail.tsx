import { useState } from 'react';
import type { ComponentType, SVGProps } from 'react';
import {
    CloseIcon,
    CrosshairIcon,
    EyeIcon,
    EyeOffIcon,
    FibIcon,
    HorizontalLineIcon,
    LockIcon,
    LongPositionIcon,
    MagnetIcon,
    PencilIcon,
    RayIcon,
    RectangleIcon,
    RedoIcon,
    RulerIcon,
    ShortPositionIcon,
    TrashIcon,
    TrendlineIcon,
    TypeTextIcon,
    UndoIcon,
    UnlockIcon,
    VerticalLineIcon,
} from '@/components/Icons';
import { getToolLabel } from '@/lib/drawings/types';
import type { DrawingToolType } from '@/types';

interface LeftDrawingRailProps {
    activeTool: DrawingToolType;
    magnetMode: boolean;
    isLockedAll: boolean;
    isHiddenAll: boolean;
    canUndo: boolean;
    canRedo: boolean;
    hasDrawings: boolean;
    onSelectTool: (tool: DrawingToolType) => void;
    onToggleMagnet: () => void;
    onToggleLockAll: () => void;
    onToggleHideAll: () => void;
    onUndo: () => void;
    onRedo: () => void;
    onClearAll: () => void;
}

interface ToolButtonDef {
    id: DrawingToolType;
    icon: ComponentType<SVGProps<SVGSVGElement>>;
    label: string;
}

const DRAWING_TOOLS: ToolButtonDef[] = [
    { id: 'select', icon: CrosshairIcon, label: getToolLabel('select') },
    { id: 'trendline', icon: TrendlineIcon, label: getToolLabel('trendline') },
    { id: 'ray', icon: RayIcon, label: getToolLabel('ray') },
    { id: 'hline', icon: HorizontalLineIcon, label: getToolLabel('hline') },
    { id: 'vline', icon: VerticalLineIcon, label: getToolLabel('vline') },
    { id: 'fib_retracement', icon: FibIcon, label: getToolLabel('fib_retracement') },
    { id: 'rectangle', icon: RectangleIcon, label: getToolLabel('rectangle') },
    { id: 'long_position', icon: LongPositionIcon, label: getToolLabel('long_position') },
    { id: 'short_position', icon: ShortPositionIcon, label: getToolLabel('short_position') },
    { id: 'text', icon: TypeTextIcon, label: getToolLabel('text') },
    { id: 'ruler', icon: RulerIcon, label: getToolLabel('ruler') },
];

export default function LeftDrawingRail({
    activeTool,
    magnetMode,
    isLockedAll,
    isHiddenAll,
    canUndo,
    canRedo,
    hasDrawings,
    onSelectTool,
    onToggleMagnet,
    onToggleLockAll,
    onToggleHideAll,
    onUndo,
    onRedo,
    onClearAll,
}: LeftDrawingRailProps) {
    const [mobileOpen, setMobileOpen] = useState(false);

    const railBtnClass = (active: boolean, danger = false) =>
        [
            'inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md transition-colors',
            active
                ? 'bg-accent-500/20 text-accent-300 ring-1 ring-accent-500/45'
                : danger
                  ? 'text-fg-muted hover:bg-[rgba(244,63,94,0.16)] hover:text-danger-text'
                  : 'text-fg-secondary hover:bg-white/[0.06] hover:text-fg-primary',
        ].join(' ');

    return (
        <>
            {/* Desktop Left Drawing Rail (44px) */}
            <aside
                aria-label="Chart drawing tools"
                className="hidden h-full w-11 shrink-0 flex-col items-center justify-between overflow-y-auto border-r border-white/[0.06] bg-surface py-2 md:flex"
            >
                <div className="flex flex-col items-center gap-1">
                    {DRAWING_TOOLS.map((tool) => {
                        const Icon = tool.icon;
                        const active = activeTool === tool.id;
                        return (
                            <button
                                key={tool.id}
                                type="button"
                                onClick={() => onSelectTool(tool.id)}
                                title={tool.label}
                                aria-label={tool.label}
                                aria-pressed={active}
                                className={railBtnClass(active)}
                            >
                                <Icon className="h-4 w-4" />
                            </button>
                        );
                    })}

                    <div className="my-1 h-px w-6 bg-white/[0.08]" />

                    <button
                        type="button"
                        onClick={onToggleMagnet}
                        title={magnetMode ? 'Magnet Mode: ON' : 'Magnet Mode: OFF'}
                        aria-label="Toggle Magnet Mode"
                        aria-pressed={magnetMode}
                        className={railBtnClass(magnetMode)}
                    >
                        <MagnetIcon className="h-4 w-4" />
                    </button>

                    <button
                        type="button"
                        onClick={onToggleLockAll}
                        title={isLockedAll ? 'Unlock All Drawings' : 'Lock All Drawings'}
                        aria-label={isLockedAll ? 'Unlock All Drawings' : 'Lock All Drawings'}
                        aria-pressed={isLockedAll}
                        className={railBtnClass(isLockedAll)}
                    >
                        {isLockedAll ? <LockIcon className="h-4 w-4" /> : <UnlockIcon className="h-4 w-4" />}
                    </button>

                    <button
                        type="button"
                        onClick={onToggleHideAll}
                        title={isHiddenAll ? 'Show All Drawings' : 'Hide All Drawings'}
                        aria-label={isHiddenAll ? 'Show All Drawings' : 'Hide All Drawings'}
                        aria-pressed={isHiddenAll}
                        className={railBtnClass(isHiddenAll)}
                    >
                        {isHiddenAll ? <EyeOffIcon className="h-4 w-4" /> : <EyeIcon className="h-4 w-4" />}
                    </button>
                </div>

                <div className="flex flex-col items-center gap-1 pt-2">
                    <div className="mb-1 h-px w-6 bg-white/[0.08]" />

                    <button
                        type="button"
                        onClick={onUndo}
                        disabled={!canUndo}
                        title="Undo (Ctrl+Z)"
                        aria-label="Undo"
                        className="inline-flex h-8 w-8 items-center justify-center rounded-md text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary disabled:cursor-not-allowed disabled:opacity-35"
                    >
                        <UndoIcon className="h-4 w-4" />
                    </button>

                    <button
                        type="button"
                        onClick={onRedo}
                        disabled={!canRedo}
                        title="Redo (Ctrl+Shift+Z)"
                        aria-label="Redo"
                        className="inline-flex h-8 w-8 items-center justify-center rounded-md text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary disabled:cursor-not-allowed disabled:opacity-35"
                    >
                        <RedoIcon className="h-4 w-4" />
                    </button>

                    <button
                        type="button"
                        onClick={onClearAll}
                        disabled={!hasDrawings}
                        title="Clear All Drawings"
                        aria-label="Clear All Drawings"
                        className="inline-flex h-8 w-8 items-center justify-center rounded-md text-fg-muted transition-colors hover:bg-[rgba(244,63,94,0.16)] hover:text-danger-text disabled:cursor-not-allowed disabled:opacity-35"
                    >
                        <TrashIcon className="h-4 w-4" />
                    </button>
                </div>
            </aside>

            {/* Mobile Floating Toggle Button + Tool Palette */}
            <div className="md:hidden">
                {mobileOpen && (
                    <div className="glass-overlay fixed bottom-20 left-2 z-20 flex w-[232px] flex-col gap-2 rounded-xl border border-white/[0.10] p-2.5 shadow-(--shadow-elevated)">
                        <div className="flex items-center justify-between border-b border-white/[0.08] pb-1.5">
                            <span className="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
                                Drawing Tools
                            </span>
                            <button
                                type="button"
                                onClick={() => setMobileOpen(false)}
                                aria-label="Close drawing tools"
                                className="inline-flex h-6 w-6 items-center justify-center rounded text-fg-muted hover:bg-white/[0.08] hover:text-fg-primary"
                            >
                                <CloseIcon className="h-3.5 w-3.5" />
                            </button>
                        </div>

                        <div className="grid grid-cols-5 gap-1">
                            {DRAWING_TOOLS.map((tool) => {
                                const Icon = tool.icon;
                                const active = activeTool === tool.id;
                                return (
                                    <button
                                        key={tool.id}
                                        type="button"
                                        onClick={() => {
                                            onSelectTool(tool.id);
                                            setMobileOpen(false);
                                        }}
                                        title={tool.label}
                                        aria-label={tool.label}
                                        aria-pressed={active}
                                        className={railBtnClass(active)}
                                    >
                                        <Icon className="h-4 w-4" />
                                    </button>
                                );
                            })}
                        </div>

                        <div className="flex items-center justify-between border-t border-white/[0.08] pt-1.5">
                            <div className="flex items-center gap-1">
                                <button
                                    type="button"
                                    onClick={onToggleMagnet}
                                    title="Magnet Mode"
                                    aria-label="Toggle Magnet Mode"
                                    className={railBtnClass(magnetMode)}
                                >
                                    <MagnetIcon className="h-4 w-4" />
                                </button>
                                <button
                                    type="button"
                                    onClick={onToggleLockAll}
                                    title={isLockedAll ? 'Unlock All' : 'Lock All'}
                                    aria-label={isLockedAll ? 'Unlock All' : 'Lock All'}
                                    className={railBtnClass(isLockedAll)}
                                >
                                    {isLockedAll ? (
                                        <LockIcon className="h-4 w-4" />
                                    ) : (
                                        <UnlockIcon className="h-4 w-4" />
                                    )}
                                </button>
                                <button
                                    type="button"
                                    onClick={onToggleHideAll}
                                    title={isHiddenAll ? 'Show All' : 'Hide All'}
                                    aria-label={isHiddenAll ? 'Show All' : 'Hide All'}
                                    className={railBtnClass(isHiddenAll)}
                                >
                                    {isHiddenAll ? <EyeOffIcon className="h-4 w-4" /> : <EyeIcon className="h-4 w-4" />}
                                </button>
                            </div>

                            <div className="flex items-center gap-1">
                                <button
                                    type="button"
                                    onClick={onUndo}
                                    disabled={!canUndo}
                                    aria-label="Undo"
                                    className="inline-flex h-8 w-8 items-center justify-center rounded-md text-fg-secondary hover:bg-white/[0.06] disabled:opacity-35"
                                >
                                    <UndoIcon className="h-4 w-4" />
                                </button>
                                <button
                                    type="button"
                                    onClick={onRedo}
                                    disabled={!canRedo}
                                    aria-label="Redo"
                                    className="inline-flex h-8 w-8 items-center justify-center rounded-md text-fg-secondary hover:bg-white/[0.06] disabled:opacity-35"
                                >
                                    <RedoIcon className="h-4 w-4" />
                                </button>
                                <button
                                    type="button"
                                    onClick={onClearAll}
                                    disabled={!hasDrawings}
                                    aria-label="Clear All Drawings"
                                    className="inline-flex h-8 w-8 items-center justify-center rounded-md text-fg-muted hover:bg-[rgba(244,63,94,0.16)] hover:text-danger-text disabled:opacity-35"
                                >
                                    <TrashIcon className="h-4 w-4" />
                                </button>
                            </div>
                        </div>
                    </div>
                )}

                <button
                    type="button"
                    onClick={() => setMobileOpen((prev) => !prev)}
                    aria-label="Toggle drawing tools"
                    aria-expanded={mobileOpen}
                    className={[
                        'glass-overlay fixed bottom-10 left-2 z-20 inline-flex h-9 w-9 items-center justify-center rounded-full border border-white/[0.12] shadow-(--shadow-elevated) transition-colors',
                        activeTool !== 'select' || mobileOpen
                            ? 'bg-accent-500/25 text-accent-300 ring-1 ring-accent-500/50'
                            : 'text-fg-secondary hover:text-fg-primary',
                    ].join(' ')}
                >
                    <PencilIcon className="h-4 w-4" />
                </button>
            </div>
        </>
    );
}
