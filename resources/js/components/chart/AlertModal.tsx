import { useEffect, useRef, useState } from 'react';
import { BellIcon, CloseIcon, SendIcon } from '@/components/Icons';
import type { AlertCondition, InstrumentDto, PriceAlertDto } from '@/types';

export interface AlertFormPayload {
    instrument_id: number;
    condition: AlertCondition;
    target_price: string;
    message?: string;
    is_repeating: boolean;
    notify_telegram: boolean;
}

interface AlertModalProps {
    open: boolean;
    instrument: InstrumentDto | null;
    defaultPrice?: number | null;
    editingAlert?: PriceAlertDto | null;
    onClose: () => void;
    onSubmit: (payload: AlertFormPayload, editingId?: string) => Promise<void>;
}

const CONDITION_OPTIONS: { value: AlertCondition; label: string; hint: string }[] = [
    { value: 'crossing', label: 'Crossing', hint: 'Triggers when price crosses target in either direction' },
    { value: 'crossing_up', label: 'Crossing Up', hint: 'Triggers when price rises above target' },
    { value: 'crossing_down', label: 'Crossing Down', hint: 'Triggers when price drops below target' },
];

export default function AlertModal({
    open,
    instrument,
    defaultPrice,
    editingAlert = null,
    onClose,
    onSubmit,
}: AlertModalProps) {
    const [condition, setCondition] = useState<AlertCondition>('crossing');
    const [targetPrice, setTargetPrice] = useState<string>('');
    const [message, setMessage] = useState<string>('');
    const [isRepeating, setIsRepeating] = useState<boolean>(false);
    const [notifyTelegram, setNotifyTelegram] = useState<boolean>(true);
    const [submitting, setSubmitting] = useState<boolean>(false);
    const [error, setError] = useState<string | null>(null);
    const initializedKeyRef = useRef<string | null>(null);

    useEffect(() => {
        if (!open) {
            initializedKeyRef.current = null;
            return;
        }

        const initKey = `${editingAlert?.id ?? 'new'}:${instrument?.id ?? 'none'}`;
        if (initializedKeyRef.current === initKey) {
            return;
        }
        initializedKeyRef.current = initKey;

        setError(null);

        if (editingAlert) {
            setCondition(editingAlert.condition);
            setTargetPrice(String(editingAlert.target_price));
            setMessage(editingAlert.message ?? '');
            setIsRepeating(editingAlert.is_repeating);
            setNotifyTelegram(editingAlert.notify_telegram);
        } else {
            setCondition('crossing');
            const scale = instrument ? Math.max(0, Math.min(8, instrument.price_scale)) : 2;
            const formatted =
                defaultPrice !== null && defaultPrice !== undefined && Number.isFinite(defaultPrice)
                    ? defaultPrice.toFixed(scale)
                    : '';
            setTargetPrice(formatted);
            setMessage('');
            setIsRepeating(false);
            setNotifyTelegram(true);
        }
    }, [open, editingAlert, defaultPrice, instrument]);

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

    if (!open || !instrument) return null;

    const handleSubmit = async (e: React.FormEvent) => {
        e.preventDefault();
        const trimmedPrice = targetPrice.trim();
        const parsed = Number(trimmedPrice);
        if (!trimmedPrice || !Number.isFinite(parsed) || parsed <= 0) {
            setError('Enter a valid positive target price.');
            return;
        }

        setSubmitting(true);
        setError(null);
        try {
            await onSubmit(
                {
                    instrument_id: editingAlert ? editingAlert.instrument_id : instrument.id,
                    condition,
                    target_price: trimmedPrice,
                    message: message.trim() || undefined,
                    is_repeating: isRepeating,
                    notify_telegram: notifyTelegram,
                },
                editingAlert?.id,
            );
            onClose();
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Unable to save alert.');
        } finally {
            setSubmitting(false);
        }
    };

    return (
        <div
            className="fixed inset-0 z-50 flex items-center justify-center p-4"
            role="dialog"
            aria-modal="true"
            aria-labelledby="alert-modal-title"
        >
            <div
                className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                onClick={onClose}
                aria-hidden="true"
            />

            <div className="glass-overlay relative z-10 w-full max-w-md overflow-hidden rounded-[20px]">
                <div className="flex items-center justify-between border-b border-[rgba(255,255,255,0.08)] px-5 py-4">
                    <div className="flex items-center gap-2.5">
                        <span className="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-accent-500/15 text-accent-300 ring-1 ring-accent-400/25">
                            <BellIcon className="h-4 w-4" />
                        </span>
                        <div>
                            <h2 id="alert-modal-title" className="text-base font-semibold text-fg-primary">
                                {editingAlert ? 'Edit Price Alert' : 'Create Price Alert'}
                            </h2>
                            <p className="text-xs text-fg-muted">
                                {instrument.ticker} · {instrument.exchange_code}
                            </p>
                        </div>
                    </div>
                    <button
                        type="button"
                        onClick={onClose}
                        aria-label="Close alert modal"
                        className="inline-flex h-8 w-8 items-center justify-center rounded-[10px] border border-[rgba(255,255,255,0.08)] bg-white/[0.04] text-fg-secondary transition-colors hover:bg-white/[0.08] hover:text-fg-primary"
                    >
                        <CloseIcon className="h-4 w-4" />
                    </button>
                </div>

                <form onSubmit={(e) => void handleSubmit(e)} className="space-y-4 p-5">
                    {error && (
                        <div className="rounded-lg border border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.10)] px-3 py-2 text-xs text-danger-text">
                            {error}
                        </div>
                    )}

                    {/* Condition */}
                    <div>
                        <label className="mb-1.5 block text-xs font-medium text-fg-secondary">Condition</label>
                        <div className="grid grid-cols-3 gap-1.5">
                            {CONDITION_OPTIONS.map((opt) => {
                                const active = condition === opt.value;
                                return (
                                    <button
                                        key={opt.value}
                                        type="button"
                                        onClick={() => setCondition(opt.value)}
                                        aria-pressed={active}
                                        className={[
                                            'rounded-lg border px-2.5 py-2 text-xs font-semibold transition-colors',
                                            active
                                                ? 'border-accent-400/50 bg-accent-500/20 text-accent-200'
                                                : 'border-white/[0.08] bg-surface-alt text-fg-secondary hover:border-white/[0.14] hover:text-fg-primary',
                                        ].join(' ')}
                                    >
                                        {opt.label}
                                    </button>
                                );
                            })}
                        </div>
                        <p className="mt-1 text-[11px] text-fg-muted">
                            {CONDITION_OPTIONS.find((o) => o.value === condition)?.hint}
                        </p>
                    </div>

                    {/* Target Price */}
                    <div>
                        <label
                            htmlFor="alert-target-price"
                            className="mb-1.5 block text-xs font-medium text-fg-secondary"
                        >
                            Target Price ({instrument.quote_currency})
                        </label>
                        <input
                            id="alert-target-price"
                            type="number"
                            step="any"
                            min="0"
                            required
                            value={targetPrice}
                            onChange={(e) => setTargetPrice(e.target.value)}
                            placeholder="0.00"
                            className="tabular-metric h-10 w-full rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-input px-3 text-sm font-medium text-fg-primary placeholder:text-fg-muted focus:border-accent-400 focus:outline-none"
                        />
                    </div>

                    {/* Message */}
                    <div>
                        <label htmlFor="alert-message" className="mb-1.5 block text-xs font-medium text-fg-secondary">
                            Message (Optional)
                        </label>
                        <input
                            id="alert-message"
                            type="text"
                            maxLength={200}
                            value={message}
                            onChange={(e) => setMessage(e.target.value)}
                            placeholder={`${instrument.ticker} hit target price`}
                            className="h-10 w-full rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-input px-3 text-sm text-fg-primary placeholder:text-fg-muted focus:border-accent-400 focus:outline-none"
                        />
                    </div>

                    {/* Toggles */}
                    <div className="space-y-2 rounded-xl border border-white/[0.07] bg-surface/70 p-3">
                        <button
                            type="button"
                            onClick={() => setIsRepeating((prev) => !prev)}
                            aria-pressed={isRepeating}
                            className="flex w-full items-center justify-between text-left"
                        >
                            <div>
                                <p className="text-xs font-medium text-fg-primary">Repeating Alert</p>
                                <p className="text-[11px] text-fg-muted">Keep alert active after triggering</p>
                            </div>
                            <span
                                className={[
                                    'h-5 w-9 shrink-0 rounded-full p-0.5 transition-colors',
                                    isRepeating ? 'bg-accent-600' : 'bg-white/[0.12]',
                                ].join(' ')}
                            >
                                <span
                                    className={[
                                        'block h-4 w-4 rounded-full bg-white transition-transform',
                                        isRepeating ? 'translate-x-4' : 'translate-x-0',
                                    ].join(' ')}
                                />
                            </span>
                        </button>

                        <div className="border-t border-white/[0.06]" />

                        <button
                            type="button"
                            onClick={() => setNotifyTelegram((prev) => !prev)}
                            aria-pressed={notifyTelegram}
                            className="flex w-full items-center justify-between text-left"
                        >
                            <div className="flex items-center gap-2">
                                <SendIcon className="h-3.5 w-3.5 text-sky-400" />
                                <div>
                                    <p className="text-xs font-medium text-fg-primary">Notify via Telegram</p>
                                    <p className="text-[11px] text-fg-muted">Send instant push alert to linked bot</p>
                                </div>
                            </div>
                            <span
                                className={[
                                    'h-5 w-9 shrink-0 rounded-full p-0.5 transition-colors',
                                    notifyTelegram ? 'bg-accent-600' : 'bg-white/[0.12]',
                                ].join(' ')}
                            >
                                <span
                                    className={[
                                        'block h-4 w-4 rounded-full bg-white transition-transform',
                                        notifyTelegram ? 'translate-x-4' : 'translate-x-0',
                                    ].join(' ')}
                                />
                            </span>
                        </button>
                    </div>

                    <div className="flex items-center justify-end gap-2 pt-1">
                        <button
                            type="button"
                            onClick={onClose}
                            className="h-9 rounded-lg border border-white/[0.08] bg-surface-alt px-4 text-xs font-medium text-fg-secondary transition-colors hover:bg-elevated hover:text-fg-primary"
                        >
                            Cancel
                        </button>
                        <button
                            type="submit"
                            disabled={submitting}
                            className="btn-nebula-primary h-9 rounded-lg px-4 text-xs font-semibold disabled:cursor-not-allowed disabled:opacity-50"
                        >
                            {submitting ? 'Saving...' : editingAlert ? 'Update Alert' : 'Create Alert'}
                        </button>
                    </div>
                </form>
            </div>
        </div>
    );
}
