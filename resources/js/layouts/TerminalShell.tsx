import { useEffect, useState } from 'react';
import type { PropsWithChildren, ReactNode } from 'react';
import { Link, router, usePage } from '@inertiajs/react';
import {
    CandlestickChartIcon,
    CloseIcon,
    DashboardIcon,
    DatabaseIcon,
    KeyIcon,
    LayersIcon,
    LogOutIcon,
    NebulaLogoIcon,
    ShieldIcon,
    UserIcon,
    ZapIcon,
} from '@/components/Icons';
import type { SharedPageProps } from '@/types';

interface TerminalShellProps extends PropsWithChildren {
    drawerOpen: boolean;
    onCloseDrawer: () => void;
    topBar: ReactNode;
    bottomBar: ReactNode;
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

export default function TerminalShell({ drawerOpen, onCloseDrawer, topBar, bottomBar, children }: TerminalShellProps) {
    const { url, props } = usePage<SharedPageProps>();
    const [loggingOut, setLoggingOut] = useState(false);

    const user = props.auth?.user ?? null;
    const telegramIdentity = props.telegram_identity ?? null;

    useEffect(() => {
        if (!drawerOpen) return;

        const handleKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                onCloseDrawer();
            }
        };

        window.addEventListener('keydown', handleKeyDown);
        return () => window.removeEventListener('keydown', handleKeyDown);
    }, [drawerOpen, onCloseDrawer]);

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

    return (
        <div className="flex h-dvh w-screen flex-col overflow-hidden bg-void text-fg-primary">
            {/* Top Command Bar */}
            <header className="shrink-0">{topBar}</header>

            {/* Full-Bleed Chart Workspace */}
            <main className="relative flex min-h-0 flex-1 overflow-hidden bg-canvas">{children}</main>

            {/* Bottom Status Bar */}
            <footer className="shrink-0">{bottomBar}</footer>

            {/* Slide-Over App Navigation Drawer */}
            {drawerOpen && (
                <div className="fixed inset-0 z-50" role="dialog" aria-modal="true" aria-label="Application navigation">
                    <div
                        className="fixed inset-0 bg-[rgba(5,6,10,0.72)] backdrop-blur-[6px]"
                        onClick={onCloseDrawer}
                        aria-hidden="true"
                    />
                    <aside className="relative z-10 flex h-full w-[272px] max-w-[85vw] flex-col border-r border-white/[0.08] bg-void px-3.5 py-4 shadow-(--shadow-floating)">
                        <div className="mb-5 flex h-10 items-center justify-between px-1.5">
                            <Link
                                href="/dashboard"
                                onClick={onCloseDrawer}
                                className="inline-flex items-center gap-2.5 text-fg-primary transition-opacity hover:opacity-90"
                            >
                                <span className="flex h-8 w-8 items-center justify-center rounded-[9px] bg-accent-500/15 text-accent-300 ring-1 ring-accent-400/30">
                                    <NebulaLogoIcon className="h-4 w-4" strokeWidth={1.75} />
                                </span>
                                <span className="text-[15px] font-semibold tracking-tight text-fg-primary">
                                    {props.name || 'CryptoRust'}
                                </span>
                            </Link>

                            <button
                                type="button"
                                onClick={onCloseDrawer}
                                aria-label="Close navigation drawer"
                                className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-fg-secondary transition-colors hover:bg-white/[0.06] hover:text-fg-primary"
                            >
                                <CloseIcon className="h-4 w-4" />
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
                                        onClick={onCloseDrawer}
                                        aria-current={active ? 'page' : undefined}
                                        className={[
                                            'group flex h-10 items-center gap-3 rounded-[10px] px-3 text-sm font-medium transition-colors',
                                            active
                                                ? 'nav-item-active text-fg-primary'
                                                : 'border border-transparent text-fg-secondary hover:bg-white/[0.04] hover:text-fg-primary',
                                        ].join(' ')}
                                    >
                                        <Icon
                                            className={[
                                                'h-[18px] w-[18px] shrink-0 transition-colors',
                                                active
                                                    ? 'text-accent-300'
                                                    : 'text-fg-muted group-hover:text-fg-secondary',
                                            ].join(' ')}
                                        />
                                        <span className="truncate">{item.label}</span>
                                    </Link>
                                );
                            })}
                        </nav>

                        <div className="mt-4 border-t border-white/[0.06] pt-4">
                            {user && (
                                <div className="mb-3 flex items-center gap-2.5 rounded-[10px] bg-surface px-2.5 py-2 ring-1 ring-white/[0.06]">
                                    <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-accent-600/25 text-xs font-semibold text-accent-200 ring-1 ring-accent-400/30">
                                        {getInitials(user.name)}
                                    </span>
                                    <div className="min-w-0 flex-1">
                                        <p className="truncate text-[13px] font-medium text-fg-primary">{user.name}</p>
                                        <p className="truncate text-[11px] text-fg-muted">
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
                                className="flex h-10 w-full items-center gap-3 rounded-[10px] border border-transparent px-3 text-sm font-medium text-fg-secondary transition-colors hover:bg-[rgba(244,63,94,0.10)] hover:text-danger-text disabled:cursor-not-allowed disabled:opacity-50"
                            >
                                <LogOutIcon className="h-[18px] w-[18px] shrink-0" />
                                <span>{loggingOut ? 'Signing out...' : 'Sign out'}</span>
                            </button>
                        </div>
                    </aside>
                </div>
            )}
        </div>
    );
}
