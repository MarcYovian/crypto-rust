import { useMemo, useState } from 'react';
import { BellIcon, PauseIcon, PencilIcon, PlayIcon, PlusIcon, SendIcon, TrashIcon } from '@/components/Icons';
import type { AlertCondition, InstrumentDto, PriceAlertDto } from '@/types';

interface AlertsPanelProps {
    alerts: PriceAlertDto[];
    instruments: InstrumentDto[];
    selectedInstrumentId: number | null;
    loading?: boolean;
    onCreateAlert: () => void;
    onEditAlert: (alert: PriceAlertDto) => void;
    onToggleAlert: (alert: PriceAlertDto) => Promise<void>;
    onDeleteAlert: (id: string) => Promise<void>;
}

type AlertFilter = 'all' | 'active' | 'triggered';

function formatConditionLabel(condition: AlertCondition): string {
    switch (condition) {
        case 'crossing_up':
            return 'Cross Up';
        case 'crossing_down':
            return 'Cross Down';
        case 'crossing':
        default:
            return 'Crossing';
    }
}

function getConditionBadgeClass(condition: AlertCondition): string {
    switch (condition) {
        case 'crossing_up':
            return 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.10)] text-success-text';
        case 'crossing_down':
            return 'border-[rgba(244,63,94,0.28)] bg-[rgba(244,63,94,0.10)] text-danger-text';
        case 'crossing':
        default:
            return 'border-accent-400/30 bg-accent-500/15 text-accent-200';
    }
}

export default function AlertsPanel({
    alerts,
    instruments,
    selectedInstrumentId,
    loading = false,
    onCreateAlert,
    onEditAlert,
    onToggleAlert,
    onDeleteAlert,
}: AlertsPanelProps) {
    const [filter, setFilter] = useState<AlertFilter>('all');
    const [busyId, setBusyId] = useState<string | null>(null);

    const instrumentById = useMemo(() => {
        const map = new Map<number, InstrumentDto>();
        for (const inst of instruments) {
            map.set(inst.id, inst);
        }
        return map;
    }, [instruments]);

    const filteredAlerts = useMemo(() => {
        if (filter === 'active') {
            return alerts.filter((a) => a.is_active);
        }
        if (filter === 'triggered') {
            return alerts.filter((a) => !a.is_active || a.triggered_at !== null);
        }
        return alerts;
    }, [alerts, filter]);

    const activeCount = useMemo(() => alerts.filter((a) => a.is_active).length, [alerts]);

    const handleToggle = async (alert: PriceAlertDto) => {
        setBusyId(alert.id);
        try {
            await onToggleAlert(alert);
        } finally {
            setBusyId(null);
        }
    };

    const handleDelete = async (id: string) => {
        setBusyId(id);
        try {
            await onDeleteAlert(id);
        } finally {
            setBusyId(null);
        }
    };

    return (
        <div className="flex min-h-0 flex-1 flex-col">
            {/* Header */}
            <div className="flex items-center justify-between gap-2 border-b border-white/[0.06] px-3 py-2.5">
                <div className="flex items-center gap-2">
                    <BellIcon className="h-3.5 w-3.5 text-accent-300" />
                    <span className="text-xs font-semibold text-fg-primary">Price Alerts</span>
                    <span className="tabular-metric rounded-full bg-white/[0.06] px-1.5 py-0.2 text-[10px] font-semibold text-fg-secondary">
                        {activeCount}
                    </span>
                </div>
                <button
                    type="button"
                    onClick={onCreateAlert}
                    disabled={!selectedInstrumentId}
                    className="btn-nebula-primary inline-flex h-7 items-center gap-1 rounded-lg px-2.5 text-[11px] font-semibold disabled:cursor-not-allowed disabled:opacity-40"
                >
                    <PlusIcon className="h-3 w-3" />
                    <span>Create Alert</span>
                </button>
            </div>

            {/* Filter Pills */}
            <div className="flex items-center gap-1 border-b border-white/[0.06] px-3 py-2">
                {(['all', 'active', 'triggered'] as AlertFilter[]).map((key) => {
                    const active = filter === key;
                    return (
                        <button
                            key={key}
                            type="button"
                            onClick={() => setFilter(key)}
                            className={[
                                'rounded-md px-2.5 py-1 text-[11px] font-semibold capitalize transition-colors',
                                active
                                    ? 'bg-accent-500/20 text-accent-200 ring-1 ring-accent-400/35'
                                    : 'text-fg-secondary hover:bg-white/[0.05] hover:text-fg-primary',
                            ].join(' ')}
                        >
                            {key}
                        </button>
                    );
                })}
            </div>

            {/* List */}
            <div className="min-h-0 flex-1 overflow-y-auto p-2.5">
                {loading ? (
                    <div className="space-y-2">
                        {[0, 1, 2].map((idx) => (
                            <div
                                key={idx}
                                className="h-16 animate-pulse rounded-xl border border-white/[0.05] bg-white/[0.03]"
                            />
                        ))}
                    </div>
                ) : filteredAlerts.length === 0 ? (
                    <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-white/[0.08] bg-surface-alt/40 px-4 py-8 text-center">
                        <BellIcon className="mb-2 h-5 w-5 text-fg-muted" />
                        <p className="text-xs font-medium text-fg-secondary">
                            {filter === 'all' ? 'No price alerts yet' : `No ${filter} alerts`}
                        </p>
                        <p className="mt-1 text-[11px] text-fg-muted">
                            Create an alert to get notified via WebSocket & Telegram.
                        </p>
                    </div>
                ) : (
                    <ul className="space-y-2">
                        {filteredAlerts.map((alert) => {
                            const inst = instrumentById.get(alert.instrument_id);
                            const ticker = alert.ticker ?? inst?.ticker ?? `#${alert.instrument_id}`;
                            const isBusy = busyId === alert.id;
                            const isSelectedSymbol = selectedInstrumentId === alert.instrument_id;

                            return (
                                <li
                                    key={alert.id}
                                    className={[
                                        'rounded-xl border p-2.5 transition-colors',
                                        isSelectedSymbol
                                            ? 'border-white/[0.10] bg-surface-alt/90'
                                            : 'border-white/[0.06] bg-surface-alt/50',
                                        !alert.is_active ? 'opacity-70' : '',
                                    ].join(' ')}
                                >
                                    <div className="flex items-start justify-between gap-2">
                                        <div className="min-w-0">
                                            <div className="flex flex-wrap items-center gap-1.5">
                                                <span className="text-xs font-semibold text-fg-primary">{ticker}</span>
                                                <span
                                                    className={[
                                                        'rounded border px-1.5 py-0.2 text-[10px] font-semibold',
                                                        getConditionBadgeClass(alert.condition),
                                                    ].join(' ')}
                                                >
                                                    {formatConditionLabel(alert.condition)}
                                                </span>
                                                {alert.notify_telegram && (
                                                    <span
                                                        title="Telegram Notification Enabled"
                                                        className="inline-flex items-center gap-0.5 rounded border border-sky-400/25 bg-sky-500/10 px-1 py-0.2 text-[10px] font-medium text-sky-300"
                                                    >
                                                        <SendIcon className="h-2.5 w-2.5" />
                                                        <span>TG</span>
                                                    </span>
                                                )}
                                                {alert.is_repeating && (
                                                    <span className="rounded bg-white/[0.06] px-1 py-0.2 text-[10px] text-fg-muted">
                                                        Repeat
                                                    </span>
                                                )}
                                            </div>

                                            <div className="mt-1 flex items-center gap-2">
                                                <span className="tabular-metric font-mono text-sm font-semibold text-fg-primary">
                                                    {Number(alert.target_price).toLocaleString('en-US', {
                                                        maximumFractionDigits: 8,
                                                    })}
                                                </span>
                                                <span
                                                    className={[
                                                        'rounded-full px-1.5 py-0.2 text-[10px] font-medium',
                                                        alert.is_active
                                                            ? 'bg-[rgba(34,229,139,0.12)] text-success-text'
                                                            : 'bg-white/[0.07] text-fg-muted',
                                                    ].join(' ')}
                                                >
                                                    {alert.is_active
                                                        ? 'Active'
                                                        : alert.triggered_at
                                                          ? 'Triggered'
                                                          : 'Paused'}
                                                </span>
                                            </div>

                                            {alert.message && (
                                                <p className="mt-1 truncate text-[11px] text-fg-muted">
                                                    {alert.message}
                                                </p>
                                            )}
                                        </div>

                                        <div className="flex shrink-0 items-center gap-1">
                                            <button
                                                type="button"
                                                disabled={isBusy}
                                                onClick={() => void handleToggle(alert)}
                                                aria-label={alert.is_active ? 'Pause alert' : 'Resume alert'}
                                                title={alert.is_active ? 'Pause alert' : 'Resume alert'}
                                                className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-white/[0.07] bg-white/[0.03] text-fg-secondary transition-colors hover:bg-white/[0.08] hover:text-fg-primary disabled:opacity-40"
                                            >
                                                {alert.is_active ? (
                                                    <PauseIcon className="h-3 w-3" />
                                                ) : (
                                                    <PlayIcon className="h-3 w-3" />
                                                )}
                                            </button>
                                            <button
                                                type="button"
                                                disabled={isBusy}
                                                onClick={() => onEditAlert(alert)}
                                                aria-label="Edit alert"
                                                title="Edit alert"
                                                className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-white/[0.07] bg-white/[0.03] text-fg-secondary transition-colors hover:bg-white/[0.08] hover:text-fg-primary disabled:opacity-40"
                                            >
                                                <PencilIcon className="h-3 w-3" />
                                            </button>
                                            <button
                                                type="button"
                                                disabled={isBusy}
                                                onClick={() => void handleDelete(alert.id)}
                                                aria-label="Delete alert"
                                                title="Delete alert"
                                                className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-[rgba(244,63,94,0.2)] bg-[rgba(244,63,94,0.06)] text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.16)] disabled:opacity-40"
                                            >
                                                <TrashIcon className="h-3 w-3" />
                                            </button>
                                        </div>
                                    </div>
                                </li>
                            );
                        })}
                    </ul>
                )}
            </div>
        </div>
    );
}
