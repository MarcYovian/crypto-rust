import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import {
    ActivityIcon,
    AlertCircleIcon,
    AlertTriangleIcon,
    ArrowRightIcon,
    CheckCircleIcon,
    CloseIcon,
    KeyIcon,
    PauseCircleIcon,
    PlayCircleIcon,
    PlusIcon,
    ShieldIcon,
    TrashIcon,
} from '@/components/Icons';
import AppShell from '@/layouts/AppShell';
import type {
    AccountEffectiveRiskPreview,
    AuditLogEntry,
    CircuitBreakerStatus,
    ExchangeAccountSummary,
    RiskAccountStatus,
    SharedPageProps,
    TradingProfile,
} from '@/types';

interface RiskIndexProps {
    trading_profile?: TradingProfile | null;
    exchange_accounts?: ExchangeAccountSummary[];
    risk_statuses?: RiskAccountStatus[];
    effective_risk_previews?: AccountEffectiveRiskPreview[];
    audit_logs?: AuditLogEntry[];
}

interface RiskFormData {
    risk_per_trade_pct: string;
    risk_sizing_mode: 'PERCENT' | 'STEP';
    risk_balance_step: string;
    daily_loss_limit_pct: string;
    default_leverage: number;
    max_concurrent_trades: number;
    max_fomo_deviation_pct: string;
    default_tp_allocations: string[];
    is_bot_paused: boolean;
}

function normalizeTpAllocations(raw?: string[] | number[]): string[] {
    if (!raw || raw.length === 0) return ['50', '50'];
    return raw.map((item) => String(item));
}

interface NormalizedCircuitBreakerAccount {
    exchange_account_id: string;
    exchange_code: string;
    label: string;
    is_testnet: boolean;
    api_key_masked: string | null;
    cumulative_loss_pct: string;
    daily_loss_limit_pct: string;
    current_equity: string | null;
    cumulative_realized_loss: string | null;
    circuit_breaker_status: CircuitBreakerStatus;
    circuit_breaker_until: string | null;
}

function getAuditBadgeClass(eventType: string): string {
    switch (eventType) {
        case 'CIRCUIT_BREAKER_TRIPPED':
            return 'border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.13)] text-danger-text';
        case 'CIRCUIT_BREAKER_RESET':
            return 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text';
        case 'CREDENTIAL_SHREDDED':
            return 'border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.12)] text-warning-text';
        case 'CREDENTIAL_ADDED':
            return 'border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.14)] text-accent-300';
        case 'SETTINGS_UPDATED':
            return 'border-[rgba(56,189,248,0.28)] bg-[rgba(56,189,248,0.12)] text-info-text';
        default:
            return 'border-[rgba(255,255,255,0.10)] bg-surface-alt text-fg-secondary';
    }
}

function formatAuditPayload(payload: Record<string, unknown>): string {
    if (!payload || typeof payload !== 'object') return '-';
    if (typeof payload.reason === 'string' && payload.reason.trim().length > 0) {
        return `Reason: ${payload.reason.trim()}`;
    }
    const entries = Object.entries(payload).filter(([, v]) => v !== null && v !== undefined && v !== '');
    if (entries.length === 0) return '-';
    return entries
        .slice(0, 3)
        .map(([k, v]) => {
            const formatted =
                typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean'
                    ? String(v)
                    : JSON.stringify(v);
            return `${k}: ${formatted}`;
        })
        .join(' · ');
}

export default function RiskIndex({
    trading_profile: propTradingProfile,
    exchange_accounts = [],
    risk_statuses = [],
    effective_risk_previews = [],
    audit_logs = [],
}: RiskIndexProps) {
    const { props } = usePage<SharedPageProps>();
    const profile = propTradingProfile ?? props.trading_profile ?? null;

    const [resetTarget, setResetTarget] = useState<NormalizedCircuitBreakerAccount | null>(null);
    const [resetConfirmed, setResetConfirmed] = useState(false);
    const [resetReason, setResetReason] = useState('');
    const [resetSubmitting, setResetSubmitting] = useState(false);
    const [resetError, setResetError] = useState<string | null>(null);

    const cancelResetRef = useRef<HTMLButtonElement | null>(null);
    const lastResetTriggerRef = useRef<HTMLButtonElement | null>(null);

    useEffect(() => {
        if (!resetTarget) return;

        const focusTimer = window.setTimeout(() => {
            cancelResetRef.current?.focus();
        }, 0);

        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape' && !resetSubmitting) {
                event.preventDefault();
                setResetTarget(null);
            }
        };

        window.addEventListener('keydown', handleKeyDown);
        return () => {
            window.clearTimeout(focusTimer);
            window.removeEventListener('keydown', handleKeyDown);
            lastResetTriggerRef.current?.focus();
        };
    }, [resetTarget, resetSubmitting]);

    const openResetModal = (account: NormalizedCircuitBreakerAccount, triggerEl: HTMLButtonElement) => {
        lastResetTriggerRef.current = triggerEl;
        setResetConfirmed(false);
        setResetReason('');
        setResetError(null);
        setResetTarget(account);
    };

    const handleResetSubmit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        if (!resetTarget || !resetConfirmed || resetSubmitting) return;

        setResetError(null);
        router.post(
            '/risk/circuit-breaker-resets',
            {
                exchange_account_id: resetTarget.exchange_account_id,
                confirm: resetConfirmed,
                reason: resetReason.trim() || undefined,
            },
            {
                preserveScroll: true,
                onStart: () => setResetSubmitting(true),
                onSuccess: () => {
                    setResetTarget(null);
                    setResetConfirmed(false);
                    setResetReason('');
                },
                onError: (errs) => {
                    const errMap = errs as Record<string, string | undefined>;
                    const msg =
                        errMap.confirm ??
                        errMap.exchange_account_id ??
                        errMap.reason ??
                        errMap.error ??
                        errMap.message ??
                        'Failed to reset circuit breaker.';
                    setResetError(msg);
                },
                onFinish: () => setResetSubmitting(false),
            },
        );
    };

    const accountById = new Map(exchange_accounts.map((acc) => [acc.id, acc]));
    const fallbackDailyLimit = String(profile?.daily_loss_limit_pct ?? '5.00');

    const circuitBreakerItems: NormalizedCircuitBreakerAccount[] =
        risk_statuses.length > 0
            ? risk_statuses.map((status) => {
                  const matched = accountById.get(status.exchange_account_id);
                  return {
                      exchange_account_id: status.exchange_account_id,
                      exchange_code: status.exchange_code,
                      label: status.label,
                      is_testnet: matched?.is_testnet ?? false,
                      api_key_masked: matched?.api_key_masked ?? null,
                      cumulative_loss_pct: status.cumulative_loss_pct,
                      daily_loss_limit_pct: status.daily_loss_limit_pct,
                      current_equity: status.current_equity,
                      cumulative_realized_loss: status.cumulative_realized_loss,
                      circuit_breaker_status: status.circuit_breaker_status,
                      circuit_breaker_until: status.circuit_breaker_until,
                  };
              })
            : exchange_accounts.map((account) => ({
                  exchange_account_id: account.id,
                  exchange_code: account.exchange_code,
                  label: account.label,
                  is_testnet: account.is_testnet,
                  api_key_masked: account.api_key_masked,
                  cumulative_loss_pct: '0.00',
                  daily_loss_limit_pct: fallbackDailyLimit,
                  current_equity: null,
                  cumulative_realized_loss: null,
                  circuit_breaker_status: account.circuit_breaker_status,
                  circuit_breaker_until: account.circuit_breaker_until,
              }));

    const { data, setData, put, processing, errors, recentlySuccessful } = useForm<RiskFormData>({
        risk_per_trade_pct: String(profile?.risk_per_trade_pct ?? '1.00'),
        risk_sizing_mode: profile?.risk_sizing_mode === 'STEP' ? 'STEP' : 'PERCENT',
        risk_balance_step: profile?.risk_balance_step != null ? String(profile.risk_balance_step) : '',
        daily_loss_limit_pct: String(profile?.daily_loss_limit_pct ?? '5.00'),
        default_leverage: profile?.default_leverage ?? 10,
        max_concurrent_trades: profile?.max_concurrent_trades ?? 3,
        max_fomo_deviation_pct: String(profile?.max_fomo_deviation_pct ?? '1.50'),
        default_tp_allocations: normalizeTpAllocations(profile?.default_tp_allocations),
        is_bot_paused: profile?.is_bot_paused ?? false,
    });

    const stepValue = Number(data.risk_balance_step);
    const isStepValid =
        data.risk_sizing_mode !== 'STEP' || (Number.isFinite(stepValue) && stepValue >= 1 && stepValue <= 1_000_000);

    const handleSelectRiskMode = (mode: 'PERCENT' | 'STEP') => {
        setData('risk_sizing_mode', mode);
        if (mode === 'STEP' && data.risk_balance_step.trim() === '') {
            setData('risk_balance_step', '100');
        }
    };

    const riskValue = Number(data.risk_per_trade_pct);
    const dailyLimitValue = Number(data.daily_loss_limit_pct);
    const isRiskBelowDaily =
        Number.isFinite(riskValue) &&
        Number.isFinite(dailyLimitValue) &&
        riskValue > 0 &&
        dailyLimitValue > 0 &&
        riskValue < dailyLimitValue;

    const tpNumbers = data.default_tp_allocations.map((val) => Number(val));
    const tpSum = tpNumbers.reduce((acc, num) => acc + (Number.isFinite(num) ? num : 0), 0);
    const allTpPositive = tpNumbers.length > 0 && tpNumbers.every((num) => Number.isFinite(num) && num > 0);
    const isTpSumValid = allTpPositive && Math.abs(tpSum - 100) < 0.001;

    const handleTpChange = (index: number, value: string) => {
        const next = [...data.default_tp_allocations];
        next[index] = value;
        setData('default_tp_allocations', next);
    };

    const handleAddTp = () => {
        if (data.default_tp_allocations.length >= 6) return;
        const remaining = Math.max(0, 100 - tpSum);
        setData('default_tp_allocations', [...data.default_tp_allocations, remaining > 0 ? remaining.toFixed(2) : '0']);
    };

    const handleRemoveTp = (index: number) => {
        if (data.default_tp_allocations.length <= 1) return;
        setData(
            'default_tp_allocations',
            data.default_tp_allocations.filter((_, i) => i !== index),
        );
    };

    const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        put('/risk/settings', {
            preserveScroll: true,
        });
    };

    const formErrors = errors as Record<string, string | undefined>;
    const tpError = formErrors.default_tp_allocations;

    return (
        <AppShell title="Risk & Settings">
            <Head title="Risk & Settings" />

            <div className="space-y-6">
                <form onSubmit={handleSubmit} className="grid grid-cols-1 gap-5 xl:grid-cols-12" noValidate>
                    {/* Main Risk & Trading Preferences Card */}
                    <section
                        aria-labelledby="risk-preferences-heading"
                        className="obsidian-card p-5 sm:p-6 xl:col-span-8"
                    >
                        <div className="flex flex-wrap items-start justify-between gap-4 border-b border-[rgba(255,255,255,0.06)] pb-5">
                            <div className="flex items-center gap-3.5">
                                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-accent-300 text-fg-inverse">
                                    <ShieldIcon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="risk-preferences-heading"
                                        className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        Trading Preferences &amp; Risk Settings
                                    </h2>
                                    <p className="mt-0.5 text-[13px] text-fg-secondary">
                                        Configure position sizing, daily loss circuit breakers, and take-profit splits.
                                    </p>
                                </div>
                            </div>

                            {recentlySuccessful && (
                                <span className="inline-flex h-7 items-center gap-1.5 rounded-full border border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] px-3 text-xs font-medium text-success-text">
                                    <CheckCircleIcon className="h-3.5 w-3.5" />
                                    <span>Saved</span>
                                </span>
                            )}
                        </div>

                        <div className="mt-6 space-y-6">
                            {/* Risk vs Daily Limit Pair */}
                            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                                <div>
                                    <label
                                        htmlFor="risk_per_trade_pct"
                                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                    >
                                        Risk Per Trade (%)
                                    </label>
                                    <div className="relative">
                                        <input
                                            id="risk_per_trade_pct"
                                            name="risk_per_trade_pct"
                                            type="number"
                                            step="0.01"
                                            min="0.01"
                                            max="100"
                                            required
                                            value={data.risk_per_trade_pct}
                                            onChange={(e) => setData('risk_per_trade_pct', e.target.value)}
                                            aria-invalid={Boolean(errors.risk_per_trade_pct || !isRiskBelowDaily)}
                                            className={[
                                                'tabular-metric h-11 w-full rounded-[12px] border bg-input px-3.5 pr-9 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                                                errors.risk_per_trade_pct || !isRiskBelowDaily
                                                    ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                                    : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                            ].join(' ')}
                                        />
                                        <span className="pointer-events-none absolute inset-y-0 right-3.5 flex items-center text-xs font-medium text-fg-muted">
                                            %
                                        </span>
                                    </div>
                                    {errors.risk_per_trade_pct && (
                                        <p
                                            role="alert"
                                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                        >
                                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                            <span>{errors.risk_per_trade_pct}</span>
                                        </p>
                                    )}
                                </div>

                                <div>
                                    <label
                                        htmlFor="daily_loss_limit_pct"
                                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                    >
                                        Daily Loss Limit (%)
                                    </label>
                                    <div className="relative">
                                        <input
                                            id="daily_loss_limit_pct"
                                            name="daily_loss_limit_pct"
                                            type="number"
                                            step="0.01"
                                            min="0.01"
                                            max="100"
                                            required
                                            value={data.daily_loss_limit_pct}
                                            onChange={(e) => setData('daily_loss_limit_pct', e.target.value)}
                                            aria-invalid={Boolean(errors.daily_loss_limit_pct || !isRiskBelowDaily)}
                                            className={[
                                                'tabular-metric h-11 w-full rounded-[12px] border bg-input px-3.5 pr-9 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                                                errors.daily_loss_limit_pct || !isRiskBelowDaily
                                                    ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                                    : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                            ].join(' ')}
                                        />
                                        <span className="pointer-events-none absolute inset-y-0 right-3.5 flex items-center text-xs font-medium text-fg-muted">
                                            %
                                        </span>
                                    </div>
                                    {errors.daily_loss_limit_pct && (
                                        <p
                                            role="alert"
                                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                        >
                                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                            <span>{errors.daily_loss_limit_pct}</span>
                                        </p>
                                    )}
                                </div>
                            </div>

                            {/* Live Risk < Daily Limit Validation Indicator */}
                            <div
                                aria-live="polite"
                                className={[
                                    'flex items-center justify-between gap-3 rounded-[12px] border px-3.5 py-2.5 text-xs',
                                    isRiskBelowDaily
                                        ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.08)] text-success-text'
                                        : 'border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.08)] text-danger-text',
                                ].join(' ')}
                            >
                                <div className="flex items-center gap-2">
                                    {isRiskBelowDaily ? (
                                        <CheckCircleIcon className="h-4 w-4 shrink-0" />
                                    ) : (
                                        <AlertTriangleIcon className="h-4 w-4 shrink-0" />
                                    )}
                                    <span>
                                        {isRiskBelowDaily
                                            ? 'Valid ratio: risk per trade is strictly below daily loss limit.'
                                            : 'Invalid ratio: risk per trade must be positive and strictly less than daily loss limit.'}
                                    </span>
                                </div>
                                <span className="tabular-metric shrink-0 font-semibold">
                                    {Number.isFinite(riskValue) ? riskValue.toFixed(2) : '0.00'}% &lt;{' '}
                                    {Number.isFinite(dailyLimitValue) ? dailyLimitValue.toFixed(2) : '0.00'}%
                                </span>
                            </div>

                            {/* Risk Sizing Method: PERCENT vs STEP */}
                            <div className="space-y-4 rounded-[16px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/60 p-4">
                                <div>
                                    <h3 className="text-sm font-medium text-fg-primary">Risk Sizing Method</h3>
                                    <p className="mt-0.5 text-xs text-fg-muted">
                                        Choose how position risk is calculated: live equity percentage or daily rounded
                                        balance steps.
                                    </p>
                                </div>

                                <div
                                    role="radiogroup"
                                    aria-label="Risk Sizing Method"
                                    className="grid grid-cols-1 gap-3 sm:grid-cols-2"
                                >
                                    <button
                                        type="button"
                                        role="radio"
                                        aria-checked={data.risk_sizing_mode === 'PERCENT'}
                                        onClick={() => handleSelectRiskMode('PERCENT')}
                                        className={[
                                            'flex min-h-[44px] items-start gap-3 rounded-[12px] border p-3.5 text-left transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-accent-400',
                                            data.risk_sizing_mode === 'PERCENT'
                                                ? 'border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.14)]'
                                                : 'border-[rgba(255,255,255,0.08)] bg-input/70 hover:border-[rgba(255,255,255,0.16)]',
                                        ].join(' ')}
                                    >
                                        <span
                                            aria-hidden="true"
                                            className={[
                                                'mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-full border transition-colors',
                                                data.risk_sizing_mode === 'PERCENT'
                                                    ? 'border-accent-400 bg-accent-500'
                                                    : 'border-[rgba(255,255,255,0.22)] bg-transparent',
                                            ].join(' ')}
                                        >
                                            {data.risk_sizing_mode === 'PERCENT' && (
                                                <span className="h-1.5 w-1.5 rounded-full bg-white" />
                                            )}
                                        </span>
                                        <div className="min-w-0 flex-1">
                                            <div className="flex items-center justify-between gap-2">
                                                <span className="text-[13px] font-medium text-fg-primary">
                                                    Live Balance (%)
                                                </span>
                                                <span
                                                    className={[
                                                        'shrink-0 rounded-[6px] border px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wide',
                                                        data.risk_sizing_mode === 'PERCENT'
                                                            ? 'border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.18)] text-accent-300'
                                                            : 'border-[rgba(255,255,255,0.08)] bg-surface/60 text-fg-muted',
                                                    ].join(' ')}
                                                >
                                                    Dynamic
                                                </span>
                                            </div>
                                            <p className="mt-1 text-xs leading-relaxed text-fg-muted">
                                                Calculate risk directly from real-time equity at execution.
                                            </p>
                                        </div>
                                    </button>

                                    <button
                                        type="button"
                                        role="radio"
                                        aria-checked={data.risk_sizing_mode === 'STEP'}
                                        onClick={() => handleSelectRiskMode('STEP')}
                                        className={[
                                            'flex min-h-[44px] items-start gap-3 rounded-[12px] border p-3.5 text-left transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-accent-400',
                                            data.risk_sizing_mode === 'STEP'
                                                ? 'border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.14)]'
                                                : 'border-[rgba(255,255,255,0.08)] bg-input/70 hover:border-[rgba(255,255,255,0.16)]',
                                        ].join(' ')}
                                    >
                                        <span
                                            aria-hidden="true"
                                            className={[
                                                'mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-full border transition-colors',
                                                data.risk_sizing_mode === 'STEP'
                                                    ? 'border-accent-400 bg-accent-500'
                                                    : 'border-[rgba(255,255,255,0.22)] bg-transparent',
                                            ].join(' ')}
                                        >
                                            {data.risk_sizing_mode === 'STEP' && (
                                                <span className="h-1.5 w-1.5 rounded-full bg-white" />
                                            )}
                                        </span>
                                        <div className="min-w-0 flex-1">
                                            <div className="flex items-center justify-between gap-2">
                                                <span className="text-[13px] font-medium text-fg-primary">
                                                    Daily Step (00:00 UTC)
                                                </span>
                                                <span
                                                    className={[
                                                        'shrink-0 rounded-[6px] border px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wide',
                                                        data.risk_sizing_mode === 'STEP'
                                                            ? 'border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.18)] text-accent-300'
                                                            : 'border-[rgba(255,255,255,0.08)] bg-surface/60 text-fg-muted',
                                                    ].join(' ')}
                                                >
                                                    Fixed Daily
                                                </span>
                                            </div>
                                            <p className="mt-1 text-xs leading-relaxed text-fg-muted">
                                                Round 00:00 UTC snapshot equity up to the nearest USDT step.
                                            </p>
                                        </div>
                                    </button>
                                </div>

                                {formErrors.risk_sizing_mode && (
                                    <p role="alert" className="flex items-center gap-1.5 text-xs text-danger-text">
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{formErrors.risk_sizing_mode}</span>
                                    </p>
                                )}

                                {data.risk_sizing_mode === 'STEP' && (
                                    <div className="grid grid-cols-1 items-stretch gap-4 lg:grid-cols-12">
                                        <div className="flex flex-col justify-between lg:col-span-5">
                                            <div>
                                                <label
                                                    htmlFor="risk_balance_step"
                                                    className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                                >
                                                    Step Size (USDT)
                                                </label>
                                                <div className="relative">
                                                    <input
                                                        id="risk_balance_step"
                                                        name="risk_balance_step"
                                                        type="number"
                                                        step="1"
                                                        min="1"
                                                        max="1000000"
                                                        required
                                                        value={data.risk_balance_step}
                                                        onChange={(e) => setData('risk_balance_step', e.target.value)}
                                                        aria-invalid={Boolean(
                                                            formErrors.risk_balance_step || !isStepValid,
                                                        )}
                                                        className={[
                                                            'tabular-metric h-11 w-full rounded-[12px] border bg-input px-3.5 pr-14 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                                                            formErrors.risk_balance_step || !isStepValid
                                                                ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                                                : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                                        ].join(' ')}
                                                    />
                                                    <span className="pointer-events-none absolute inset-y-0 right-3.5 flex items-center text-xs font-medium text-fg-muted">
                                                        USDT
                                                    </span>
                                                </div>
                                                {formErrors.risk_balance_step && (
                                                    <p
                                                        role="alert"
                                                        className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                                    >
                                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                                        <span>{formErrors.risk_balance_step}</span>
                                                    </p>
                                                )}
                                            </div>

                                            <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
                                                {(['50', '100', '250', '500'] as const).map((preset) => {
                                                    const isActivePreset =
                                                        Number.isFinite(stepValue) && stepValue === Number(preset);
                                                    return (
                                                        <button
                                                            key={preset}
                                                            type="button"
                                                            onClick={() => setData('risk_balance_step', preset)}
                                                            className={[
                                                                'tabular-metric rounded-[8px] border px-2.5 py-1 text-xs font-medium transition-colors',
                                                                isActivePreset
                                                                    ? 'border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.14)] text-accent-300'
                                                                    : 'border-[rgba(255,255,255,0.08)] bg-input/70 text-fg-secondary hover:border-[rgba(255,255,255,0.16)] hover:text-fg-primary',
                                                            ].join(' ')}
                                                        >
                                                            {preset} USDT
                                                        </button>
                                                    );
                                                })}
                                            </div>
                                        </div>

                                        <div className="flex flex-col lg:col-span-7">
                                            <span className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]">
                                                Rounding Simulation
                                            </span>
                                            <div className="flex-1 rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface/70 p-3">
                                                {Number.isFinite(stepValue) &&
                                                stepValue >= 1 &&
                                                stepValue <= 1_000_000 &&
                                                Number.isFinite(riskValue) &&
                                                riskValue > 0 ? (
                                                    <div className="space-y-1.5 text-xs">
                                                        <div className="grid grid-cols-3 gap-2 border-b border-[rgba(255,255,255,0.06)] pb-1.5 text-[11px] font-medium text-fg-muted">
                                                            <span>Balance Range</span>
                                                            <span className="text-right">Effective Basis</span>
                                                            <span className="text-right">Risk / Trade</span>
                                                        </div>
                                                        <div className="tabular-metric grid grid-cols-3 items-center gap-2 py-0.5">
                                                            <span className="text-fg-secondary">
                                                                $0.01 - ${stepValue.toFixed(2)}
                                                            </span>
                                                            <span className="text-right text-fg-primary">
                                                                ${stepValue.toFixed(2)}
                                                            </span>
                                                            <span className="text-right font-semibold text-success-text">
                                                                ${((stepValue * riskValue) / 100).toFixed(2)}
                                                            </span>
                                                        </div>
                                                        <div className="tabular-metric grid grid-cols-3 items-center gap-2 py-0.5">
                                                            <span className="text-fg-secondary">
                                                                ${(stepValue + 0.01).toFixed(2)} - $
                                                                {(stepValue * 2).toFixed(2)}
                                                            </span>
                                                            <span className="text-right text-fg-primary">
                                                                ${(stepValue * 2).toFixed(2)}
                                                            </span>
                                                            <span className="text-right font-semibold text-success-text">
                                                                ${((stepValue * 2 * riskValue) / 100).toFixed(2)}
                                                            </span>
                                                        </div>
                                                    </div>
                                                ) : (
                                                    <p className="text-xs text-fg-muted">
                                                        Enter a step between 1 and 1,000,000 USDT to preview rounding
                                                        tiers.
                                                    </p>
                                                )}
                                            </div>
                                        </div>
                                    </div>
                                )}

                                {effective_risk_previews.length > 0 && (
                                    <div className="space-y-2.5 border-t border-[rgba(255,255,255,0.06)] pt-3.5">
                                        <div className="flex items-center gap-2">
                                            <p className="text-xs font-medium text-fg-secondary">
                                                Today&apos;s Effective Risk Preview
                                            </p>
                                            <span className="rounded-[6px] border border-[rgba(255,255,255,0.08)] bg-surface/60 px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wide text-fg-muted">
                                                Per Account
                                            </span>
                                        </div>
                                        <div
                                            className={
                                                effective_risk_previews.length === 1
                                                    ? 'grid grid-cols-1 gap-2.5'
                                                    : 'grid grid-cols-1 gap-2.5 sm:grid-cols-2'
                                            }
                                        >
                                            {effective_risk_previews.map((item) => (
                                                <div
                                                    key={item.exchange_account_id}
                                                    className="rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-input/80 p-3.5 text-xs"
                                                >
                                                    <div className="flex items-center justify-between gap-2">
                                                        <span className="font-medium text-fg-primary">
                                                            {item.label}
                                                        </span>
                                                        <span className="rounded-[6px] border border-[rgba(255,255,255,0.08)] bg-surface/60 px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wide text-fg-muted">
                                                            {item.exchange_code}
                                                        </span>
                                                    </div>
                                                    {item.snapshot_equity != null &&
                                                    item.risk_basis != null &&
                                                    item.risk_amount_usdt != null ? (
                                                        <div className="mt-2.5 grid grid-cols-3 gap-3 border-t border-[rgba(255,255,255,0.06)] pt-2.5">
                                                            <div>
                                                                <p className="text-[11px] text-fg-muted">
                                                                    00:00 UTC Snapshot
                                                                </p>
                                                                <p className="tabular-metric mt-0.5 font-medium text-fg-primary">
                                                                    ${item.snapshot_equity}
                                                                </p>
                                                            </div>
                                                            <div>
                                                                <p className="text-[11px] text-fg-muted">
                                                                    Effective Basis
                                                                </p>
                                                                <p className="tabular-metric mt-0.5 font-medium text-fg-primary">
                                                                    ${item.risk_basis}
                                                                </p>
                                                            </div>
                                                            <div>
                                                                <p className="text-[11px] text-fg-muted">
                                                                    Risk / Trade
                                                                </p>
                                                                <p className="tabular-metric mt-0.5 font-semibold text-success-text">
                                                                    ${item.risk_amount_usdt}
                                                                </p>
                                                            </div>
                                                        </div>
                                                    ) : (
                                                        <p className="mt-2 text-xs text-fg-muted">
                                                            Snapshot will be captured at 00:00 UTC or on today&apos;s
                                                            first execution.
                                                        </p>
                                                    )}
                                                </div>
                                            ))}
                                        </div>
                                    </div>
                                )}
                            </div>

                            {/* Leverage, Max Concurrent, Max FOMO */}
                            <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                                <div>
                                    <label
                                        htmlFor="default_leverage"
                                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                    >
                                        Default Leverage (1–125x)
                                    </label>
                                    <div className="relative">
                                        <input
                                            id="default_leverage"
                                            name="default_leverage"
                                            type="number"
                                            step="1"
                                            min="1"
                                            max="125"
                                            required
                                            value={data.default_leverage}
                                            onChange={(e) => setData('default_leverage', Number(e.target.value))}
                                            aria-invalid={Boolean(errors.default_leverage)}
                                            className={[
                                                'tabular-metric h-11 w-full rounded-[12px] border bg-input px-3.5 pr-9 text-sm text-fg-primary transition-colors focus:outline-none sm:h-10',
                                                errors.default_leverage
                                                    ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                                    : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                            ].join(' ')}
                                        />
                                        <span className="pointer-events-none absolute inset-y-0 right-3.5 flex items-center text-xs font-medium text-fg-muted">
                                            x
                                        </span>
                                    </div>
                                    {errors.default_leverage && (
                                        <p
                                            role="alert"
                                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                        >
                                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                            <span>{errors.default_leverage}</span>
                                        </p>
                                    )}
                                </div>

                                <div>
                                    <label
                                        htmlFor="max_concurrent_trades"
                                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                    >
                                        Max Concurrent Trades (1–20)
                                    </label>
                                    <input
                                        id="max_concurrent_trades"
                                        name="max_concurrent_trades"
                                        type="number"
                                        step="1"
                                        min="1"
                                        max="20"
                                        required
                                        value={data.max_concurrent_trades}
                                        onChange={(e) => setData('max_concurrent_trades', Number(e.target.value))}
                                        aria-invalid={Boolean(errors.max_concurrent_trades)}
                                        className={[
                                            'tabular-metric h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary transition-colors focus:outline-none sm:h-10',
                                            errors.max_concurrent_trades
                                                ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                                : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                        ].join(' ')}
                                    />
                                    {errors.max_concurrent_trades && (
                                        <p
                                            role="alert"
                                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                        >
                                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                            <span>{errors.max_concurrent_trades}</span>
                                        </p>
                                    )}
                                </div>

                                <div>
                                    <label
                                        htmlFor="max_fomo_deviation_pct"
                                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                    >
                                        Max FOMO Deviation (%)
                                    </label>
                                    <div className="relative">
                                        <input
                                            id="max_fomo_deviation_pct"
                                            name="max_fomo_deviation_pct"
                                            type="number"
                                            step="0.01"
                                            min="0"
                                            max="50"
                                            required
                                            value={data.max_fomo_deviation_pct}
                                            onChange={(e) => setData('max_fomo_deviation_pct', e.target.value)}
                                            aria-invalid={Boolean(errors.max_fomo_deviation_pct)}
                                            className={[
                                                'tabular-metric h-11 w-full rounded-[12px] border bg-input px-3.5 pr-9 text-sm text-fg-primary transition-colors focus:outline-none sm:h-10',
                                                errors.max_fomo_deviation_pct
                                                    ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                                    : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                            ].join(' ')}
                                        />
                                        <span className="pointer-events-none absolute inset-y-0 right-3.5 flex items-center text-xs font-medium text-fg-muted">
                                            %
                                        </span>
                                    </div>
                                    {errors.max_fomo_deviation_pct && (
                                        <p
                                            role="alert"
                                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                        >
                                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                            <span>{errors.max_fomo_deviation_pct}</span>
                                        </p>
                                    )}
                                </div>
                            </div>

                            {/* Dynamic Default TP Allocations Editor */}
                            <div className="rounded-[16px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/60 p-4">
                                <div className="flex flex-wrap items-center justify-between gap-3">
                                    <div>
                                        <h3 className="text-sm font-medium text-fg-primary">Default TP Allocations</h3>
                                        <p className="mt-0.5 text-xs text-fg-muted">
                                            Percentage split across take-profit targets. Total must equal 100.00%.
                                        </p>
                                    </div>

                                    <div className="flex items-center gap-2">
                                        <span
                                            aria-live="polite"
                                            className={[
                                                'tabular-metric inline-flex h-7 items-center gap-1.5 rounded-full border px-3 text-xs font-medium',
                                                isTpSumValid
                                                    ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text'
                                                    : 'border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.13)] text-danger-text',
                                            ].join(' ')}
                                        >
                                            {isTpSumValid ? (
                                                <CheckCircleIcon className="h-3.5 w-3.5" />
                                            ) : (
                                                <AlertCircleIcon className="h-3.5 w-3.5" />
                                            )}
                                            <span>Sum: {tpSum.toFixed(2)}%</span>
                                        </span>

                                        <button
                                            type="button"
                                            onClick={handleAddTp}
                                            disabled={data.default_tp_allocations.length >= 6}
                                            className="inline-flex h-8 items-center gap-1.5 rounded-[8px] border border-[rgba(255,255,255,0.10)] bg-surface px-3 text-xs font-medium text-fg-primary transition-colors hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-45"
                                        >
                                            <PlusIcon className="h-3.5 w-3.5" />
                                            <span>Add TP</span>
                                        </button>
                                    </div>
                                </div>

                                <div className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                                    {data.default_tp_allocations.map((allocation, index) => (
                                        <div
                                            key={`tp-target-${index}`}
                                            className="flex items-center gap-2 rounded-[12px] border border-[rgba(255,255,255,0.08)] bg-input p-2"
                                        >
                                            <label
                                                htmlFor={`tp-allocation-${index}`}
                                                className="shrink-0 pl-1.5 text-xs font-medium text-fg-secondary"
                                            >
                                                TP {index + 1}
                                            </label>
                                            <div className="relative min-w-0 flex-1">
                                                <input
                                                    id={`tp-allocation-${index}`}
                                                    type="number"
                                                    step="0.01"
                                                    min="0.01"
                                                    max="100"
                                                    required
                                                    value={allocation}
                                                    onChange={(e) => handleTpChange(index, e.target.value)}
                                                    className="tabular-metric h-9 w-full rounded-[8px] border border-[rgba(255,255,255,0.08)] bg-surface px-2.5 pr-7 text-sm text-fg-primary focus:border-accent-400 focus:outline-none"
                                                />
                                                <span className="pointer-events-none absolute inset-y-0 right-2.5 flex items-center text-xs text-fg-muted">
                                                    %
                                                </span>
                                            </div>
                                            <button
                                                type="button"
                                                onClick={() => handleRemoveTp(index)}
                                                disabled={data.default_tp_allocations.length <= 1}
                                                aria-label={`Remove TP ${index + 1}`}
                                                className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-[8px] border border-transparent text-fg-muted transition-colors hover:border-[rgba(244,63,94,0.30)] hover:bg-[rgba(244,63,94,0.12)] hover:text-danger-text disabled:cursor-not-allowed disabled:opacity-35"
                                            >
                                                <TrashIcon className="h-4 w-4" />
                                            </button>
                                        </div>
                                    ))}
                                </div>

                                {tpError && (
                                    <p role="alert" className="mt-3 flex items-center gap-1.5 text-xs text-danger-text">
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{tpError}</span>
                                    </p>
                                )}
                            </div>
                        </div>

                        <div className="mt-6 flex flex-wrap items-center justify-between gap-4 border-t border-[rgba(255,255,255,0.06)] pt-5">
                            <p className="text-xs text-fg-muted">
                                Changes apply immediately to upcoming Telegram signal approvals.
                            </p>
                            <button
                                type="submit"
                                disabled={processing || !isRiskBelowDaily || !isTpSumValid}
                                className="inline-flex h-11 items-center justify-center rounded-[12px] border border-[rgba(255,255,255,0.16)] bg-gradient-to-b from-[#7B5CFF] to-[#6541FA] px-5 text-sm font-medium text-white transition-all hover:from-[#6D4AFF] hover:to-[#5B38EB] hover:shadow-(--shadow-glow-accent) active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-50 sm:h-10"
                            >
                                {processing ? 'Saving Settings...' : 'Save Risk Settings'}
                            </button>
                        </div>
                    </section>

                    {/* Side Column: Bot Execution Toggle & Summary */}
                    <aside className="space-y-5 xl:col-span-4">
                        <section aria-labelledby="bot-execution-heading" className="nebula-card p-5 sm:p-6">
                            <div className="flex items-start justify-between gap-3">
                                <div className="flex items-center gap-3">
                                    <span
                                        className={[
                                            'flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] text-fg-inverse',
                                            data.is_bot_paused ? 'bg-warning' : 'bg-success',
                                        ].join(' ')}
                                    >
                                        <ActivityIcon className="h-5 w-5" strokeWidth={1.75} />
                                    </span>
                                    <div>
                                        <h2
                                            id="bot-execution-heading"
                                            className="text-[15px] font-medium text-fg-primary"
                                        >
                                            Bot Execution State
                                        </h2>
                                        <p className="mt-0.5 text-xs text-fg-secondary">Master execution switch</p>
                                    </div>
                                </div>

                                <span
                                    className={[
                                        'inline-flex h-6 shrink-0 items-center gap-1 rounded-full border px-2.5 text-xs font-medium',
                                        data.is_bot_paused
                                            ? 'border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.12)] text-warning-text'
                                            : 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text',
                                    ].join(' ')}
                                >
                                    {data.is_bot_paused ? (
                                        <PauseCircleIcon className="h-3.5 w-3.5" />
                                    ) : (
                                        <PlayCircleIcon className="h-3.5 w-3.5" />
                                    )}
                                    <span>{data.is_bot_paused ? 'Paused' : 'Active'}</span>
                                </span>
                            </div>

                            <p className="mt-4 text-[13px] leading-relaxed text-fg-secondary">
                                {data.is_bot_paused
                                    ? 'New trade execution is currently halted. Existing exchange stop-loss and take-profit orders remain untouched.'
                                    : 'Bot execution is active and ready to process approved signals within your risk limits.'}
                            </p>

                            <div className="mt-5 flex items-center justify-between rounded-[12px] border border-[rgba(255,255,255,0.08)] bg-surface/80 px-4 py-3">
                                <div>
                                    <span className="block text-[13px] font-medium text-fg-primary">
                                        {data.is_bot_paused ? 'Resume Bot Execution' : 'Pause Bot Execution'}
                                    </span>
                                    <span className="text-xs text-fg-muted">
                                        {data.is_bot_paused ? 'Currently paused' : 'Currently running'}
                                    </span>
                                </div>

                                <button
                                    type="button"
                                    role="switch"
                                    aria-checked={data.is_bot_paused}
                                    aria-label="Toggle bot execution pause"
                                    onClick={() => setData('is_bot_paused', !data.is_bot_paused)}
                                    className={[
                                        'relative inline-flex h-7 w-12 shrink-0 cursor-pointer items-center rounded-full border transition-colors focus:outline-none',
                                        data.is_bot_paused
                                            ? 'border-[rgba(250,204,21,0.40)] bg-[rgba(250,204,21,0.25)]'
                                            : 'border-[rgba(34,229,139,0.40)] bg-[rgba(34,229,139,0.25)]',
                                    ].join(' ')}
                                >
                                    <span
                                        className={[
                                            'inline-block h-5 w-5 rounded-full transition-transform',
                                            data.is_bot_paused
                                                ? 'translate-x-6 bg-warning'
                                                : 'translate-x-1 bg-success',
                                        ].join(' ')}
                                    />
                                </button>
                            </div>
                        </section>

                        {/* Quick Risk Summary */}
                        <section aria-label="Risk Policy Snapshot" className="obsidian-card p-5">
                            <h3 className="text-sm font-medium text-fg-primary">Policy Snapshot</h3>
                            <dl className="mt-3 divide-y divide-[rgba(255,255,255,0.06)] text-[13px]">
                                <div className="flex items-center justify-between py-2.5">
                                    <dt className="text-fg-secondary">Risk / Trade</dt>
                                    <dd className="tabular-metric font-medium text-fg-primary">
                                        {Number.isFinite(riskValue) ? riskValue.toFixed(2) : '0.00'}%
                                    </dd>
                                </div>
                                <div className="flex items-center justify-between py-2.5">
                                    <dt className="text-fg-secondary">Daily Loss Cap</dt>
                                    <dd className="tabular-metric font-medium text-fg-primary">
                                        {Number.isFinite(dailyLimitValue) ? dailyLimitValue.toFixed(2) : '0.00'}%
                                    </dd>
                                </div>
                                <div className="flex items-center justify-between py-2.5">
                                    <dt className="text-fg-secondary">Leverage Cap</dt>
                                    <dd className="tabular-metric font-medium text-fg-primary">
                                        {data.default_leverage}x
                                    </dd>
                                </div>
                                <div className="flex items-center justify-between py-2.5">
                                    <dt className="text-fg-secondary">Max Open Positions</dt>
                                    <dd className="tabular-metric font-medium text-fg-primary">
                                        {data.max_concurrent_trades}
                                    </dd>
                                </div>
                            </dl>
                        </section>
                    </aside>
                </form>

                {/* Circuit Breaker Status Card */}
                <section aria-labelledby="circuit-breaker-heading" className="obsidian-card p-5 sm:p-6">
                    <div className="flex flex-wrap items-center justify-between gap-4 border-b border-[rgba(255,255,255,0.06)] pb-4">
                        <div className="flex items-center gap-3.5">
                            <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] bg-info text-fg-inverse">
                                <AlertTriangleIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                            </span>
                            <div>
                                <h2 id="circuit-breaker-heading" className="text-[15px] font-medium text-fg-primary">
                                    Circuit Breaker Status
                                </h2>
                                <p className="mt-0.5 text-xs text-fg-secondary">
                                    Per-exchange daily loss protection locks automatically when thresholds are breached.
                                </p>
                            </div>
                        </div>

                        <Link
                            href="/credentials"
                            className="inline-flex h-9 items-center gap-1.5 rounded-[10px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-3.5 text-xs font-medium text-fg-primary transition-colors hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated"
                        >
                            <span>Manage Credentials</span>
                            <ArrowRightIcon className="h-3.5 w-3.5" />
                        </Link>
                    </div>

                    {circuitBreakerItems.length === 0 ? (
                        <div className="flex flex-col items-center justify-center py-10 text-center">
                            <span className="flex h-12 w-12 items-center justify-center rounded-[14px] border border-[rgba(255,255,255,0.08)] bg-surface-alt text-fg-muted">
                                <KeyIcon className="h-6 w-6" />
                            </span>
                            <h3 className="mt-4 text-[15px] font-medium text-fg-primary">
                                No Exchange Accounts Connected
                            </h3>
                            <p className="mt-1 max-w-md text-[13px] text-fg-secondary">
                                Connect a Binance, Bybit, or OKX API key in the Credentials Vault to monitor live
                                circuit breaker locks per account.
                            </p>
                            <Link
                                href="/credentials"
                                className="mt-5 inline-flex h-10 items-center gap-2 rounded-[10px] border border-[rgba(255,255,255,0.16)] bg-gradient-to-b from-[#7B5CFF] to-[#6541FA] px-4 text-sm font-medium text-white transition-all hover:from-[#6D4AFF] hover:to-[#5B38EB] hover:shadow-(--shadow-glow-accent)"
                            >
                                <span>Connect Exchange Account</span>
                                <ArrowRightIcon className="h-4 w-4" />
                            </Link>
                        </div>
                    ) : (
                        <div className="mt-4 grid grid-cols-1 gap-3.5 md:grid-cols-2 xl:grid-cols-3">
                            {circuitBreakerItems.map((account) => {
                                const isLocked = account.circuit_breaker_status === 'LOCKED';
                                const lossPct = Number.parseFloat(account.cumulative_loss_pct) || 0;
                                const limitPct = Number.parseFloat(account.daily_loss_limit_pct) || 0;
                                const ratioPct =
                                    limitPct > 0 ? Math.min(100, Math.max(0, (lossPct / limitPct) * 100)) : 0;

                                const barColorClass =
                                    isLocked || ratioPct >= 100
                                        ? 'bg-danger'
                                        : ratioPct >= 75
                                          ? 'bg-warning'
                                          : 'bg-success';

                                return (
                                    <div
                                        key={account.exchange_account_id}
                                        className={[
                                            'flex flex-col justify-between gap-4 rounded-[14px] border bg-surface-alt/70 p-4',
                                            isLocked
                                                ? 'border-[rgba(244,63,94,0.30)]'
                                                : 'border-[rgba(255,255,255,0.08)]',
                                        ].join(' ')}
                                    >
                                        <div>
                                            <div className="flex items-start justify-between gap-2">
                                                <div className="min-w-0">
                                                    <div className="flex items-center gap-2">
                                                        <span className="truncate text-sm font-medium text-fg-primary">
                                                            {account.label}
                                                        </span>
                                                        {account.is_testnet && (
                                                            <span className="rounded-[6px] border border-[rgba(56,189,248,0.28)] bg-[rgba(56,189,248,0.12)] px-1.5 py-0.5 text-[11px] font-medium text-info-text">
                                                                Testnet
                                                            </span>
                                                        )}
                                                    </div>
                                                    <p className="mt-0.5 font-mono text-xs text-fg-muted">
                                                        {account.exchange_code.toUpperCase()}
                                                        {account.api_key_masked ? ` · ${account.api_key_masked}` : ''}
                                                    </p>
                                                </div>

                                                <span
                                                    className={[
                                                        'inline-flex h-6 shrink-0 items-center gap-1 rounded-full border px-2.5 text-xs font-medium',
                                                        isLocked
                                                            ? 'border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.13)] text-danger-text'
                                                            : 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text',
                                                    ].join(' ')}
                                                >
                                                    {isLocked ? (
                                                        <AlertTriangleIcon className="h-3.5 w-3.5" />
                                                    ) : (
                                                        <CheckCircleIcon className="h-3.5 w-3.5" />
                                                    )}
                                                    <span>{account.circuit_breaker_status}</span>
                                                </span>
                                            </div>

                                            {/* 24h Loss Progress Gauge */}
                                            <div className="mt-4 space-y-1.5">
                                                <div className="flex items-center justify-between text-xs">
                                                    <span className="text-fg-secondary">24h Loss Gauge</span>
                                                    <span className="tabular-metric font-medium text-fg-primary">
                                                        {lossPct.toFixed(2)}% / {limitPct.toFixed(2)}%
                                                    </span>
                                                </div>
                                                <div
                                                    role="progressbar"
                                                    aria-label={`24h realized loss for ${account.label}`}
                                                    aria-valuenow={Number(lossPct.toFixed(2))}
                                                    aria-valuemin={0}
                                                    aria-valuemax={Number(limitPct.toFixed(2))}
                                                    className="h-2 w-full overflow-hidden rounded-full bg-surface"
                                                >
                                                    <div
                                                        className={`h-full rounded-full transition-all duration-300 ${barColorClass}`}
                                                        style={{ width: `${ratioPct}%` }}
                                                    />
                                                </div>
                                                {account.current_equity !== null && (
                                                    <div className="flex items-center justify-between pt-0.5 text-[11px] text-fg-muted">
                                                        <span className="tabular-metric">
                                                            Equity: {account.current_equity}
                                                        </span>
                                                        <span className="tabular-metric">
                                                            Loss: {account.cumulative_realized_loss}
                                                        </span>
                                                    </div>
                                                )}
                                            </div>

                                            {isLocked && account.circuit_breaker_until && (
                                                <p className="mt-3 font-mono text-xs text-danger-text">
                                                    Locked until {account.circuit_breaker_until}
                                                </p>
                                            )}
                                        </div>

                                        <button
                                            type="button"
                                            onClick={(e) => openResetModal(account, e.currentTarget)}
                                            className={[
                                                'inline-flex h-9 w-full items-center justify-center gap-1.5 rounded-[10px] border px-3 text-xs font-medium transition-colors',
                                                isLocked
                                                    ? 'border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.14)] text-danger-text hover:bg-[rgba(244,63,94,0.22)] hover:text-[#FDA4AF]'
                                                    : 'border-[rgba(255,255,255,0.10)] bg-surface text-fg-secondary hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated hover:text-fg-primary',
                                            ].join(' ')}
                                        >
                                            <span>Reset Circuit Breaker</span>
                                        </button>
                                    </div>
                                );
                            })}
                        </div>
                    )}
                </section>

                {/* User Audit Trail Card */}
                <section aria-labelledby="audit-trail-heading" className="obsidian-card p-5 sm:p-6">
                    <div className="flex flex-wrap items-center justify-between gap-4 border-b border-[rgba(255,255,255,0.06)] pb-4">
                        <div className="flex items-center gap-3.5">
                            <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] bg-accent-300 text-fg-inverse">
                                <ShieldIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                            </span>
                            <div>
                                <h2 id="audit-trail-heading" className="text-[15px] font-medium text-fg-primary">
                                    User Audit Trail
                                </h2>
                                <p className="mt-0.5 text-xs text-fg-secondary">
                                    Chronological record of circuit breaker trips, manual resets, credential actions,
                                    and risk updates.
                                </p>
                            </div>
                        </div>

                        <span className="tabular-metric inline-flex h-7 items-center rounded-full border border-[rgba(255,255,255,0.08)] bg-surface-alt px-3 text-xs font-medium text-fg-secondary">
                            {audit_logs.length} {audit_logs.length === 1 ? 'event' : 'events'}
                        </span>
                    </div>

                    {audit_logs.length === 0 ? (
                        <div className="py-10 text-center">
                            <p className="text-sm font-medium text-fg-primary">No audit events recorded yet</p>
                            <p className="mt-1 text-xs text-fg-muted">
                                Risk setting changes, credential updates, and circuit breaker actions will appear here.
                            </p>
                        </div>
                    ) : (
                        <div className="mt-4 overflow-x-auto">
                            <table className="w-full min-w-[680px] border-collapse text-left">
                                <thead>
                                    <tr className="rounded-[10px] bg-surface-alt text-[13px] font-medium text-[#E2E5F0]">
                                        <th scope="col" className="rounded-l-[10px] px-4 py-2.5">
                                            Timestamp
                                        </th>
                                        <th scope="col" className="px-4 py-2.5">
                                            Event
                                        </th>
                                        <th scope="col" className="px-4 py-2.5">
                                            Account
                                        </th>
                                        <th scope="col" className="rounded-r-[10px] px-4 py-2.5">
                                            Details
                                        </th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-[rgba(255,255,255,0.06)] text-[13px]">
                                    {audit_logs.map((entry) => (
                                        <tr key={entry.id} className="transition-colors hover:bg-white/[0.02]">
                                            <td className="whitespace-nowrap px-4 py-3 font-mono text-xs text-fg-secondary">
                                                {entry.created_at}
                                            </td>
                                            <td className="whitespace-nowrap px-4 py-3">
                                                <span
                                                    className={[
                                                        'inline-flex h-6 items-center rounded-full border px-2.5 text-[11px] font-medium',
                                                        getAuditBadgeClass(entry.event_type),
                                                    ].join(' ')}
                                                >
                                                    {entry.event_type}
                                                </span>
                                            </td>
                                            <td className="whitespace-nowrap px-4 py-3 text-fg-primary">
                                                {entry.exchange_account_label ? (
                                                    <span>
                                                        {entry.exchange_account_label}
                                                        {entry.exchange_code ? (
                                                            <span className="ml-1.5 font-mono text-xs text-fg-muted">
                                                                ({entry.exchange_code.toUpperCase()})
                                                            </span>
                                                        ) : null}
                                                    </span>
                                                ) : (
                                                    <span className="text-fg-muted">Account Profile</span>
                                                )}
                                            </td>
                                            <td className="max-w-xs truncate px-4 py-3 text-xs text-fg-secondary">
                                                {formatAuditPayload(entry.payload)}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>
            </div>

            {/* Reset Circuit Breaker Confirmation Modal (Level 4 Glassmorphic Overlay) */}
            {resetTarget && (
                <div
                    className="fixed inset-0 z-50 flex items-center justify-center p-4"
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="reset-cb-modal-title"
                    aria-describedby="reset-cb-modal-description"
                >
                    <div
                        className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                        onClick={() => {
                            if (!resetSubmitting) setResetTarget(null);
                        }}
                        aria-hidden="true"
                    />

                    <div className="glass-overlay relative z-10 w-full max-w-[520px] rounded-[20px] p-6">
                        <div className="flex items-start justify-between gap-4">
                            <div className="flex items-center gap-3.5">
                                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-danger text-fg-inverse">
                                    <AlertTriangleIcon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="reset-cb-modal-title"
                                        className="text-lg font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        Reset Circuit Breaker
                                    </h2>
                                    <p className="text-xs text-fg-secondary">
                                        Manual daily loss lock override for {resetTarget.label}
                                    </p>
                                </div>
                            </div>

                            <button
                                type="button"
                                onClick={() => setResetTarget(null)}
                                disabled={resetSubmitting}
                                aria-label="Close confirmation dialog"
                                className="inline-flex h-9 w-9 items-center justify-center rounded-[10px] text-fg-muted transition-colors hover:bg-white/[0.06] hover:text-fg-primary disabled:opacity-45"
                            >
                                <CloseIcon className="h-4 w-4" />
                            </button>
                        </div>

                        <p id="reset-cb-modal-description" className="mt-4 text-sm leading-relaxed text-fg-secondary">
                            You are resetting the circuit breaker for{' '}
                            <strong className="font-semibold text-fg-primary">{resetTarget.label}</strong> (
                            <span className="font-mono text-xs text-fg-primary">
                                {resetTarget.exchange_code.toUpperCase()}
                            </span>
                            ). Automated trade execution will be re-enabled for this account immediately.
                        </p>

                        <form onSubmit={handleResetSubmit} className="mt-5 space-y-4">
                            <div>
                                <label
                                    htmlFor="reset-cb-reason"
                                    className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                >
                                    Reason <span className="font-normal text-fg-muted">(optional)</span>
                                </label>
                                <input
                                    id="reset-cb-reason"
                                    type="text"
                                    maxLength={255}
                                    value={resetReason}
                                    onChange={(e) => setResetReason(e.target.value)}
                                    placeholder="e.g. Market stabilized, resuming conservative sizing"
                                    className="h-11 w-full rounded-[12px] border border-[rgba(255,255,255,0.09)] bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)] focus:outline-none sm:h-10"
                                />
                            </div>

                            <label className="flex cursor-pointer items-start gap-3 rounded-[12px] border border-[rgba(255,255,255,0.08)] bg-surface-alt/70 p-3.5">
                                <input
                                    type="checkbox"
                                    checked={resetConfirmed}
                                    onChange={(e) => setResetConfirmed(e.target.checked)}
                                    className="mt-0.5 h-4 w-4 rounded-[4px] border border-[rgba(255,255,255,0.24)] bg-input accent-[#6D4AFF]"
                                />
                                <span className="text-[13px] font-medium text-fg-primary">
                                    I understand trading will resume
                                </span>
                            </label>

                            {resetError && (
                                <p
                                    role="alert"
                                    className="flex items-center gap-1.5 rounded-[10px] border border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.08)] px-3 py-2 text-xs text-danger-text"
                                >
                                    <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                    <span>{resetError}</span>
                                </p>
                            )}

                            <div className="flex flex-col-reverse gap-2.5 pt-2 sm:flex-row sm:justify-end">
                                <button
                                    ref={cancelResetRef}
                                    type="button"
                                    onClick={() => setResetTarget(null)}
                                    disabled={resetSubmitting}
                                    className="inline-flex h-11 items-center justify-center rounded-[10px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-4 text-sm font-medium text-fg-primary transition-colors hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated disabled:opacity-45 sm:h-10"
                                >
                                    Cancel
                                </button>
                                <button
                                    type="submit"
                                    disabled={!resetConfirmed || resetSubmitting}
                                    className="inline-flex h-11 items-center justify-center gap-2 rounded-[10px] border border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.14)] px-4 text-sm font-medium text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.22)] hover:text-[#FDA4AF] disabled:cursor-not-allowed disabled:opacity-45 sm:h-10"
                                >
                                    <span>{resetSubmitting ? 'Resetting...' : 'Confirm Reset'}</span>
                                </button>
                            </div>
                        </form>
                    </div>
                </div>
            )}
        </AppShell>
    );
}
