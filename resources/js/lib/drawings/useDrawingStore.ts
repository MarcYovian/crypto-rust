import { useCallback, useEffect, useRef, useState } from 'react';
import { getDefaultStyleForTool } from '@/lib/drawings/types';
import type {
    ApiSuccessEnvelope,
    ChartDrawingDto,
    DrawingPoint,
    DrawingStyle,
    DrawingToolType,
    PersistedDrawingToolType,
} from '@/types';

function getCsrfHeaders(): Record<string, string> {
    const headers: Record<string, string> = {
        Accept: 'application/json',
        'Content-Type': 'application/json',
    };

    if (typeof document === 'undefined') return headers;

    const metaToken = document.querySelector('meta[name="csrf-token"]')?.getAttribute('content');
    if (metaToken) {
        headers['X-CSRF-TOKEN'] = metaToken;
    }

    const xsrfMatch = document.cookie.match(/(?:^|;\s*)XSRF-TOKEN=([^;]+)/);
    if (xsrfMatch?.[1]) {
        headers['X-XSRF-TOKEN'] = decodeURIComponent(xsrfMatch[1]);
    }

    return headers;
}

type HistoryAction =
    | { type: 'create'; drawing: ChartDrawingDto }
    | { type: 'delete'; drawing: ChartDrawingDto }
    | { type: 'update'; before: ChartDrawingDto; after: ChartDrawingDto };

export interface CreateDrawingInput {
    tool_type: PersistedDrawingToolType;
    points: DrawingPoint[];
    style?: DrawingStyle;
    is_locked?: boolean;
    is_visible?: boolean;
}

export interface UpdateDrawingPatch {
    points?: DrawingPoint[];
    style?: DrawingStyle;
    is_locked?: boolean;
    is_visible?: boolean;
}

export interface UseDrawingStoreOptions {
    instrumentId: number | null;
    layoutId: string | null;
    onError?: (message: string) => void;
}

export function useDrawingStore({ instrumentId, layoutId, onError }: UseDrawingStoreOptions) {
    const [drawings, setDrawings] = useState<ChartDrawingDto[]>([]);
    const [activeTool, setActiveTool] = useState<DrawingToolType>('select');
    const [selectedDrawingId, setSelectedDrawingId] = useState<string | null>(null);
    const [isLockedAll, setIsLockedAll] = useState<boolean>(false);
    const [isHiddenAll, setIsHiddenAll] = useState<boolean>(false);
    const [loading, setLoading] = useState<boolean>(false);

    const [undoStack, setUndoStack] = useState<HistoryAction[]>([]);
    const [redoStack, setRedoStack] = useState<HistoryAction[]>([]);

    const drawingsRef = useRef<ChartDrawingDto[]>(drawings);
    drawingsRef.current = drawings;

    const debounceTimersRef = useRef<Map<string, number>>(new Map());
    const onErrorRef = useRef(onError);
    onErrorRef.current = onError;

    // Fetch drawings whenever instrumentId or layoutId changes
    useEffect(() => {
        if (!instrumentId) {
            setDrawings([]);
            setSelectedDrawingId(null);
            setUndoStack([]);
            setRedoStack([]);
            return;
        }

        const controller = new AbortController();
        setLoading(true);
        setSelectedDrawingId(null);
        setUndoStack([]);
        setRedoStack([]);

        const params = new URLSearchParams({ instrument_id: String(instrumentId) });
        if (layoutId) {
            params.set('layout_id', layoutId);
        }

        fetch(`/api/v1/drawings?${params.toString()}`, {
            headers: { Accept: 'application/json' },
            credentials: 'same-origin',
            signal: controller.signal,
        })
            .then(async (res) => {
                if (!res.ok) {
                    throw new Error(`Failed to load drawings (${res.status})`);
                }
                const payload = (await res.json()) as ApiSuccessEnvelope<ChartDrawingDto[]>;
                const items = Array.isArray(payload.data) ? payload.data : [];
                setDrawings(items);
            })
            .catch((err) => {
                if (err instanceof DOMException && err.name === 'AbortError') return;
                onErrorRef.current?.(err instanceof Error ? err.message : 'Unable to load drawings.');
            })
            .finally(() => {
                setLoading(false);
            });

        return () => {
            controller.abort();
        };
    }, [instrumentId, layoutId]);

    // Clean up pending debounce timers on unmount
    useEffect(() => {
        const timers = debounceTimersRef.current;
        return () => {
            for (const timer of timers.values()) {
                window.clearTimeout(timer);
            }
            timers.clear();
        };
    }, []);

    const persistUpdate = useCallback(async (id: string, patch: UpdateDrawingPatch) => {
        try {
            const res = await fetch(`/api/v1/drawings/${id}`, {
                method: 'PUT',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
                body: JSON.stringify(patch),
            });
            if (!res.ok) {
                throw new Error(`Failed to update drawing (${res.status})`);
            }
            const payload = (await res.json()) as ApiSuccessEnvelope<ChartDrawingDto>;
            if (payload.data) {
                setDrawings((prev) => prev.map((d) => (d.id === id ? payload.data : d)));
            }
        } catch (err) {
            onErrorRef.current?.(err instanceof Error ? err.message : 'Unable to update drawing.');
        }
    }, []);

    const createDrawing = useCallback(
        async (input: CreateDrawingInput): Promise<ChartDrawingDto | null> => {
            if (!instrumentId) return null;
            const style = input.style ?? getDefaultStyleForTool(input.tool_type);

            try {
                const res = await fetch('/api/v1/drawings', {
                    method: 'POST',
                    headers: getCsrfHeaders(),
                    credentials: 'same-origin',
                    body: JSON.stringify({
                        instrument_id: instrumentId,
                        layout_id: layoutId ?? null,
                        tool_type: input.tool_type,
                        points: input.points,
                        style,
                        is_locked: input.is_locked ?? false,
                        is_visible: input.is_visible ?? true,
                    }),
                });
                if (!res.ok) {
                    throw new Error(`Failed to save drawing (${res.status})`);
                }
                const payload = (await res.json()) as ApiSuccessEnvelope<ChartDrawingDto>;
                const created = payload.data;
                if (!created) return null;

                setDrawings((prev) => [...prev, created]);
                setSelectedDrawingId(created.id);
                setUndoStack((prev) => [...prev, { type: 'create', drawing: created }]);
                setRedoStack([]);
                return created;
            } catch (err) {
                onErrorRef.current?.(err instanceof Error ? err.message : 'Unable to save drawing.');
                return null;
            }
        },
        [instrumentId, layoutId],
    );

    const updateDrawing = useCallback(
        (
            id: string,
            patch: UpdateDrawingPatch,
            options?: { immediate?: boolean; pushUndo?: boolean; prevSnapshot?: ChartDrawingDto },
        ) => {
            const existing = options?.prevSnapshot ?? drawingsRef.current.find((d) => d.id === id);
            if (!existing) return;

            const optimistic: ChartDrawingDto = {
                ...existing,
                points: patch.points ?? existing.points,
                style: patch.style ? { ...existing.style, ...patch.style } : existing.style,
                is_locked: patch.is_locked ?? existing.is_locked,
                is_visible: patch.is_visible ?? existing.is_visible,
            };

            setDrawings((prev) => prev.map((d) => (d.id === id ? optimistic : d)));

            if (options?.pushUndo) {
                setUndoStack((prev) => [...prev, { type: 'update', before: existing, after: optimistic }]);
                setRedoStack([]);
            }

            const existingTimer = debounceTimersRef.current.get(id);
            if (existingTimer) {
                window.clearTimeout(existingTimer);
                debounceTimersRef.current.delete(id);
            }

            const apiPatch: UpdateDrawingPatch = {
                ...(patch.points !== undefined ? { points: optimistic.points } : {}),
                ...(patch.style !== undefined ? { style: optimistic.style } : {}),
                ...(patch.is_locked !== undefined ? { is_locked: optimistic.is_locked } : {}),
                ...(patch.is_visible !== undefined ? { is_visible: optimistic.is_visible } : {}),
            };

            if (options?.immediate) {
                void persistUpdate(id, apiPatch);
            } else {
                const timer = window.setTimeout(() => {
                    debounceTimersRef.current.delete(id);
                    void persistUpdate(id, apiPatch);
                }, 250);
                debounceTimersRef.current.set(id, timer);
            }
        },
        [persistUpdate],
    );

    const deleteDrawing = useCallback(async (id: string) => {
        const target = drawingsRef.current.find((d) => d.id === id);
        if (!target) return;

        const existingTimer = debounceTimersRef.current.get(id);
        if (existingTimer) {
            window.clearTimeout(existingTimer);
            debounceTimersRef.current.delete(id);
        }

        setDrawings((prev) => prev.filter((d) => d.id !== id));
        setSelectedDrawingId((prev) => (prev === id ? null : prev));
        setUndoStack((prev) => [...prev, { type: 'delete', drawing: target }]);
        setRedoStack([]);

        try {
            const res = await fetch(`/api/v1/drawings/${id}`, {
                method: 'DELETE',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
            });
            if (!res.ok) {
                throw new Error(`Failed to delete drawing (${res.status})`);
            }
        } catch (err) {
            setDrawings((prev) => [...prev, target]);
            onErrorRef.current?.(err instanceof Error ? err.message : 'Unable to delete drawing.');
        }
    }, []);

    const clearAllDrawings = useCallback(async () => {
        if (!instrumentId) return;

        const prevDrawings = drawingsRef.current;
        if (prevDrawings.length === 0) return;

        setDrawings([]);
        setSelectedDrawingId(null);
        setUndoStack([]);
        setRedoStack([]);

        const params = new URLSearchParams({ instrument_id: String(instrumentId) });
        if (layoutId) {
            params.set('layout_id', layoutId);
        }

        try {
            const res = await fetch(`/api/v1/drawings?${params.toString()}`, {
                method: 'DELETE',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
            });
            if (!res.ok) {
                throw new Error(`Failed to clear drawings (${res.status})`);
            }
        } catch (err) {
            setDrawings(prevDrawings);
            onErrorRef.current?.(err instanceof Error ? err.message : 'Unable to clear drawings.');
        }
    }, [instrumentId, layoutId]);

    const undo = useCallback(async () => {
        const action = undoStack[undoStack.length - 1];
        if (!action) return;

        setUndoStack((prev) => prev.slice(0, -1));
        setRedoStack((prev) => [...prev, action]);

        if (action.type === 'create') {
            setDrawings((prev) => prev.filter((d) => d.id !== action.drawing.id));
            setSelectedDrawingId((prev) => (prev === action.drawing.id ? null : prev));
            await fetch(`/api/v1/drawings/${action.drawing.id}`, {
                method: 'DELETE',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
            }).catch(() => undefined);
        } else if (action.type === 'delete') {
            const res = await fetch('/api/v1/drawings', {
                method: 'POST',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
                body: JSON.stringify({
                    instrument_id: action.drawing.instrument_id,
                    layout_id: action.drawing.layout_id,
                    tool_type: action.drawing.tool_type,
                    points: action.drawing.points,
                    style: action.drawing.style,
                    is_locked: action.drawing.is_locked,
                    is_visible: action.drawing.is_visible,
                }),
            });
            if (res.ok) {
                const payload = (await res.json()) as ApiSuccessEnvelope<ChartDrawingDto>;
                if (payload.data) {
                    const restored = payload.data;
                    // Update history references if ID changed on re-create
                    action.drawing = restored;
                    setDrawings((prev) => [...prev, restored]);
                    setSelectedDrawingId(restored.id);
                }
            }
        } else if (action.type === 'update') {
            setDrawings((prev) => prev.map((d) => (d.id === action.before.id ? action.before : d)));
            await persistUpdate(action.before.id, {
                points: action.before.points,
                style: action.before.style,
                is_locked: action.before.is_locked,
                is_visible: action.before.is_visible,
            });
        }
    }, [undoStack, persistUpdate]);

    const redo = useCallback(async () => {
        const action = redoStack[redoStack.length - 1];
        if (!action) return;

        setRedoStack((prev) => prev.slice(0, -1));
        setUndoStack((prev) => [...prev, action]);

        if (action.type === 'create') {
            const res = await fetch('/api/v1/drawings', {
                method: 'POST',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
                body: JSON.stringify({
                    instrument_id: action.drawing.instrument_id,
                    layout_id: action.drawing.layout_id,
                    tool_type: action.drawing.tool_type,
                    points: action.drawing.points,
                    style: action.drawing.style,
                    is_locked: action.drawing.is_locked,
                    is_visible: action.drawing.is_visible,
                }),
            });
            if (res.ok) {
                const payload = (await res.json()) as ApiSuccessEnvelope<ChartDrawingDto>;
                if (payload.data) {
                    action.drawing = payload.data;
                    setDrawings((prev) => [...prev, payload.data]);
                    setSelectedDrawingId(payload.data.id);
                }
            }
        } else if (action.type === 'delete') {
            setDrawings((prev) => prev.filter((d) => d.id !== action.drawing.id));
            setSelectedDrawingId((prev) => (prev === action.drawing.id ? null : prev));
            await fetch(`/api/v1/drawings/${action.drawing.id}`, {
                method: 'DELETE',
                headers: getCsrfHeaders(),
                credentials: 'same-origin',
            }).catch(() => undefined);
        } else if (action.type === 'update') {
            setDrawings((prev) => prev.map((d) => (d.id === action.after.id ? action.after : d)));
            await persistUpdate(action.after.id, {
                points: action.after.points,
                style: action.after.style,
                is_locked: action.after.is_locked,
                is_visible: action.after.is_visible,
            });
        }
    }, [redoStack, persistUpdate]);

    const selectedDrawing = drawings.find((d) => d.id === selectedDrawingId) ?? null;

    return {
        drawings,
        activeTool,
        setActiveTool,
        selectedDrawingId,
        setSelectedDrawingId,
        selectedDrawing,
        isLockedAll,
        setIsLockedAll,
        isHiddenAll,
        setIsHiddenAll,
        loading,
        canUndo: undoStack.length > 0,
        canRedo: redoStack.length > 0,
        createDrawing,
        updateDrawing,
        deleteDrawing,
        clearAllDrawings,
        undo,
        redo,
    };
}
