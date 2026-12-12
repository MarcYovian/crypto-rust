import { computeIndicatorOutputs } from './registry';
import type { CandleData, ComputedIndicatorOutput, LayoutIndicatorItem } from './types';

export interface IndicatorWorkerRequest {
    requestId: number;
    candles: CandleData[];
    indicators: LayoutIndicatorItem[];
}

export interface IndicatorWorkerResponse {
    requestId: number;
    outputs: ComputedIndicatorOutput[];
}

self.onmessage = (event: MessageEvent<IndicatorWorkerRequest>) => {
    const { requestId, candles, indicators } = event.data;
    const outputs = computeIndicatorOutputs(candles, indicators);
    const response: IndicatorWorkerResponse = { requestId, outputs };
    self.postMessage(response);
};
