import { useEffect, useRef, useState } from 'react';
import { INDICATOR_REGISTRY, computeIndicatorOutputs, normalizeIndicatorPaneIndices } from './registry';
import type { CandleData, ComputedIndicatorOutput, LayoutIndicatorItem } from './types';
import type { IndicatorWorkerRequest, IndicatorWorkerResponse } from './worker';

const WORKER_THRESHOLD = 5000;

export function useIndicatorEngine(
    candles: CandleData[],
    indicators: LayoutIndicatorItem[],
    liveTick: CandleData | null = null,
): ComputedIndicatorOutput[] {
    const [outputs, setOutputs] = useState<ComputedIndicatorOutput[]>(() =>
        candles.length <= WORKER_THRESHOLD ? computeIndicatorOutputs(candles, indicators) : [],
    );

    const workerRef = useRef<Worker | null>(null);
    const requestIdRef = useRef(0);
    const workingCandlesRef = useRef<CandleData[]>([...candles]);
    const indicatorsRef = useRef<LayoutIndicatorItem[]>(indicators);
    const outputsRef = useRef<ComputedIndicatorOutput[]>(outputs);
    indicatorsRef.current = indicators;
    outputsRef.current = outputs;

    useEffect(() => {
        return () => {
            if (workerRef.current) {
                workerRef.current.terminate();
                workerRef.current = null;
            }
        };
    }, []);

    // Full calculation when dataset or indicator definitions change
    useEffect(() => {
        workingCandlesRef.current = [...candles];

        if (candles.length === 0 || indicators.length === 0) {
            setOutputs([]);
            return;
        }

        if (candles.length <= WORKER_THRESHOLD || typeof Worker === 'undefined') {
            setOutputs(computeIndicatorOutputs(candles, indicators));
            return;
        }

        if (!workerRef.current) {
            workerRef.current = new Worker(new URL('./worker.ts', import.meta.url), {
                type: 'module',
            });
        }

        const nextRequestId = requestIdRef.current + 1;
        requestIdRef.current = nextRequestId;
        const worker = workerRef.current;

        const handleMessage = (event: MessageEvent<IndicatorWorkerResponse>) => {
            if (event.data.requestId === requestIdRef.current) {
                setOutputs(event.data.outputs);
            }
        };

        worker.onmessage = handleMessage;
        const payload: IndicatorWorkerRequest = {
            requestId: nextRequestId,
            candles,
            indicators,
        };
        worker.postMessage(payload);
    }, [candles, indicators]);

    // Incremental tail update on live WebSocket tick (zero O(n) candle array cloning)
    useEffect(() => {
        if (!liveTick) return;

        const working = workingCandlesRef.current;
        if (working.length === 0) {
            working.push(liveTick);
        } else {
            const last = working[working.length - 1];
            if (liveTick.time < last.time) {
                return;
            }
            if (liveTick.time === last.time) {
                working[working.length - 1] = liveTick;
            } else {
                working.push(liveTick);
            }
        }

        const activeIndicators = indicatorsRef.current;
        if (activeIndicators.length === 0) return;

        const currentOutputs = outputsRef.current;
        if (currentOutputs.length === 0) {
            setOutputs(computeIndicatorOutputs(working, activeIndicators));
            return;
        }

        const normalized = normalizeIndicatorPaneIndices(activeIndicators);
        const byId = new Map(normalized.map((item) => [item.id, item]));
        const nextOutputs = currentOutputs.map((prevOut) => {
            const item = byId.get(prevOut.indicatorId);
            if (!item) return prevOut;
            const def = INDICATOR_REGISTRY[item.indicator_type];
            if (!def) return prevOut;
            return {
                ...prevOut,
                paneIndex: item.pane_index,
                series: def.updateLastPoint(working, prevOut.series, item.params, item.style),
            };
        });
        setOutputs(nextOutputs);
    }, [liveTick]);

    return outputs;
}
