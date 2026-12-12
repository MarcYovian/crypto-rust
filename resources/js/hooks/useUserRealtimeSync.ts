import { useEffect, useRef, useState } from 'react';
import { router } from '@inertiajs/react';

export type UserRealtimeEventType = 'trade_update' | 'risk_update';

interface UseUserRealtimeSyncOptions {
    only: string[];
    eventTypes?: UserRealtimeEventType[];
    throttleMs?: number;
    enabled?: boolean;
}

const DEFAULT_EVENT_TYPES: UserRealtimeEventType[] = ['trade_update', 'risk_update'];

export function useUserRealtimeSync({
    only,
    eventTypes = DEFAULT_EVENT_TYPES,
    throttleMs = 1200,
    enabled = true,
}: UseUserRealtimeSyncOptions): { connected: boolean } {
    const [connected, setConnected] = useState(false);
    const onlyRef = useRef(only);
    const eventTypesRef = useRef(eventTypes);

    useEffect(() => {
        onlyRef.current = only;
    }, [only]);

    useEffect(() => {
        eventTypesRef.current = eventTypes;
    }, [eventTypes]);

    useEffect(() => {
        if (!enabled || typeof window === 'undefined') {
            return;
        }

        let unmounted = false;
        let socket: WebSocket | null = null;
        let reconnectTimer: number | null = null;
        let trailingTimer: number | null = null;
        let reconnectAttempt = 0;
        let lastReloadAt = 0;

        const triggerReload = () => {
            if (unmounted) return;
            const now = Date.now();
            const elapsed = now - lastReloadAt;

            const runReload = () => {
                if (unmounted) return;
                lastReloadAt = Date.now();
                router.reload({
                    only: onlyRef.current,
                });
            };

            if (elapsed >= throttleMs) {
                if (trailingTimer !== null) {
                    window.clearTimeout(trailingTimer);
                    trailingTimer = null;
                }
                runReload();
            } else if (trailingTimer === null) {
                trailingTimer = window.setTimeout(() => {
                    trailingTimer = null;
                    runReload();
                }, throttleMs - elapsed);
            }
        };

        const connect = () => {
            if (unmounted) return;
            const wsProtocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
            const wsUrl = `${wsProtocol}//${window.location.host}/ws`;
            socket = new WebSocket(wsUrl);

            socket.onopen = () => {
                if (unmounted) {
                    socket?.close();
                    return;
                }
                reconnectAttempt = 0;
                setConnected(true);
            };

            socket.onmessage = (event) => {
                if (typeof event.data !== 'string') return;
                try {
                    const parsed = JSON.parse(event.data) as { type?: unknown };
                    if (
                        typeof parsed.type === 'string' &&
                        eventTypesRef.current.includes(parsed.type as UserRealtimeEventType)
                    ) {
                        triggerReload();
                    }
                } catch {
                    // Ignore malformed or non-JSON frames
                }
            };

            socket.onclose = () => {
                setConnected(false);
                if (unmounted) return;
                const delay = Math.min(15000, 1000 * 2 ** reconnectAttempt);
                reconnectAttempt += 1;
                reconnectTimer = window.setTimeout(connect, delay);
            };

            socket.onerror = () => {
                socket?.close();
            };
        };

        connect();

        return () => {
            unmounted = true;
            setConnected(false);
            if (reconnectTimer !== null) {
                window.clearTimeout(reconnectTimer);
            }
            if (trailingTimer !== null) {
                window.clearTimeout(trailingTimer);
            }
            if (socket && socket.readyState <= WebSocket.OPEN) {
                socket.close();
            }
        };
    }, [enabled, throttleMs]);

    return { connected };
}
