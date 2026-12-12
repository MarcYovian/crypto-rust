import { useEffect, useRef, useState } from 'react';
import { LockIcon, TrashIcon, UnlockIcon } from '@/components/Icons';
import { DRAWING_COLOR_PALETTE, getToolLabel } from '@/lib/drawings/types';
import type { ChartDrawingDto, DrawingStyle } from '@/types';

interface DrawingToolbarProps {
    drawing: ChartDrawingDto;
    onUpdateStyle: (id: string, style: DrawingStyle) => void;
    onToggleLock: (id: string, isLocked: boolean) => void;
    onDelete: (id: string) => void;
}

const LINE_WIDTHS = [1, 2, 3] as const;

export default function DrawingToolbar({ drawing, onUpdateStyle, onToggleLock, onDelete }: DrawingToolbarProps) {
    const activeColor =
        typeof drawing.style?.color === 'string' && drawing.style.color ? drawing.style.color : '#9B82FF';
    const activeWidth =
        typeof drawing.style?.lineWidth === 'number' && drawing.style.lineWidth > 0 ? drawing.style.lineWidth : 2;

    const currentText = typeof drawing.style?.text === 'string' ? drawing.style.text : 'Note';
    const [textValue, setTextValue] = useState(currentText);
    const textInputRef = useRef<HTMLInputElement | null>(null);

    useEffect(() => {
        setTextValue(typeof drawing.style?.text === 'string' ? drawing.style.text : 'Note');
    }, [drawing.id, drawing.style?.text]);

    useEffect(() => {
        if (drawing.tool_type === 'text') {
            textInputRef.current?.focus();
            textInputRef.current?.select();
        }
    }, [drawing.id, drawing.tool_type]);

    const handleCommitText = (next: string) => {
        const trimmed = next.trim() || 'Note';
        setTextValue(trimmed);
        if (trimmed !== drawing.style?.text) {
            onUpdateStyle(drawing.id, { ...drawing.style, text: trimmed });
        }
    };

    return (
        <div
            role="toolbar"
            aria-label={`${getToolLabel(drawing.tool_type)} options`}
            className="glass-overlay absolute bottom-3 left-1/2 z-20 flex max-w-[calc(100%-16px)] -translate-x-1/2 flex-wrap items-center gap-2 rounded-xl border border-white/[0.12] px-2.5 py-1.5 shadow-(--shadow-elevated)"
        >
            <span className="hidden text-[11px] font-medium text-fg-secondary sm:inline">
                {getToolLabel(drawing.tool_type)}
            </span>

            <div className="hidden h-4 w-px bg-white/[0.10] sm:block" />

            {/* Color Swatches */}
            <div className="flex items-center gap-1" role="group" aria-label="Drawing color">
                {DRAWING_COLOR_PALETTE.map((hex) => {
                    const selected = activeColor.toLowerCase() === hex.toLowerCase();
                    return (
                        <button
                            key={hex}
                            type="button"
                            onClick={() => onUpdateStyle(drawing.id, { ...drawing.style, color: hex })}
                            title={`Color ${hex}`}
                            aria-label={`Color ${hex}`}
                            aria-pressed={selected}
                            className={[
                                'h-4 w-4 rounded-full transition-transform hover:scale-110',
                                selected ? 'ring-2 ring-white ring-offset-1 ring-offset-canvas' : 'opacity-80',
                            ].join(' ')}
                            style={{ backgroundColor: hex }}
                        />
                    );
                })}
            </div>

            {drawing.tool_type !== 'text' && (
                <>
                    <div className="h-4 w-px bg-white/[0.10]" />

                    {/* Line Width */}
                    <div className="flex items-center gap-0.5" role="group" aria-label="Line width">
                        {LINE_WIDTHS.map((w) => {
                            const selected = activeWidth === w;
                            return (
                                <button
                                    key={w}
                                    type="button"
                                    onClick={() => onUpdateStyle(drawing.id, { ...drawing.style, lineWidth: w })}
                                    title={`${w}px`}
                                    aria-label={`Line width ${w}px`}
                                    aria-pressed={selected}
                                    className={[
                                        'inline-flex h-6 w-6 items-center justify-center rounded text-[11px] font-medium transition-colors',
                                        selected
                                            ? 'bg-accent-500/25 text-accent-300 ring-1 ring-accent-500/45'
                                            : 'text-fg-secondary hover:bg-white/[0.08] hover:text-fg-primary',
                                    ].join(' ')}
                                >
                                    {w}
                                </button>
                            );
                        })}
                    </div>
                </>
            )}

            {drawing.tool_type === 'text' && (
                <>
                    <div className="h-4 w-px bg-white/[0.10]" />
                    <input
                        ref={textInputRef}
                        type="text"
                        value={textValue}
                        maxLength={80}
                        onChange={(e) => {
                            const val = e.target.value;
                            setTextValue(val);
                            onUpdateStyle(drawing.id, { ...drawing.style, text: val });
                        }}
                        onBlur={(e) => handleCommitText(e.target.value)}
                        onKeyDown={(e) => {
                            if (e.key === 'Enter') {
                                e.currentTarget.blur();
                            }
                        }}
                        placeholder="Annotation text..."
                        aria-label="Annotation text"
                        className="h-6 w-36 rounded border border-white/[0.12] bg-canvas/80 px-2 text-xs text-fg-primary outline-none focus:border-accent-400"
                    />
                </>
            )}

            <div className="h-4 w-px bg-white/[0.10]" />

            {/* Lock / Unlock */}
            <button
                type="button"
                onClick={() => onToggleLock(drawing.id, !drawing.is_locked)}
                title={drawing.is_locked ? 'Unlock drawing' : 'Lock drawing'}
                aria-label={drawing.is_locked ? 'Unlock drawing' : 'Lock drawing'}
                aria-pressed={drawing.is_locked}
                className={[
                    'inline-flex h-6 w-6 items-center justify-center rounded transition-colors',
                    drawing.is_locked
                        ? 'bg-accent-500/20 text-accent-300'
                        : 'text-fg-secondary hover:bg-white/[0.08] hover:text-fg-primary',
                ].join(' ')}
            >
                {drawing.is_locked ? <LockIcon className="h-3.5 w-3.5" /> : <UnlockIcon className="h-3.5 w-3.5" />}
            </button>

            {/* Delete */}
            <button
                type="button"
                onClick={() => onDelete(drawing.id)}
                title="Delete drawing (Del)"
                aria-label="Delete drawing"
                className="inline-flex h-6 w-6 items-center justify-center rounded text-fg-secondary transition-colors hover:bg-[rgba(244,63,94,0.16)] hover:text-danger-text"
            >
                <TrashIcon className="h-3.5 w-3.5" />
            </button>
        </div>
    );
}
