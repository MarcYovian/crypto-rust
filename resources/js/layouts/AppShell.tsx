import { useEffect, useState } from 'react';
import type { PropsWithChildren, ReactNode } from 'react';
import { Link, router, usePage } from '@inertiajs/react';
import {
    AlertCircleIcon,
    AlertTriangleIcon,
    CandlestickChartIcon,
    CheckCircleIcon,
    CloseIcon,
    DashboardIcon,
    DatabaseIcon,
    KeyIcon,
    LayersIcon,
    LogOutIcon,
    MenuIcon,
    NebulaLogoIcon,
    PauseCircleIcon,
    ShieldIcon,
    UserIcon,
    ZapIcon,
} from '@/components/Icons';
import type { SharedPageProps } from '@/types';

interface AppShellProps extends PropsWithChildren {
    title: string;
    headerActions?: ReactNode;
}

interface NavItem {
    label: string;
    href: string;
    icon: typeof DashboardIcon;
}

const NAV_ITEMS: NavItem[] = [
    { label: 'Dashboard', href: '/dashboard', icon: DashboardIcon },
    { label: 'Signals', href: '/signals', icon: ZapIcon },
    { label: 'Trades', href: '/trades', icon: LayersIcon },
    { label: 'Market Data', href: '/market-data', icon: DatabaseIcon },
    { label: 'Chart', href: '/chart', icon: CandlestickChartIcon },
    { label: 'Risk & Settings', href: '/risk', icon: ShieldIcon },
    { label: 'Credentials', href: '/credentials', icon: KeyIcon },
    { label: 'Profile & Telegram', href: '/profile', icon: UserIcon },
];

function getInitials(name: string): string {
    const parts = name.trim().split(/\s+/).filter(Boolean);
    if (parts.length === 0) return 'CR';
    if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
    return `${parts[0][0]}${parts[parts.length - 1][0]}`.toUpperCase();
}

export default function AppShell({ title, headerActions, children }: AppShellProps) {
    const { url, props } = usePage<SharedPageProps>();
    const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
    const [loggingOut, setLoggingOut] = useState(false);

    const user = props.auth?.user ?? null;
    const telegramIdentity = props.telegram_identity ?? null;
    const riskBanner = props.risk_banner ?? null;
    const showLockedBanner = (riskBanner?.locked_accounts_count ?? 0) > 0;
    const showPausedBanner = Boolean(riskBanner?.is_bot_paused);
    const statusMessage =
        typeof props.status === 'string'
            ? props.status
            : typeof props.flash?.status === 'string'
              ? props.flash.status
              : typeof props.flash?.success === 'string'
                ? props.flash.success
                : null;
    const errorMessage = typeof props.flash?.error === 'string' ? props.flash.error : null;

    useEffect(() => {
        if (!mobileMenuOpen) return;

        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                setMobileMenuOpen(false);
            }
        };

        window.addEventListener('keydown', handleKeyDown);
        return () => window.removeEventListener('keydown', handleKeyDown);
    }, [mobileMenuOpen]);

    const handleLogout = () => {
        if (loggingOut) return;
        router.post(
            '/logout',
            {},
            {
                onStart: () => setLoggingOut(true),
                onFinish: () => setLoggingOut(false),
            },
        );
    };

    const isActive = (href: string) => {
        const cleanUrl = url.split('?')[0];
        return cleanUrl === href || cleanUrl.startsWith(`${href}/`);
    };

    const sidebarContent = (
        <div className="flex h-full flex-col bg-void px-3.5 py-5">
            <div className="mb-6 flex h-10 items-center justify-between px-1.5">
                <Link
                    href="/dashboard"
                    className="inline-flex items-center gap-3 text-fg-primary transition-opacity hover:opacity-90"
                    onClick={() => setMobileMenuOpen(false)}
                >
                    <span className="flex h-9 w-9 items-center justify-center rounded-[10px] bg-accent-500/15 text-accent-300 ring-1 ring-accent-400/30">
                        <NebulaLogoIcon className="h-[18px] w-[18px]" strokeWidth={1.75} />
                    </span>
                    <span className="text-[15px] font-semibold tracking-tight text-fg-primary">
                        {props.name || 'CryptoRust'}
                    </span>
                </Link>

                <button
                    type="button"
                    onClick={() => setMobileMenuOpen(false)}
                    aria-label="Close navigation menu"
                    className="inline-flex h-11 w-11 items-center justify-center rounded-[10px] text-fg-secondary transition-colors hover:bg-white/5 hover:text-fg-primary lg:hidden"
                >
                    <CloseIcon className="h-5 w-5" />
                </button>
            </div>

            <nav aria-label="Primary" className="flex-1 space-y-1">
                {NAV_ITEMS.map((item) => {
                    const active = isActive(item.href);
                    const Icon = item.icon;
                    return (
                        <Link
                            key={item.href}
                            href={item.href}
                            onClick={() => setMobileMenuOpen(false)}
                            aria-current={active ? 'page' : undefined}
                            className={[
                                'group flex h-11 items-center gap-3 rounded-[10px] px-3 text-sm font-medium transition-colors lg:h-10',
                                active
                                    ? 'nav-item-active text-fg-primary'
                                    : 'border border-transparent text-fg-secondary hover:bg-white/[0.04] hover:text-fg-primary',
                            ].join(' ')}
                        >
                            <Icon
                                className={[
                                    'h-[18px] w-[18px] shrink-0 transition-colors',
                                    active ? 'text-fg-primary' : 'text-fg-muted group-hover:text-fg-secondary',
                                ].join(' ')}
                            />
                            <span className="truncate">{item.label}</span>
                        </Link>
                    );
                })}
            </nav>

            <div className="mt-6 border-t border-[rgba(255,255,255,0.06)] pt-4">
                {user && (
                    <div className="mb-3 flex items-center gap-3 rounded-[10px] bg-surface px-2.5 py-2.5 ring-1 ring-[rgba(255,255,255,0.06)]">
                        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-accent-600/25 text-xs font-semibold text-accent-200 ring-1 ring-accent-400/30">
                            {getInitials(user.name)}
                        </span>
                        <div className="min-w-0 flex-1">
                            <p className="truncate text-[13px] font-medium text-fg-primary">{user.name}</p>
                            <p className="truncate text-xs text-fg-muted">
                                {user.email ??
                                    (telegramIdentity?.telegram_username
                                        ? `@${telegramIdentity.telegram_username}`
                                        : `TG #${telegramIdentity?.telegram_user_id ?? user.id}`)}
                            </p>
                        </div>
                    </div>
                )}

                <button
                    type="button"
                    onClick={handleLogout}
                    disabled={loggingOut}
                    className="flex h-11 w-full items-center gap-3 rounded-[10px] border border-transparent px-3 text-sm font-medium text-fg-secondary transition-colors hover:bg-[rgba(244,63,94,0.10)] hover:text-danger-text disabled:cursor-not-allowed disabled:opacity-50 lg:h-10"
                >
                    <LogOutIcon className="h-[18px] w-[18px] shrink-0" />
                    <span>{loggingOut ? 'Signing out...' : 'Sign out'}</span>
                </button>
            </div>
        </div>
    );

    return (
        <div className="min-h-screen bg-canvas text-fg-primary">
            <a
                href="#main-content"
                className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-50 focus:rounded-[10px] focus:bg-accent-600 focus:px-4 focus:py-2 focus:text-sm focus:font-medium focus:text-white"
            >
                Skip to main content
            </a>

            {/* Desktop Persistent Sidebar (240px) */}
            <aside className="hidden lg:fixed lg:inset-y-0 lg:left-0 lg:z-30 lg:block lg:w-[240px] lg:border-r lg:border-[rgba(255,255,255,0.06)]">
                {sidebarContent}
            </aside>

            {/* Mobile Drawer Overlay */}
            {mobileMenuOpen && (
                <div className="fixed inset-0 z-50 lg:hidden" role="dialog" aria-modal="true">
                    <div
                        className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                        onClick={() => setMobileMenuOpen(false)}
                        aria-hidden="true"
                    />
                    <aside className="relative z-10 h-full w-[280px] max-w-[85vw] border-r border-[rgba(255,255,255,0.10)] bg-void shadow-(--shadow-floating)">
                        {sidebarContent}
                    </aside>
                </div>
            )}

            {/* Main Workspace Column */}
            <div className="flex min-h-screen flex-col lg:pl-[240px]">
                <header className="sticky top-0 z-20 flex h-16 shrink-0 items-center justify-between gap-4 border-b border-[rgba(255,255,255,0.06)] bg-canvas/90 px-4 backdrop-blur-md sm:px-6 lg:h-[72px]">
                    <div className="flex min-w-0 items-center gap-3">
                        <button
                            type="button"
                            onClick={() => setMobileMenuOpen(true)}
                            aria-label="Open navigation menu"
                            className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-[10px] border border-[rgba(255,255,255,0.09)] bg-white/[0.04] text-fg-secondary transition-colors hover:bg-white/[0.08] hover:text-fg-primary lg:hidden"
                        >
                            <MenuIcon className="h-5 w-5" />
                        </button>
                        <h1 className="truncate text-lg font-semibold tracking-[-0.02em] text-fg-primary sm:text-2xl">
                            {title}
                        </h1>
                    </div>

                    <div className="flex shrink-0 items-center gap-3">
                        {headerActions}
                        {user && (
                            <Link
                                href="/profile"
                                className="hidden items-center gap-2.5 rounded-full border border-[rgba(255,255,255,0.09)] bg-surface py-1 pl-1.5 pr-3 text-sm transition-colors hover:border-[rgba(255,255,255,0.16)] hover:bg-surface-alt sm:inline-flex"
                            >
                                <span className="flex h-7 w-7 items-center justify-center rounded-full bg-accent-600/25 text-[11px] font-semibold text-accent-200">
                                    {getInitials(user.name)}
                                </span>
                                <span className="max-w-[140px] truncate text-[13px] font-medium text-fg-primary">
                                    {user.name}
                                </span>
                            </Link>
                        )}
                    </div>
                </header>

                <main id="main-content" className="mx-auto w-full max-w-[1440px] flex-1 p-4 sm:p-6">
                    {(showLockedBanner || showPausedBanner) && (
                        <div className="mb-5 space-y-2" aria-label="Risk Status Alerts">
                            {showLockedBanner && (
                                <div
                                    role="alert"
                                    className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] border border-[rgba(244,63,94,0.32)] bg-[rgba(244,63,94,0.10)] px-4 py-3 text-sm text-danger-text"
                                >
                                    <div className="flex items-center gap-3">
                                        <AlertTriangleIcon className="h-4 w-4 shrink-0" />
                                        <span>
                                            Circuit breaker triggered:{' '}
                                            <strong className="font-semibold text-fg-primary">
                                                {riskBanner?.locked_accounts_count}
                                            </strong>{' '}
                                            {riskBanner?.locked_accounts_count === 1
                                                ? 'exchange account is'
                                                : 'exchange accounts are'}{' '}
                                            locked for automated execution.
                                        </span>
                                    </div>
                                    <Link
                                        href="/risk"
                                        className="inline-flex h-8 items-center rounded-[8px] border border-[rgba(244,63,94,0.36)] bg-[rgba(244,63,94,0.14)] px-3 text-xs font-medium text-fg-primary transition-colors hover:bg-[rgba(244,63,94,0.22)]"
                                    >
                                        Manage Risk
                                    </Link>
                                </div>
                            )}

                            {showPausedBanner && (
                                <div
                                    role="status"
                                    className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] border border-[rgba(250,204,21,0.30)] bg-[rgba(250,204,21,0.09)] px-4 py-3 text-sm text-warning-text"
                                >
                                    <div className="flex items-center gap-3">
                                        <PauseCircleIcon className="h-4 w-4 shrink-0" />
                                        <span>
                                            Trading bot is currently paused. New signal executions are halted until
                                            resumed.
                                        </span>
                                    </div>
                                    <Link
                                        href="/risk"
                                        className="inline-flex h-8 items-center rounded-[8px] border border-[rgba(250,204,21,0.34)] bg-[rgba(250,204,21,0.14)] px-3 text-xs font-medium text-fg-primary transition-colors hover:bg-[rgba(250,204,21,0.22)]"
                                    >
                                        Resume Bot
                                    </Link>
                                </div>
                            )}
                        </div>
                    )}

                    {(statusMessage || errorMessage) && (
                        <div className="mb-5 space-y-2" aria-live="polite">
                            {statusMessage && (
                                <div className="flex items-center gap-3 rounded-[12px] border border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.08)] px-4 py-3 text-sm text-success-text">
                                    <CheckCircleIcon className="h-4 w-4 shrink-0" />
                                    <span>{statusMessage}</span>
                                </div>
                            )}
                            {errorMessage && (
                                <div
                                    role="alert"
                                    className="flex items-center gap-3 rounded-[12px] border border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.08)] px-4 py-3 text-sm text-danger-text"
                                >
                                    <AlertCircleIcon className="h-4 w-4 shrink-0" />
                                    <span>{errorMessage}</span>
                                </div>
                            )}
                        </div>
                    )}

                    {children}
                </main>
            </div>
        </div>
    );
}
