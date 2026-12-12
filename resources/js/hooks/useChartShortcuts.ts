import { useEffect } from 'react';
import type { DrawingToolType } from '@/types';

interface UseChartShortcutsOptions {
    isModalOpen: boolean;
    activeTool: DrawingToolType;
    selectedDrawingId: string | null;
    replayPickMode: boolean;
    onOpenSymbolSearch: () => void;
    onOpenAlertModal: () => void;
    onSelectTool: (tool: DrawingToolType) => void;
    onClearSelection: () => void;
    onUndo: () => void;
    onRedo: () => void;
    onDeleteSelected: (id: string) => void;
    onCancelReplayPick: () => void;
    onCloseModals: () => void;
}

function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return (
        target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.tagName === 'SELECT' ||
        target.isContentEditable
    );
}

export function useChartShortcuts({
    isModalOpen,
    activeTool,
    selectedDrawingId,
    replayPickMode,
    onOpenSymbolSearch,
    onOpenAlertModal,
    onSelectTool,
    onClearSelection,
    onUndo,
    onRedo,
    onDeleteSelected,
    onCancelReplayPick,
    onCloseModals,
}: UseChartShortcutsOptions): void {
    useEffect(() => {
        const handleKeyDown = (event: KeyboardEvent) => {
            if (isEditableTarget(event.target)) return;

            if (event.key === 'Escape') {
                if (isModalOpen) {
                    event.preventDefault();
                    onCloseModals();
                    return;
                }
                if (replayPickMode) {
                    event.preventDefault();
                    onCancelReplayPick();
                    return;
                }
                if (activeTool !== 'select' || selectedDrawingId) {
                    onSelectTool('select');
                    onClearSelection();
                }
                return;
            }

            if (isModalOpen) return;

            if (event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey) {
                event.preventDefault();
                onOpenSymbolSearch();
                return;
            }

            const keyLower = event.key.toLowerCase();

            if (event.altKey && !event.ctrlKey && !event.metaKey) {
                if (keyLower === 'h') {
                    event.preventDefault();
                    onSelectTool('hline');
                    return;
                }
                if (keyLower === 't') {
                    event.preventDefault();
                    onSelectTool('trendline');
                    return;
                }
                if (keyLower === 'f') {
                    event.preventDefault();
                    onSelectTool('fib_retracement');
                    return;
                }
                if (keyLower === 'a') {
                    event.preventDefault();
                    onOpenAlertModal();
                    return;
                }
            }

            if (event.key === 'Delete' || event.key === 'Backspace') {
                if (selectedDrawingId) {
                    event.preventDefault();
                    onDeleteSelected(selectedDrawingId);
                }
                return;
            }

            const isMod = event.ctrlKey || event.metaKey;
            if (!isMod) return;

            if (keyLower === 'z' && !event.shiftKey) {
                event.preventDefault();
                onUndo();
            } else if ((keyLower === 'z' && event.shiftKey) || (event.ctrlKey && keyLower === 'y')) {
                event.preventDefault();
                onRedo();
            }
        };

        window.addEventListener('keydown', handleKeyDown);
        return () => window.removeEventListener('keydown', handleKeyDown);
    }, [
        isModalOpen,
        activeTool,
        selectedDrawingId,
        replayPickMode,
        onOpenSymbolSearch,
        onOpenAlertModal,
        onSelectTool,
        onClearSelection,
        onUndo,
        onRedo,
        onDeleteSelected,
        onCancelReplayPick,
        onCloseModals,
    ]);
}
