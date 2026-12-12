import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Head, router, useForm, usePage } from '@inertiajs/react';
import {
    AlertCircleIcon,
    AlertTriangleIcon,
    CheckCircleIcon,
    CheckIcon,
    CloseIcon,
    CopyIcon,
    LockIcon,
    SendIcon,
    TrashIcon,
    UserIcon,
} from '@/components/Icons';
import AppShell from '@/layouts/AppShell';
import type { SharedPageProps, TelegramIdentitySummary } from '@/types';

interface ProfileIndexProps {
    telegram_identity?: TelegramIdentitySummary | null;
    telegram_link_token?: string | null;
}

export default function ProfileIndex({
    telegram_identity: propTelegramIdentity,
    telegram_link_token: propTelegramLinkToken,
}: ProfileIndexProps) {
    const { props } = usePage<SharedPageProps>();
    const user = props.auth?.user ?? null;
    const telegramIdentity = propTelegramIdentity ?? props.telegram_identity ?? null;
    const telegramLinkToken = propTelegramLinkToken ?? props.flash?.telegram_link_token ?? null;

    const [generatingToken, setGeneratingToken] = useState(false);
    const [copiedCommand, setCopiedCommand] = useState(false);
    const [telegramError, setTelegramError] = useState<string | null>(null);
    const [unlinkModalOpen, setUnlinkModalOpen] = useState(false);
    const [unlinking, setUnlinking] = useState(false);

    const copyTimeoutRef = useRef<number | null>(null);
    const cancelUnlinkButtonRef = useRef<HTMLButtonElement | null>(null);
    const confirmUnlinkButtonRef = useRef<HTMLButtonElement | null>(null);

    useEffect(() => {
        return () => {
            if (copyTimeoutRef.current !== null) {
                window.clearTimeout(copyTimeoutRef.current);
            }
        };
    }, []);

    useEffect(() => {
        if (!unlinkModalOpen) return;

        const focusTimer = window.setTimeout(() => {
            cancelUnlinkButtonRef.current?.focus();
        }, 0);

        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape' && !unlinking) {
                event.preventDefault();
                setUnlinkModalOpen(false);
                return;
            }

            if (event.key === 'Tab') {
                const focusable = [cancelUnlinkButtonRef.current, confirmUnlinkButtonRef.current].filter(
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
        };
    }, [unlinkModalOpen, unlinking]);

    const profileForm = useForm({
        name: user?.name ?? '',
        email: user?.email ?? '',
    });

    const passwordForm = useForm({
        current_password: '',
        password: '',
        password_confirmation: '',
    });

    const handleProfileSubmit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        profileForm.put('/profile', {
            preserveScroll: true,
        });
    };

    const handlePasswordSubmit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        passwordForm.put('/profile/password', {
            preserveScroll: true,
            onSuccess: () => passwordForm.reset(),
            onFinish: () => passwordForm.reset('current_password', 'password', 'password_confirmation'),
        });
    };

    const handleGenerateLinkToken = () => {
        setTelegramError(null);
        setCopiedCommand(false);
        router.post(
            '/profile/telegram/link-token',
            {},
            {
                preserveScroll: true,
                onStart: () => setGeneratingToken(true),
                onFinish: () => setGeneratingToken(false),
                onError: (errors) => {
                    const firstError = Object.values(errors)[0];
                    setTelegramError(
                        typeof firstError === 'string' ? firstError : 'Unable to generate Telegram linking token.',
                    );
                },
            },
        );
    };

    const handleCopyCommand = async () => {
        if (!telegramLinkToken) return;
        const command = `/start ${telegramLinkToken}`;

        try {
            await navigator.clipboard.writeText(command);
            setCopiedCommand(true);
            setTelegramError(null);
            if (copyTimeoutRef.current !== null) {
                window.clearTimeout(copyTimeoutRef.current);
            }
            copyTimeoutRef.current = window.setTimeout(() => {
                setCopiedCommand(false);
            }, 2000);
        } catch {
            setTelegramError('Clipboard access denied. Please copy the /start command manually.');
        }
    };

    const handleConfirmUnlink = () => {
        setTelegramError(null);
        router.delete('/profile/telegram', {
            preserveScroll: true,
            onStart: () => setUnlinking(true),
            onSuccess: () => {
                setUnlinkModalOpen(false);
            },
            onFinish: () => setUnlinking(false),
            onError: (errors) => {
                const firstError = Object.values(errors)[0];
                setTelegramError(typeof firstError === 'string' ? firstError : 'Unable to unlink Telegram identity.');
            },
        });
    };

    return (
        <AppShell title="Profile & Telegram">
            <Head title="Profile & Telegram" />

            <div className="grid grid-cols-1 gap-5 xl:grid-cols-12">
                {/* Left Column: Account Information & Security */}
                <div className="space-y-5 xl:col-span-7">
                    {/* Account Information Card */}
                    <section aria-labelledby="account-info-heading" className="obsidian-card p-5 sm:p-6">
                        <div className="flex flex-wrap items-start justify-between gap-4 border-b border-[rgba(255,255,255,0.06)] pb-5">
                            <div className="flex items-center gap-3.5">
                                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-accent-300 text-fg-inverse">
                                    <UserIcon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="account-info-heading"
                                        className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        Account Information
                                    </h2>
                                    <p className="mt-0.5 text-[13px] text-fg-secondary">
                                        Update your display name and primary sign-in email address.
                                    </p>
                                </div>
                            </div>

                            {profileForm.recentlySuccessful && (
                                <span className="inline-flex h-7 items-center gap-1.5 rounded-full border border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] px-3 text-xs font-medium text-success-text">
                                    <CheckCircleIcon className="h-3.5 w-3.5" />
                                    <span>Updated</span>
                                </span>
                            )}
                        </div>

                        <form onSubmit={handleProfileSubmit} className="mt-5 space-y-4" noValidate>
                            <div>
                                <label
                                    htmlFor="profile-name"
                                    className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                >
                                    Full Name
                                </label>
                                <input
                                    id="profile-name"
                                    name="name"
                                    type="text"
                                    autoComplete="name"
                                    required
                                    value={profileForm.data.name}
                                    onChange={(e) => profileForm.setData('name', e.target.value)}
                                    aria-invalid={Boolean(profileForm.errors.name)}
                                    aria-describedby={profileForm.errors.name ? 'profile-name-error' : undefined}
                                    placeholder="Trader Name"
                                    className={[
                                        'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                                        profileForm.errors.name
                                            ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                            : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                    ].join(' ')}
                                />
                                {profileForm.errors.name && (
                                    <p
                                        id="profile-name-error"
                                        role="alert"
                                        className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                    >
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{profileForm.errors.name}</span>
                                    </p>
                                )}
                            </div>

                            <div>
                                <label
                                    htmlFor="profile-email"
                                    className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                >
                                    Email Address
                                </label>
                                <input
                                    id="profile-email"
                                    name="email"
                                    type="email"
                                    autoComplete="email"
                                    required
                                    value={profileForm.data.email}
                                    onChange={(e) => profileForm.setData('email', e.target.value)}
                                    aria-invalid={Boolean(profileForm.errors.email)}
                                    aria-describedby={profileForm.errors.email ? 'profile-email-error' : undefined}
                                    placeholder="trader@example.com"
                                    className={[
                                        'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                                        profileForm.errors.email
                                            ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                            : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                    ].join(' ')}
                                />
                                {profileForm.errors.email && (
                                    <p
                                        id="profile-email-error"
                                        role="alert"
                                        className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                    >
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{profileForm.errors.email}</span>
                                    </p>
                                )}
                            </div>

                            <div className="flex justify-end border-t border-[rgba(255,255,255,0.06)] pt-4">
                                <button
                                    type="submit"
                                    disabled={profileForm.processing}
                                    className="inline-flex h-11 items-center justify-center rounded-[12px] border border-[rgba(255,255,255,0.16)] bg-gradient-to-b from-[#7B5CFF] to-[#6541FA] px-5 text-sm font-medium text-white transition-all hover:from-[#6D4AFF] hover:to-[#5B38EB] hover:shadow-(--shadow-glow-accent) active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-50 sm:h-10"
                                >
                                    {profileForm.processing ? 'Saving...' : 'Save Profile'}
                                </button>
                            </div>
                        </form>
                    </section>

                    {/* Security & Password Card */}
                    <section aria-labelledby="security-password-heading" className="obsidian-card p-5 sm:p-6">
                        <div className="flex flex-wrap items-start justify-between gap-4 border-b border-[rgba(255,255,255,0.06)] pb-5">
                            <div className="flex items-center gap-3.5">
                                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-white text-fg-inverse">
                                    <LockIcon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="security-password-heading"
                                        className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        Security &amp; Password
                                    </h2>
                                    <p className="mt-0.5 text-[13px] text-fg-secondary">
                                        Rotate your account password regularly to protect API vault access.
                                    </p>
                                </div>
                            </div>

                            {passwordForm.recentlySuccessful && (
                                <span className="inline-flex h-7 items-center gap-1.5 rounded-full border border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] px-3 text-xs font-medium text-success-text">
                                    <CheckCircleIcon className="h-3.5 w-3.5" />
                                    <span>Password Updated</span>
                                </span>
                            )}
                        </div>

                        <form onSubmit={handlePasswordSubmit} className="mt-5 space-y-4" noValidate>
                            <div>
                                <label
                                    htmlFor="current_password"
                                    className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                >
                                    Current Password
                                </label>
                                <input
                                    id="current_password"
                                    name="current_password"
                                    type="password"
                                    autoComplete="current-password"
                                    required
                                    value={passwordForm.data.current_password}
                                    onChange={(e) => passwordForm.setData('current_password', e.target.value)}
                                    aria-invalid={Boolean(passwordForm.errors.current_password)}
                                    aria-describedby={
                                        passwordForm.errors.current_password ? 'current-password-error' : undefined
                                    }
                                    placeholder="Enter current password"
                                    className={[
                                        'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                                        passwordForm.errors.current_password
                                            ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                            : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                    ].join(' ')}
                                />
                                {passwordForm.errors.current_password && (
                                    <p
                                        id="current-password-error"
                                        role="alert"
                                        className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                    >
                                        <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                        <span>{passwordForm.errors.current_password}</span>
                                    </p>
                                )}
                            </div>

                            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                                <div>
                                    <label
                                        htmlFor="new_password"
                                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                    >
                                        New Password
                                    </label>
                                    <input
                                        id="new_password"
                                        name="password"
                                        type="password"
                                        autoComplete="new-password"
                                        required
                                        value={passwordForm.data.password}
                                        onChange={(e) => passwordForm.setData('password', e.target.value)}
                                        aria-invalid={Boolean(passwordForm.errors.password)}
                                        aria-describedby={
                                            passwordForm.errors.password ? 'new-password-error' : undefined
                                        }
                                        placeholder="Minimum 8 characters"
                                        className={[
                                            'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                                            passwordForm.errors.password
                                                ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                                : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                        ].join(' ')}
                                    />
                                    {passwordForm.errors.password && (
                                        <p
                                            id="new-password-error"
                                            role="alert"
                                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                        >
                                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                            <span>{passwordForm.errors.password}</span>
                                        </p>
                                    )}
                                </div>

                                <div>
                                    <label
                                        htmlFor="password_confirmation"
                                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                                    >
                                        Confirm New Password
                                    </label>
                                    <input
                                        id="password_confirmation"
                                        name="password_confirmation"
                                        type="password"
                                        autoComplete="new-password"
                                        required
                                        value={passwordForm.data.password_confirmation}
                                        onChange={(e) => passwordForm.setData('password_confirmation', e.target.value)}
                                        aria-invalid={Boolean(passwordForm.errors.password_confirmation)}
                                        aria-describedby={
                                            passwordForm.errors.password_confirmation
                                                ? 'password-confirmation-error'
                                                : undefined
                                        }
                                        placeholder="Re-enter new password"
                                        className={[
                                            'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                                            passwordForm.errors.password_confirmation
                                                ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                                : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                                        ].join(' ')}
                                    />
                                    {passwordForm.errors.password_confirmation && (
                                        <p
                                            id="password-confirmation-error"
                                            role="alert"
                                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                                        >
                                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                                            <span>{passwordForm.errors.password_confirmation}</span>
                                        </p>
                                    )}
                                </div>
                            </div>

                            <div className="flex justify-end border-t border-[rgba(255,255,255,0.06)] pt-4">
                                <button
                                    type="submit"
                                    disabled={passwordForm.processing}
                                    className="inline-flex h-11 items-center justify-center rounded-[12px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-5 text-sm font-medium text-fg-primary transition-colors hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-50 sm:h-10"
                                >
                                    {passwordForm.processing ? 'Updating...' : 'Update Password'}
                                </button>
                            </div>
                        </form>
                    </section>
                </div>

                {/* Right Column: Telegram Connection */}
                <aside className="xl:col-span-5">
                    <section aria-labelledby="telegram-connection-heading" className="nebula-card p-5 sm:p-6">
                        <div className="flex items-start justify-between gap-3 border-b border-[rgba(255,255,255,0.06)] pb-5">
                            <div className="flex items-center gap-3.5">
                                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-info text-fg-inverse">
                                    <SendIcon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="telegram-connection-heading"
                                        className="text-base font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        Telegram Connection
                                    </h2>
                                    <p className="mt-0.5 text-[13px] text-fg-secondary">
                                        Interactive signal alerts &amp; 1-tap trade approvals
                                    </p>
                                </div>
                            </div>

                            <span
                                className={[
                                    'inline-flex h-6 shrink-0 items-center gap-1 rounded-full border px-2.5 text-xs font-medium',
                                    telegramIdentity
                                        ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text'
                                        : 'border-[rgba(255,255,255,0.09)] bg-surface-alt text-fg-muted',
                                ].join(' ')}
                            >
                                {telegramIdentity ? (
                                    <CheckCircleIcon className="h-3.5 w-3.5" />
                                ) : (
                                    <AlertCircleIcon className="h-3.5 w-3.5" />
                                )}
                                <span>{telegramIdentity ? 'Connected' : 'Not Linked'}</span>
                            </span>
                        </div>

                        {telegramError && (
                            <div
                                role="alert"
                                className="mt-4 flex items-center gap-2 rounded-[12px] border border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.12)] px-3.5 py-2.5 text-xs text-danger-text"
                            >
                                <AlertCircleIcon className="h-4 w-4 shrink-0" />
                                <span>{telegramError}</span>
                            </div>
                        )}

                        {telegramIdentity ? (
                            <div className="mt-5 space-y-4">
                                <div className="rounded-[14px] border border-[rgba(34,229,139,0.22)] bg-[rgba(34,229,139,0.06)] p-4">
                                    <p className="text-[13px] text-fg-secondary">
                                        Your Telegram account is connected and authorized to receive signal approval
                                        cards.
                                    </p>
                                </div>

                                <dl className="divide-y divide-[rgba(255,255,255,0.06)] text-[13px]">
                                    <div className="flex items-center justify-between py-3">
                                        <dt className="text-fg-secondary">Telegram Account</dt>
                                        <dd className="font-medium text-fg-primary">
                                            {telegramIdentity.telegram_username
                                                ? `@${telegramIdentity.telegram_username}`
                                                : `#${telegramIdentity.telegram_user_id}`}
                                        </dd>
                                    </div>
                                    <div className="flex items-center justify-between py-3">
                                        <dt className="text-fg-secondary">Telegram User ID</dt>
                                        <dd className="font-mono text-xs text-fg-primary">
                                            {telegramIdentity.telegram_user_id}
                                        </dd>
                                    </div>
                                    <div className="flex items-center justify-between py-3">
                                        <dt className="text-fg-secondary">Identity Status</dt>
                                        <dd className="font-medium text-success-text">
                                            {telegramIdentity.is_active ? 'Active' : 'Inactive'}
                                        </dd>
                                    </div>
                                    <div className="flex items-center justify-between py-3">
                                        <dt className="text-fg-secondary">Linked At</dt>
                                        <dd className="tabular-metric font-mono text-xs text-fg-muted">
                                            {telegramIdentity.linked_at}
                                        </dd>
                                    </div>
                                </dl>

                                <div className="flex justify-end border-t border-[rgba(255,255,255,0.06)] pt-4">
                                    <button
                                        type="button"
                                        onClick={() => setUnlinkModalOpen(true)}
                                        className="inline-flex h-11 items-center justify-center gap-2 rounded-[12px] border border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.13)] px-4 text-sm font-medium text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.22)] hover:text-[#FDA4AF] active:scale-[0.98] sm:h-10"
                                    >
                                        <TrashIcon className="h-4 w-4" />
                                        <span>Unlink Telegram</span>
                                    </button>
                                </div>
                            </div>
                        ) : (
                            <div className="mt-5 space-y-4">
                                <div className="rounded-[14px] border border-[rgba(255,255,255,0.08)] bg-surface/80 p-4">
                                    <h3 className="text-sm font-medium text-fg-primary">Link Your Telegram Account</h3>
                                    <p className="mt-1.5 text-[13px] leading-relaxed text-fg-secondary">
                                        Generate a single-use verification token and send it to the CryptoRust Telegram
                                        Bot to enable instant signal alerts and 1-tap trade approvals.
                                    </p>
                                </div>

                                {telegramLinkToken && (
                                    <div className="space-y-3 rounded-[14px] border border-[rgba(167,139,250,0.28)] bg-[rgba(124,92,255,0.08)] p-4">
                                        <div className="flex items-center justify-between gap-2">
                                            <span className="text-xs font-medium text-accent-200">
                                                Bot Verification Command
                                            </span>
                                            <span className="text-[11px] font-medium text-warning-text">
                                                Single-use &middot; Expires in 10 minutes
                                            </span>
                                        </div>

                                        <div className="flex flex-col gap-2.5 sm:flex-row sm:items-center">
                                            <code className="flex-1 overflow-x-auto rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-input px-3.5 py-2.5 font-mono text-xs text-fg-primary select-all">
                                                /start {telegramLinkToken}
                                            </code>
                                            <button
                                                type="button"
                                                onClick={handleCopyCommand}
                                                className={[
                                                    'inline-flex h-11 shrink-0 items-center justify-center gap-1.5 rounded-[10px] border px-3.5 text-xs font-medium transition-colors sm:h-10',
                                                    copiedCommand
                                                        ? 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text'
                                                        : 'border-[rgba(255,255,255,0.10)] bg-surface-alt text-fg-primary hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated',
                                                ].join(' ')}
                                            >
                                                {copiedCommand ? (
                                                    <>
                                                        <CheckIcon className="h-3.5 w-3.5" />
                                                        <span>Copied!</span>
                                                    </>
                                                ) : (
                                                    <>
                                                        <CopyIcon className="h-3.5 w-3.5" />
                                                        <span>Copy Command</span>
                                                    </>
                                                )}
                                            </button>
                                        </div>

                                        <p className="text-xs leading-relaxed text-fg-secondary">
                                            Paste this command into your chat with the CryptoRust bot. This token is
                                            single-use and automatically expires after 10 minutes.
                                        </p>
                                    </div>
                                )}

                                <div className="flex justify-end border-t border-[rgba(255,255,255,0.06)] pt-4">
                                    <button
                                        type="button"
                                        onClick={handleGenerateLinkToken}
                                        disabled={generatingToken}
                                        className="btn-nebula-primary inline-flex h-11 items-center justify-center gap-2 rounded-[12px] px-5 text-sm font-medium disabled:cursor-not-allowed disabled:opacity-50 sm:h-10"
                                    >
                                        <SendIcon className="h-4 w-4" />
                                        <span>
                                            {generatingToken
                                                ? 'Generating...'
                                                : telegramLinkToken
                                                  ? 'Regenerate Linking Token'
                                                  : 'Generate Linking Token'}
                                        </span>
                                    </button>
                                </div>
                            </div>
                        )}
                    </section>
                </aside>
            </div>

            {/* Unlink Telegram Confirmation Modal (Level 4 Glassmorphic Overlay) */}
            {unlinkModalOpen && telegramIdentity && (
                <div
                    className="fixed inset-0 z-50 flex items-center justify-center p-4"
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="unlink-telegram-title"
                    aria-describedby="unlink-telegram-description"
                >
                    <div
                        className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                        onClick={() => {
                            if (!unlinking) setUnlinkModalOpen(false);
                        }}
                        aria-hidden="true"
                    />

                    <div className="glass-overlay relative z-10 w-full max-w-[480px] rounded-[20px] p-6">
                        <div className="flex items-start justify-between gap-4">
                            <div className="flex items-center gap-3.5">
                                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[12px] bg-danger text-fg-inverse">
                                    <AlertTriangleIcon className="h-5 w-5" strokeWidth={1.75} />
                                </span>
                                <div>
                                    <h2
                                        id="unlink-telegram-title"
                                        className="text-lg font-semibold tracking-[-0.015em] text-fg-primary"
                                    >
                                        Unlink Telegram Account
                                    </h2>
                                    <p className="text-xs text-fg-secondary">Disconnect interactive signal delivery</p>
                                </div>
                            </div>

                            <button
                                type="button"
                                onClick={() => setUnlinkModalOpen(false)}
                                disabled={unlinking}
                                aria-label="Close confirmation dialog"
                                className="inline-flex h-9 w-9 items-center justify-center rounded-[10px] text-fg-muted transition-colors hover:bg-white/[0.06] hover:text-fg-primary disabled:opacity-45"
                            >
                                <CloseIcon className="h-4 w-4" />
                            </button>
                        </div>

                        <p id="unlink-telegram-description" className="mt-4 text-sm leading-relaxed text-fg-secondary">
                            You are about to unlink{' '}
                            <strong className="font-semibold text-fg-primary">
                                {telegramIdentity.telegram_username
                                    ? `@${telegramIdentity.telegram_username}`
                                    : `#${telegramIdentity.telegram_user_id}`}
                            </strong>{' '}
                            (ID:{' '}
                            <span className="font-mono text-xs text-fg-primary">
                                {telegramIdentity.telegram_user_id}
                            </span>
                            ). You will stop receiving Telegram trade signals and 1-tap approval prompts until you
                            generate a new linking token.
                        </p>

                        <div className="mt-6 flex flex-col-reverse gap-2.5 sm:flex-row sm:justify-end">
                            <button
                                ref={cancelUnlinkButtonRef}
                                type="button"
                                onClick={() => setUnlinkModalOpen(false)}
                                disabled={unlinking}
                                className="inline-flex h-11 items-center justify-center rounded-[10px] border border-[rgba(255,255,255,0.10)] bg-surface-alt px-4 text-sm font-medium text-fg-primary transition-colors hover:border-[rgba(255,255,255,0.18)] hover:bg-elevated disabled:opacity-45 sm:h-10"
                            >
                                Cancel
                            </button>
                            <button
                                ref={confirmUnlinkButtonRef}
                                type="button"
                                onClick={handleConfirmUnlink}
                                disabled={unlinking}
                                className="inline-flex h-11 items-center justify-center gap-2 rounded-[10px] border border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.14)] px-4 text-sm font-medium text-danger-text transition-colors hover:bg-[rgba(244,63,94,0.22)] hover:text-[#FDA4AF] disabled:cursor-not-allowed disabled:opacity-45 sm:h-10"
                            >
                                <TrashIcon className="h-4 w-4" />
                                <span>{unlinking ? 'Unlinking...' : 'Confirm Unlink'}</span>
                            </button>
                        </div>
                    </div>
                </div>
            )}
        </AppShell>
    );
}
