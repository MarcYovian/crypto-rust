import type { DrawingPoint, DrawingStyle, DrawingToolType, PersistedDrawingToolType } from '@/types';

export const FIB_DEFAULT_LEVELS: readonly number[] = [0, 0.236, 0.382, 0.5, 0.618, 0.786, 1];

export const DRAWING_COLOR_PALETTE = ['#9B82FF', '#22E58B', '#F43F5E', '#FACC15', '#38BDF8', '#F4F5FA'] as const;

export interface DrawingDraft {
    toolType: PersistedDrawingToolType | 'ruler';
    points: DrawingPoint[];
    style: DrawingStyle;
}

export interface HitTestResult {
    drawingId: string;
    anchorIndex: number | null;
}

export interface DrawingCoordConverter {
    timeToX: (time: number) => number | null;
    priceToY: (price: number) => number | null;
}

export const DEFAULT_TOOL_COLORS: Record<PersistedDrawingToolType | 'ruler', string> = {
    trendline: '#9B82FF',
    ray: '#38BDF8',
    hline: '#FACC15',
    vline: '#9B82FF',
    fib_retracement: '#9B82FF',
    rectangle: '#9B82FF',
    long_position: '#22E58B',
    short_position: '#F43F5E',
    text: '#F4F5FA',
    ruler: '#9B82FF',
};

export function isSinglePointTool(tool: DrawingToolType): boolean {
    return tool === 'hline' || tool === 'vline' || tool === 'text';
}

export function getDefaultStyleForTool(tool: PersistedDrawingToolType | 'ruler'): DrawingStyle {
    const color = DEFAULT_TOOL_COLORS[tool] ?? '#9B82FF';
    switch (tool) {
        case 'fib_retracement':
            return {
                color,
                lineWidth: 1,
                lineStyle: 'solid',
                levels: [...FIB_DEFAULT_LEVELS],
            };
        case 'rectangle':
            return {
                color,
                lineWidth: 1,
                lineStyle: 'solid',
                fillOpacity: 0.14,
            };
        case 'long_position':
        case 'short_position':
            return {
                color,
                lineWidth: 1,
                lineStyle: 'solid',
                fillOpacity: 0.18,
            };
        case 'text':
            return {
                color,
                lineWidth: 1,
                text: 'Note',
            };
        case 'ruler':
            return {
                color,
                lineWidth: 1,
                lineStyle: 'dashed',
                fillOpacity: 0.14,
            };
        default:
            return {
                color,
                lineWidth: 2,
                lineStyle: 'solid',
            };
    }
}

export function getToolLabel(tool: DrawingToolType): string {
    switch (tool) {
        case 'select':
            return 'Select / Cursor';
        case 'trendline':
            return 'Trend Line';
        case 'ray':
            return 'Ray';
        case 'hline':
            return 'Horizontal Line';
        case 'vline':
            return 'Vertical Line';
        case 'fib_retracement':
            return 'Fib Retracement';
        case 'rectangle':
            return 'Rectangle / Zone';
        case 'long_position':
            return 'Long Position';
        case 'short_position':
            return 'Short Position';
        case 'text':
            return 'Text Annotation';
        case 'ruler':
            return 'Measure / Ruler';
    }
}
