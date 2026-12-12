import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Head, router, useForm, usePage } from '@inertiajs/react';
import {
    AlertCircleIcon,
    AlertTriangleIcon,
    CheckCircleIcon,
    CloseIcon,
    EyeIcon,
    EyeOffIcon,
    InfoIcon,
    KeyIcon,
    LockIcon,
    PlusIcon,
    ShieldIcon,
    StarIcon,
    TrashIcon,
} from '@/components/Icons';
import AppShell from '@/layouts/AppShell';
import type { ExchangeAccountSummary, ExchangeOption, SharedPageProps } from '@/types';

interface CredentialsIndexProps {
    accounts?: ExchangeAccountSummary[];
    exchanges?: ExchangeOption[];
}

interface ConnectExchangeFormData {
    exchange_code: string;
    label: string;
    is_testnet: boolean;
    is_default: boolean;
    api_key: string;
    api_secret: string;
    passphrase: string;
}

const INPUT_BASE_CLASS =
    'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10';
const INPUT_DEFAULT_BORDER =
    'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]';
const INPUT_ERROR_BORDER = 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]';

export default function CredentialsIndex({ accounts = [], exchanges = [] }: CredentialsIndexProps) {
    const { props } = usePage<SharedPageProps>();
    const [showApiSecret, setShowApiSecret] = useState(false);
    const [showPassphrase, setShowPassphrase] = useState(false);
    const [settingDefaultId, setSettingDefaultId] = useState<string | null>(null);
    const [shredTarget, setShredTarget] = useState<ExchangeAccountSummary | null>(null);
    const [shredding, setShredding] = useState(false);
    const [actionError, setActionError] = useState<string | null>(null);

    const cancelButtonRef = useRef<HTMLButtonElement | null>(null);
    const shredButtonRef = useRef<HTMLButtonElement | null>(null);
    const lastTriggerRef = useRef<HTMLButtonElement | null>(null);

    const initialExchangeCode = exchanges[0]?.code ?? '';

    const { data, setData, post, processing, errors, reset, recentlySuccessful, clearErrors } =
        useForm<ConnectExchangeFormData>({
            exchange_code: initialExchangeCode,
            label: '',
            is_testnet: false,
            is_default: accounts.length === 0,
            api_key: '',
            api_secret: '',
            passphrase: '',
        });

    const selectedExchange = exchanges.find((ex) => ex.code === data.exchange_code) ?? null;
    const requiresPassphrase = selectedExchange?.requires_passphrase === true;

    const formErrors = errors as Record<string, string | undefined>;
    const topLevelServerError =
        formErrors.error ??
        formErrors.message ??
        (typeof props.errors?.error === 'string' ? props.errors.error : undefined) ??
        (typeof props.errors?.message === 'string' ? props.errors.message : undefined) ??
        actionError ??
        null;

    useEffect(() => {
        if (!shredTarget) return;

        const focusTimer = window.setTimeout(() => {
            cancelButtonRef.current?.focus();
        }, 0);

        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape' && !shredding) {
                event.preventDefault();
                setShredTarget(null);
                return;
            }

            if (event.key === 'Tab') {
                const focusable = [cancelButtonRef.current, shredButtonRef.current].filter(
                    (el): el is HTMLButtonElement => Boolean(el && !el.disabled),
                );
                if (focusable.length < 2) return;

                const first = focusable[0];
                const last = focusable[focusable.length - 1];

                if (event.shiftKey && document.activeElement === first) {
                    event.preventDefault();
                    last.focus();
                } else if (!event.shiftKey && document.activeElement === last) {
                    event.preventDefault();
                    first.focus();
                }
            }
        };

        window.addEventListener('keydown', handleKeyDown);
        return () => {
            window.clearTimeout(focusTimer);
            window.removeEventListener('keydown', handleKeyDown);
            lastTriggerRef.current?.focus();
        };
    }, [shredTarget, shredding]);

    const handleExchangeChange = (nextCode: string) => {
        setData('exchange_code', nextCode);
        const nextExchange = exchanges.find((ex) => ex.code === nextCode);
        if (!nextExchange?.requires_passphrase && data.passphrase) {
            setData('passphrase', '');
        }
        clearErrors('exchange_code', 'passphrase');
    };

    const handleConnectSubmit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        setActionError(null);
        post('/credentials', {
            preserveScroll: true,
            onSuccess: () => {
                reset('label', 'api_key', 'api_secret', 'passphrase');
                setShowApiSecret(false);
                setShowPassphrase(false);
            },
        });
    };

    const handleSetDefault = (accountId: string) => {
        if (settingDefaultId) return;
        setActionError(null);
        router.post(
            `/credentials/${accountId}/default`,
            {},
            {
                preserveScroll: true,
                onStart: () => setSettingDefaultId(accountId),
                onFinish: () => setSettingDefaultId(null),
                onError: (errs) => {
                    const msg =
                        (errs as Record<string, string | undefined>).error ??
                        (errs as Record<string, string | undefined>).message;
                    if (msg) setActionError(msg);
                },
            },
        );
    };

    const openShredModal = (account: ExchangeAccountSummary, triggerElement: HTMLButtonElement) => {
        lastTriggerRef.current = triggerElement;
        setActionError(null);
        setShredTarget(account);
    };

    const confirmShredKey = () => {
        if (!shredTarget || shredding) return;
        router.delete(`/credentials/${shredTarget.id}`, {
            preserveScroll: true,
            onStart: () => setShredding(true),
            onSuccess: () => {
                setShredTarget(null);
            },
            onError: (errs) => {
                const msg =
                    (errs as Record<string, string | undefined>).error ??
                    (errs as Record<string, string | undefined>).message ??
                    'Failed to shred exchange key.';
                setActionError(msg);
                setShredTarget(null);
            },
            onFinish: () => setShredding(false),
        });
    };

    return (
        <AppShell title="Credentials">
            <Head title="Credentials" />

            <div className="space-y-6">
                {/* Non-Custodial Security Notice Banner */}
                <section
                    aria-label="Non-Custodial Security Notice"
                    className="obsidian-card relative overflow-hidden border-[rgba(56,189,248,0.24)] p-4 sm:p-5"
                >
                    <div
                        aria-hidden="true"
                        className="pointer-events-none absolute inset-0"
                        style={{
                            background:
                                'radial-gradient(circle at 8% 20%, rgba(56, 189, 248, 0.13) 0%, transparent 52%)',
                        }}
                    />
                    <div className="relative flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                        <div className="flex items-start gap-3.5">
                            <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] bg-info text-fg-inverse">
                                <LockIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                            </span>
                            <div>
                                <div className="flex flex-wrap items-center gap-2">
                                    <h2 className="text-[15px] font-medium text-fg-primary">
                                        Non-Custodial Encrypted Vault
                                    </h2>
                                    <span className="inline-flex h-6 items-center gap-1 rounded-full border border-[rgba(56,189,248,0.28)] bg-[rgba(56,189,248,0.12)] px-2.5 text-xs font-medium text-info-text">
                                        <InfoIcon className="h-3.5 w-3.5" />
                                        <span>AES-256-GCM</span>
                                    </span>
                                    <span className="inline-flex h-6 items-center gap-1 rounded-full border border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.14)] px-2.5 text-xs font-medium text-accent-300">
                                        <ShieldIcon className="h-3.5 w-3.5" />
                                        <span>Zero Withdrawal Policy</span>
                                    </span>
                                </div>
                                <p className="mt-1 text-[13px] leading-relaxed text-fg-secondary">
                                    API secrets and passphrases are encrypted at rest using AES-256-GCM and are never
                                    returned to the browser. Only trade execution permissions are accepted; keys with
                                    withdrawal permissions enabled are rejected automatically.
                                </p>
                            </div>
                        </div>
                    </div>
                </section>

                {/* Top-level Server / 403 Alert */}
                {topLevelServerError && (
                    <div
                        role="alert"
                        aria-live="assertive"
                        className="flex items-start gap-3 rounded-[12px] border border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.08)] px-4 py-3 text-sm text-danger-text"
                    >
                        <AlertCircleIcon className="mt-0.5 h-4 w-4 shrink-0" />
                        <span>{topLevelServerError}</span>
                    </div>
                )}

                <div className="grid grid-cols-1 gap-5 xl:grid-cols-12">
                    {/* Connected Exchange Accounts */}
                    <section aria-labelledby="connected-accounts-heading" className="space-y-4 xl:col-span-7">
                        <div className="flex items-center justify-between gap-3">
                            <div className="flex items-center gap-3">
                                <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] bg-accent-300 text-fg-inverse">
                                    <KeyIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="connected-accounts-heading"
                                        className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        Connected Exchange Accounts
                                    </h2>
                                    <p className="text-xs text-fg-secondary">
                                        Manage active API credentials, default routing, and circuit breaker status.
                                    </p>
                                </div>
                            </div>

                            <span className="tabular-metric inline-flex h-7 shrink-0 items-center rounded-full border border-[rgba(255,255,255,0.09)] bg-surface-alt px-3 text-xs font-medium text-fg-secondary">
                                {accounts.length} {accounts.length === 1 ? 'Account' : 'Accounts'}
                            </span>
                        </div>

                        {accounts.length === 0 ? (
                            <div className="obsidian-card flex flex-col items-center justify-center px-6 py-12 text-center">
                                <span className="flex h-12 w-12 items-center justify-center rounded-[14px] border border-[rgba(255,255,255,0.08)] bg-surface-alt text-fg-muted">
                                    <KeyIcon className="h-6 w-6" />
                                </span>
                                <h3 className="mt-4 text-[15px] font-medium text-fg-primary">
                                    No Exchange Accounts Connected
                                </h3>
                                <p className="mt-1.5 max-w-md text-[13px] text-fg-secondary">
                                    Connect a read-and-trade API key using the form to start executing signals with
                                    automated risk and circuit breaker protection.
                                </p>
                            </div>
                        ) : (
                            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                                {accounts.map((account) => {
                                    const isLocked = account.circuit_breaker_status === 'LOCKED';
                                    const isSettingThisDefault = settingDefaultId === account.id;

                                    return (
                                        <article
                                            key={account.id}
                                            className={[
                                                'flex flex-col justify-between p-5 transition-colors',
                                                account.is_default
                                                    ? 'nebula-card border-[rgba(167,139,250,0.34)]'
                                                    : 'obsidian-card',
                                            ].join(' ')}
                                        >
                                            <div>
                                                {/* Header: Label + Exchange Code + Network/Default Badges */}
                                                <div className="flex items-start justify-between gap-3">
                                                    <div className="min-w-0">
                                                        <h3 className="truncate text-[15px] font-semibold text-fg-primary">
                                                            {account.label}
                                                        </h3>
                                                        <p className="mt-0.5 text-xs font-medium text-fg-secondary">
                                                            {account.exchange_name ??
                                                                account.exchange_code.toUpperCase()}
                                                            {account.exchange_name && (
                                                                <span className="ml-1.5 font-mono text-fg-muted">
                                                                    ({account.exchange_code.toUpperCase()})
                                                                </span>
                                                            )}
                                                        </p>
                                                    </div>

                                                    <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
                                                        {account.is_default && (
                                                            <span className="inline-flex h-6 items-center gap-1 rounded-full border border-[rgba(167,139,250,0.38)] bg-[rgba(124,92,255,0.14)] px-2.5 text-xs font-medium text-accent-300">
                                                                <StarIcon className="h-3 w-3" />
                                                                <span>Default</span>
                                                            </span>
                                                        )}

                                                        {account.is_testnet ? (
                                                            <span className="inline-flex h-6 items-center gap-1 rounded-full border border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.12)] px-2.5 text-xs font-medium text-warning-text">
                                                                <span>Testnet</span>
                                                            </span>
                                                        ) : (
                                                            <span className="inline-flex h-6 items-center gap-1 rounded-full border border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] px-2.5 text-xs font-medium text-success-text">
                                                                <span>Mainnet</span>
                                                            </span>
                                                        )}
                                                    </div>
                                                </div>

                                                {/* Masked API Key */}
                                                <div className="mt-4 rounded-[10px] border border-[rgba(255,255,255,0.06)] bg-surface-alt/80 px-3 py-2.5">
                                                    <span className="block text-[11px] font-medium uppercase tracking-wider text-fg-muted">
                                                        API Key
                                                    </span>
                                                    <span className="mt-0.5 block truncate font-mono text-[13px] text-fg-primary tabular-nums">
                                                        {account.api_key_masked ?? '••••••••••••'}
                                                    </span>
                                                </div>

                                                {/* Metadata Rows */}
                                                <dl className="mt-4 space-y-2.5 text-[13px]">
                                                    <div className="flex items-center justify-between gap-2">
                                                        <dt className="text-fg-secondary">Permissions</dt>
                                                        <dd>
                                                            {account.permissions_verified ? (
                                                                <span className="inline-flex h-6 items-center gap-1 rounded-full border border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] px-2.5 text-xs font-medium text-success-text">
                                                                    <CheckCircleIcon className="h-3.5 w-3.5" />
                                                                    <span>Verified</span>
                                                                </span>
                                                            ) : (
                                                                <span className="inline-flex h-6 items-center gap-1 rounded-full border border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.12)] px-2.5 text-xs font-medium text-warning-text">
                                                                    <AlertCircleIcon className="h-3.5 w-3.5" />
                                                                    <span>Unverified</span>
                                                                </span>
                                                            )}
                                                        </dd>
                                                    </div>

                                                    <div className="flex items-center justify-between gap-2">
                                                        <dt className="text-fg-secondary">Position Mode</dt>
                                                        <dd className="font-mono text-xs font-medium text-fg-primary tabular-nums">
                                                            {account.position_mode}
                                                        </dd>
                                                    </div>

                                                    <div className="flex items-center justify-between gap-2">
                                                        <dt className="text-fg-secondary">Circuit Breaker</dt>
                                                        <dd>
                                                            <span
                                                                className={[
                                                                    'inline-flex h-6 items-center gap-1 rounded-full border px-2.5 text-xs font-medium',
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
                                                        </dd>
                                                    </div>

                                                    {isLocked && account.circuit_breaker_until && (
                                                        <div className="flex items-center justify-between gap-2">
                                                            <dt className="text-fg-secondary">Locked Until</dt>
                                                            <dd className="font-mono text-xs text-danger-text tabular-nums">
                                                                {account.circuit_breaker_until}
                                                            </dd>
                                                        </div>
                                                    )}

                                                    {account.last_verified_at && (
                                                        <div className="flex items-center justify-between gap-2">
                                                            <dt className="text-fg-secondary">Last Verified</dt>
                                                            <dd className="font-mono text-xs text-fg-muted tabular-nums">
                                                                {account.last_verified_at}
                                                            </dd>
                                                        </div>
                                                    )}
                                                </dl>
                                            </div>

                                            {/* Card Actions */}
                                            <div className="mt-5 flex flex-wrap items-center justify-end gap-2.5 border-t border-[rgba(255,255,255,0.06)] pt-4">
                                                {!account.is_default && (
                                                    <button
                                                        type="button"
                                                        onClick={() => handleSetDefault(account.id)}
                                                        disabled={Boolean(settingDefaultId) || shredding}
                                                        className="inline-flex h-10 items-center gap-1.5 rounded-[10px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-3.5 text-xs font-medium text-fg-primary transition-colors hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-45 sm:h-9"
                                                    >
                                                        <StarIcon className="h-3.5 w-3.5 text-accent-300" />
                                                        <span>
                                                            {isSettingThisDefault ? 'Setting...' : 'Set Default'}
                                                        </span>
                                                    </button>
                                                )}

                                                <button
                                                    type="button"
                                                    onClick={(e) => openShredModal(account, e.currentTarget)}
                                                    disabled={shredding}
                                                    className="inline-flex h-10 items-center gap-1.5 rounded-[10px] border border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.14)] px-3.5 text-xs font-medium text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.22)] hover:text-[#FDA4AF] disabled:cursor-not-allowed disabled:opacity-45 sm:h-9"
                                                >
                                                    <TrashIcon className="h-3.5 w-3.5" />
                                                    <span>Shred Key</span>
                                                </button>
                                            </div>
                                        </article>
                                    );
                                })}
                            </div>
                        )}
                    </section>

                    {/* Connect New Exchange Account Form */}
                    <section
                        aria-labelledby="connect-exchange-heading"
                        className="obsidian-card h-fit p-5 sm:p-6 xl:col-span-5"
                    >
                        <div className="flex items-start justify-between gap-3 border-b border-[rgba(255,255,255,0.06)] pb-4">
                            <div className="flex items-center gap-3">
                                <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] bg-accent-500/20 text-accent-300 ring-1 ring-accent-400/30">
                                    <PlusIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="connect-exchange-heading"
                                        className="text-[15px] font-semibold text-fg-primary"
                                    >
                                        Connect New Exchange Account
                                    </h2>
                                    <p className="mt-0.5 text-xs text-fg-secondary">
                                        Add an API key with Futures/Trading enabled and Withdrawals disabled.
                                    </p>
                                </div>
                            </div>

                            {recentlySuccessful && (
                                <span className="inline-flex h-7 shrink-0 items-center gap-1.5 rounded-full border border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] px-3 text-xs font-medium text-success-text">
                                    <CheckCircleIcon className="h-3.5 w-3.5" />
                                    <span>Connected</span>
                                </span>
                            )}
                        </div>

                        <form onSubmit={handleConnectSubmit} className="mt-5 space-y-4" noValidate>
                            {/* Exchange Select */}
                            <div>
                                <label
                                    htmlFor="exchange_code"
                                    className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                >
                                    Exchange
                                </label>
                                <select
                                    id="exchange_code"
                                    name="exchange_code"
                                    value={data.exchange_code}
                                    onChange={(e) => handleExchangeChange(e.target.value)}
                                    required
                                    aria-invalid={Boolean(errors.exchange_code)}
                                    className={[
                                        INPUT_BASE_CLASS,
                                        errors.exchange_code ? INPUT_ERROR_BORDER : INPUT_DEFAULT_BORDER,
                                    ].join(' ')}
                                >
                                    {exchanges.length === 0 ? (
                                        <option value="">No exchanges available</option>
                                    ) : (
                                        exchanges.map((ex) => (
                                            <option key={ex.id} value={ex.code}>
                                                {ex.name} ({ex.code.toUpperCase()} · {ex.market_type})
                                            </option>
                                        ))
                                    )}
                                </select>
                                {errors.exchange_code && (
                                    <p
                                        role="alert"
                                        className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                    >
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{errors.exchange_code}</span>
                                    </p>
                                )}
                            </div>

                            {/* Account Label */}
                            <div>
                                <label htmlFor="label" className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]">
                                    Account Label
                                </label>
                                <input
                                    id="label"
                                    name="label"
                                    type="text"
                                    required
                                    placeholder="e.g. Binance Main Futures"
                                    value={data.label}
                                    onChange={(e) => setData('label', e.target.value)}
                                    aria-invalid={Boolean(errors.label)}
                                    className={[
                                        INPUT_BASE_CLASS,
                                        errors.label ? INPUT_ERROR_BORDER : INPUT_DEFAULT_BORDER,
                                    ].join(' ')}
                                />
                                {errors.label && (
                                    <p
                                        role="alert"
                                        className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                    >
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{errors.label}</span>
                                    </p>
                                )}
                            </div>

                            {/* Testnet Toggle + Set Default Checkbox */}
                            <div className="space-y-3 rounded-[12px] border border-[rgba(255,255,255,0.07)] bg-surface-alt/60 p-3.5">
                                <div className="flex items-center justify-between gap-3">
                                    <div>
                                        <span
                                            id="is-testnet-label"
                                            className="block text-[13px] font-medium text-fg-primary"
                                        >
                                            Testnet Environment
                                        </span>
                                        <span className="block text-xs text-fg-muted">
                                            Route orders to exchange sandbox / testnet endpoints.
                                        </span>
                                    </div>
                                    <button
                                        type="button"
                                        role="switch"
                                        aria-checked={data.is_testnet}
                                        aria-labelledby="is-testnet-label"
                                        onClick={() => setData('is_testnet', !data.is_testnet)}
                                        className={[
                                            'relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full border transition-colors',
                                            data.is_testnet
                                                ? 'border-[rgba(250,204,21,0.45)] bg-[rgba(250,204,21,0.22)]'
                                                : 'border-[rgba(255,255,255,0.14)] bg-surface',
                                        ].join(' ')}
                                    >
                                        <span
                                            className={[
                                                'inline-block h-4 w-4 rounded-full transition-transform',
                                                data.is_testnet
                                                    ? 'translate-x-6 bg-warning'
                                                    : 'translate-x-1 bg-fg-muted',
                                            ].join(' ')}
                                        />
                                    </button>
                                </div>

                                <div className="border-t border-[rgba(255,255,255,0.06)] pt-3">
                                    <label className="flex min-h-[32px] cursor-pointer items-center gap-2.5 text-[13px] text-fg-primary">
                                        <input
                                            type="checkbox"
                                            name="is_default"
                                            checked={data.is_default}
                                            onChange={(e) => setData('is_default', e.target.checked)}
                                            className="h-4 w-4 rounded-[4px] border-[rgba(255,255,255,0.22)] bg-input accent-accent-600"
                                        />
                                        <span>Set as default execution account</span>
                                    </label>
                                </div>
                            </div>

                            {/* API Key */}
                            <div>
                                <label
                                    htmlFor="api_key"
                                    className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                >
                                    API Key
                                </label>
                                <input
                                    id="api_key"
                                    name="api_key"
                                    type="text"
                                    required
                                    autoComplete="off"
                                    spellCheck={false}
                                    placeholder="Paste exchange API key"
                                    value={data.api_key}
                                    onChange={(e) => setData('api_key', e.target.value)}
                                    aria-invalid={Boolean(errors.api_key)}
                                    className={[
                                        INPUT_BASE_CLASS,
                                        'font-mono text-[13px]',
                                        errors.api_key ? INPUT_ERROR_BORDER : INPUT_DEFAULT_BORDER,
                                    ].join(' ')}
                                />
                                {errors.api_key && (
                                    <p
                                        role="alert"
                                        className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                    >
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{errors.api_key}</span>
                                    </p>
                                )}
                            </div>

                            {/* API Secret */}
                            <div>
                                <label
                                    htmlFor="api_secret"
                                    className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                >
                                    API Secret
                                </label>
                                <div className="relative">
                                    <input
                                        id="api_secret"
                                        name="api_secret"
                                        type={showApiSecret ? 'text' : 'password'}
                                        required
                                        autoComplete="new-password"
                                        spellCheck={false}
                                        placeholder="Paste exchange API secret"
                                        value={data.api_secret}
                                        onChange={(e) => setData('api_secret', e.target.value)}
                                        aria-invalid={Boolean(errors.api_secret)}
                                        className={[
                                            INPUT_BASE_CLASS,
                                            'pr-11 font-mono text-[13px]',
                                            errors.api_secret ? INPUT_ERROR_BORDER : INPUT_DEFAULT_BORDER,
                                        ].join(' ')}
                                    />
                                    <button
                                        type="button"
                                        onClick={() => setShowApiSecret((prev) => !prev)}
                                        aria-label={showApiSecret ? 'Hide API secret' : 'Show API secret'}
                                        className="absolute inset-y-0 right-1 flex w-9 items-center justify-center rounded-[8px] text-fg-muted transition-colors hover:text-fg-primary"
                                    >
                                        {showApiSecret ? (
                                            <EyeOffIcon className="h-4 w-4" />
                                        ) : (
                                            <EyeIcon className="h-4 w-4" />
                                        )}
                                    </button>
                                </div>
                                {errors.api_secret && (
                                    <p
                                        role="alert"
                                        className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                    >
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{errors.api_secret}</span>
                                    </p>
                                )}
                            </div>

                            {/* Conditional Passphrase */}
                            {requiresPassphrase && (
                                <div>
                                    <label
                                        htmlFor="passphrase"
                                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                    >
                                        API Passphrase
                                    </label>
                                    <div className="relative">
                                        <input
                                            id="passphrase"
                                            name="passphrase"
                                            type={showPassphrase ? 'text' : 'password'}
                                            required
                                            autoComplete="new-password"
                                            spellCheck={false}
                                            placeholder={`Required for ${selectedExchange?.name ?? 'this exchange'}`}
                                            value={data.passphrase}
                                            onChange={(e) => setData('passphrase', e.target.value)}
                                            aria-invalid={Boolean(errors.passphrase)}
                                            className={[
                                                INPUT_BASE_CLASS,
                                                'pr-11 font-mono text-[13px]',
                                                errors.passphrase ? INPUT_ERROR_BORDER : INPUT_DEFAULT_BORDER,
                                            ].join(' ')}
                                        />
                                        <button
                                            type="button"
                                            onClick={() => setShowPassphrase((prev) => !prev)}
                                            aria-label={showPassphrase ? 'Hide passphrase' : 'Show passphrase'}
                                            className="absolute inset-y-0 right-1 flex w-9 items-center justify-center rounded-[8px] text-fg-muted transition-colors hover:text-fg-primary"
                                        >
                                            {showPassphrase ? (
                                                <EyeOffIcon className="h-4 w-4" />
                                            ) : (
                                                <EyeIcon className="h-4 w-4" />
                                            )}
                                        </button>
                                    </div>
                                    {errors.passphrase && (
                                        <p
                                            role="alert"
                                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                        >
                                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                            <span>{errors.passphrase}</span>
                                        </p>
                                    )}
                                </div>
                            )}

                            <div className="pt-2">
                                <button
                                    type="submit"
                                    disabled={processing || exchanges.length === 0}
                                    className="btn-nebula-primary inline-flex h-11 w-full items-center justify-center gap-2 rounded-[12px] px-5 text-sm font-medium disabled:cursor-not-allowed disabled:opacity-45 sm:h-10"
                                >
                                    <LockIcon className="h-4 w-4" />
                                    <span>{processing ? 'Verifying & Encrypting...' : 'Verify & Connect Account'}</span>
                                </button>
                            </div>
                        </form>
                    </section>
                </div>
            </div>

            {/* Shred Key Confirmation Modal (Level 4 Glassmorphic Overlay) */}
            {shredTarget && (
                <div
                    className="fixed inset-0 z-50 flex items-center justify-center p-4"
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="shred-modal-title"
                    aria-describedby="shred-modal-description"
                >
                    <div
                        className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                        onClick={() => {
                            if (!shredding) setShredTarget(null);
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
                                        id="shred-modal-title"
                                        className="text-lg font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        Shred Exchange Key
                                    </h2>
                                    <p className="text-xs text-fg-secondary">Permanent cryptographic deletion</p>
                                </div>
                            </div>

                            <button
                                type="button"
                                onClick={() => setShredTarget(null)}
                                disabled={shredding}
                                aria-label="Close confirmation dialog"
                                className="inline-flex h-9 w-9 items-center justify-center rounded-[10px] text-fg-muted transition-colors hover:bg-white/[0.06] hover:text-fg-primary disabled:opacity-45"
                            >
                                <CloseIcon className="h-4 w-4" />
                            </button>
                        </div>

                        <p id="shred-modal-description" className="mt-4 text-sm leading-relaxed text-fg-secondary">
                            You are about to permanently shred the encrypted API key and secret for{' '}
                            <strong className="font-semibold text-fg-primary">{shredTarget.label}</strong> (
                            <span className="font-mono text-xs text-fg-primary">
                                {shredTarget.exchange_code.toUpperCase()}
                            </span>
                            ). This action cannot be undone and any active signals routed to this account will stop.
                        </p>

                        <div className="mt-6 flex flex-col-reverse gap-2.5 sm:flex-row sm:justify-end">
                            <button
                                ref={cancelButtonRef}
                                type="button"
                                onClick={() => setShredTarget(null)}
                                disabled={shredding}
                                className="inline-flex h-11 items-center justify-center rounded-[10px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-4 text-sm font-medium text-fg-primary transition-colors hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated disabled:opacity-45 sm:h-10"
                            >
                                Cancel
                            </button>
                            <button
                                ref={shredButtonRef}
                                type="button"
                                onClick={confirmShredKey}
                                disabled={shredding}
                                className="inline-flex h-11 items-center justify-center gap-2 rounded-[10px] border border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.14)] px-4 text-sm font-medium text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.22)] hover:text-[#FDA4AF] disabled:cursor-not-allowed disabled:opacity-45 sm:h-10"
                            >
                                <TrashIcon className="h-4 w-4" />
                                <span>{shredding ? 'Shredding...' : 'Confirm Shred Key'}</span>
                            </button>
                        </div>
                    </div>
                </div>
            )}
        </AppShell>
    );
}
