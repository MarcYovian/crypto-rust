import { useEffect } from 'react';
import { CloseIcon, EyeIcon, EyeOffIcon, PlusIcon, TrashIcon } from '@/components/Icons';
import { INDICATOR_REGISTRY } from '@/lib/indicators/registry';
import type { IndicatorType, LayoutIndicatorItem } from '@/lib/indicators/types';

interface IndicatorModalProps {
    open: boolean;
    indicators: LayoutIndicatorItem[];
    onClose: () => void;
    onAdd: (type: IndicatorType) => void;
    onUpdate: (id: string, patch: Partial<LayoutIndicatorItem>) => void;
    onRemove: (id: string) => void;
}

const INDICATOR_TYPES: IndicatorType[] = ['EMA', 'SMA', 'BB', 'VWAP', 'SUPERTREND', 'RSI', 'MACD', 'ATR', 'STOCH'];

export default function IndicatorModal({ open, indicators, onClose, onAdd, onUpdate, onRemove }: IndicatorModalProps) {
    useEffect(() => {
        if (!open) return;

        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                onClose();
            }
        };

        window.addEventListener('keydown', handleKeyDown);
        return () => window.removeEventListener('keydown', handleKeyDown);
    }, [open, onClose]);

    if (!open) return null;

    return (
        <div
            className="fixed inset-0 z-50 flex items-center justify-center p-4"
            role="dialog"
            aria-modal="true"
            aria-labelledby="indicator-modal-title"
        >
            <div
                className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                onClick={onClose}
                aria-hidden="true"
            />

            <div className="glass-overlay relative z-10 flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-[20px]">
                <div className="flex items-center justify-between border-b border-[rgba(255,255,255,0.08)] px-6 py-4">
                    <div>
                        <h2 id="indicator-modal-title" className="text-lg font-semibold text-fg-primary">
                            Indicators & Studies
                        </h2>
                        <p className="text-xs text-fg-muted">Add technical overlays or separate oscillator panes</p>
                    </div>
                    <button
                        type="button"
                        onClick={onClose}
                        aria-label="Close indicators modal"
                        className="inline-flex h-9 w-9 items-center justify-center rounded-[10px] border border-[rgba(255,255,255,0.08)] bg-white/[0.04] text-fg-secondary transition-colors hover:bg-white/[0.08] hover:text-fg-primary"
                    >
                        <CloseIcon className="h-4 w-4" />
                    </button>
                </div>

                <div className="flex-1 space-y-6 overflow-y-auto p-6">
                    {/* Add Indicator Catalog */}
                    <div>
                        <h3 className="mb-3 text-xs font-semibold uppercase tracking-wider text-fg-muted">
                            Add Indicator
                        </h3>
                        <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                            {INDICATOR_TYPES.map((type) => {
                                const def = INDICATOR_REGISTRY[type];
                                return (
                                    <button
                                        key={type}
                                        type="button"
                                        onClick={() => onAdd(type)}
                                        className="flex items-center justify-between rounded-[12px] border border-[rgba(255,255,255,0.08)] bg-surface-alt/80 px-3.5 py-2.5 text-left transition-colors hover:border-accent-400/40 hover:bg-elevated"
                                    >
                                        <div className="min-w-0">
                                            <div className="flex items-center gap-2">
                                                <span className="text-sm font-semibold text-fg-primary">
                                                    {def.shortLabel}
                                                </span>
                                                <span className="rounded-full border border-[rgba(255,255,255,0.08)] bg-white/[0.04] px-2 py-0.5 text-[10px] font-medium text-fg-secondary">
                                                    {def.paneMode === 'overlay' ? 'Overlay' : 'Pane'}
                                                </span>
                                            </div>
                                            <p className="truncate text-xs text-fg-muted">{def.label}</p>
                                        </div>
                                        <span className="ml-3 flex h-7 w-7 shrink-0 items-center justify-center rounded-[8px] bg-accent-500/15 text-accent-300">
                                            <PlusIcon className="h-4 w-4" />
                                        </span>
                                    </button>
                                );
                            })}
                        </div>
                    </div>

                    {/* Active Indicators */}
                    <div>
                        <h3 className="mb-3 text-xs font-semibold uppercase tracking-wider text-fg-muted">
                            Active on Chart ({indicators.length})
                        </h3>

                        {indicators.length === 0 ? (
                            <div className="rounded-[12px] border border-dashed border-[rgba(255,255,255,0.10)] bg-surface/50 px-4 py-6 text-center text-sm text-fg-muted">
                                No indicators added yet. Select one above to plot on the chart.
                            </div>
                        ) : (
                            <div className="space-y-3">
                                {indicators.map((item) => {
                                    const def = INDICATOR_REGISTRY[item.indicator_type];
                                    if (!def) return null;

                                    return (
                                        <div
                                            key={item.id}
                                            className="rounded-[14px] border border-[rgba(255,255,255,0.08)] bg-surface/90 p-4"
                                        >
                                            <div className="flex items-center justify-between gap-3">
                                                <div className="flex items-center gap-2.5">
                                                    <span className="text-sm font-semibold text-fg-primary">
                                                        {def.shortLabel}
                                                    </span>
                                                    <span className="text-xs text-fg-muted">
                                                        {def.paneMode === 'overlay' ? 'Price Overlay' : `Separate Pane`}
                                                    </span>
                                                </div>

                                                <div className="flex items-center gap-1.5">
                                                    <button
                                                        type="button"
                                                        onClick={() =>
                                                            onUpdate(item.id, {
                                                                is_visible: !item.is_visible,
                                                            })
                                                        }
                                                        aria-label={
                                                            item.is_visible
                                                                ? `Hide ${def.shortLabel}`
                                                                : `Show ${def.shortLabel}`
                                                        }
                                                        className="inline-flex h-8 w-8 items-center justify-center rounded-[8px] border border-[rgba(255,255,255,0.08)] bg-white/[0.04] text-fg-secondary transition-colors hover:bg-white/[0.08] hover:text-fg-primary"
                                                    >
                                                        {item.is_visible ? (
                                                            <EyeIcon className="h-4 w-4" />
                                                        ) : (
                                                            <EyeOffIcon className="h-4 w-4 text-fg-disabled" />
                                                        )}
                                                    </button>
                                                    <button
                                                        type="button"
                                                        onClick={() => onRemove(item.id)}
                                                        aria-label={`Remove ${def.shortLabel}`}
                                                        className="inline-flex h-8 w-8 items-center justify-center rounded-[8px] border border-[rgba(244,63,94,0.22)] bg-[rgba(244,63,94,0.08)] text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.16)]"
                                                    >
                                                        <TrashIcon className="h-4 w-4" />
                                                    </button>
                                                </div>
                                            </div>

                                            <div className="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
                                                {def.paramSchemas.map((schema) => {
                                                    const currentVal =
                                                        item.params[schema.key] ?? def.defaultParams[schema.key] ?? 0;
                                                    return (
                                                        <label key={schema.key} className="flex flex-col gap-1 text-xs">
                                                            <span className="text-fg-secondary">{schema.label}</span>
                                                            <input
                                                                type="number"
                                                                min={schema.min}
                                                                max={schema.max}
                                                                step={schema.step}
                                                                value={currentVal}
                                                                onChange={(e) => {
                                                                    const parsed = Number(e.target.value);
                                                                    if (!Number.isFinite(parsed)) return;
                                                                    onUpdate(item.id, {
                                                                        params: {
                                                                            ...item.params,
                                                                            [schema.key]: parsed,
                                                                        },
                                                                    });
                                                                }}
                                                                className="tabular-metric h-9 rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-input px-3 text-sm text-fg-primary focus:border-accent-400 focus:outline-none"
                                                            />
                                                        </label>
                                                    );
                                                })}

                                                {def.styleSchemas.map((schema) => {
                                                    const currentColor = String(
                                                        item.style[schema.key] ??
                                                            def.defaultStyle[schema.key] ??
                                                            '#9B82FF',
                                                    );
                                                    return (
                                                        <label key={schema.key} className="flex flex-col gap-1 text-xs">
                                                            <span className="text-fg-secondary">{schema.label}</span>
                                                            <div className="flex h-9 items-center gap-2 rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-input px-2.5">
                                                                <input
                                                                    type="color"
                                                                    value={currentColor}
                                                                    onChange={(e) =>
                                                                        onUpdate(item.id, {
                                                                            style: {
                                                                                ...item.style,
                                                                                [schema.key]: e.target.value,
                                                                            },
                                                                        })
                                                                    }
                                                                    className="h-6 w-8 cursor-pointer rounded border-0 bg-transparent p-0"
                                                                />
                                                                <span className="font-mono text-xs text-fg-secondary">
                                                                    {currentColor.toUpperCase()}
                                                                </span>
                                                            </div>
                                                        </label>
                                                    );
                                                })}
                                            </div>
                                        </div>
                                    );
                                })}
                            </div>
                        )}
                    </div>
                </div>
            </div>
        </div>
    );
}
