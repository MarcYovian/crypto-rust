import type { PropsWithChildren } from 'react';
import { Link } from '@inertiajs/react';
import { NebulaLogoIcon } from '@/components/Icons';

interface AuthLayoutProps extends PropsWithChildren {
    title: string;
    subtitle?: string;
}

export default function AuthLayout({ title, subtitle, children }: AuthLayoutProps) {
    return (
        <div className="relative flex min-h-screen flex-col items-center justify-center overflow-hidden bg-canvas px-4 py-10 text-fg-primary">
            <a
                href="#main-content"
                className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-50 focus:rounded-[10px] focus:bg-accent-600 focus:px-4 focus:py-2 focus:text-sm focus:font-medium focus:text-white"
            >
                Skip to main content
            </a>

            {/* Subtle ambient nebula wash */}
            <div
                aria-hidden="true"
                className="pointer-events-none fixed inset-0"
                style={{
                    background:
                        'radial-gradient(circle at 50% 0%, rgba(124, 92, 255, 0.14) 0%, rgba(11, 12, 16, 0) 52%)',
                }}
            />

            <main id="main-content" className="relative z-10 w-full max-w-[440px]">
                <div className="mb-6 flex items-center justify-center">
                    <Link
                        href="/"
                        className="inline-flex items-center gap-3 rounded-[12px] px-2 py-1 text-fg-primary transition-opacity hover:opacity-90"
                    >
                        <span className="flex h-10 w-10 items-center justify-center rounded-[12px] bg-accent-500/15 text-accent-300 ring-1 ring-accent-400/30">
                            <NebulaLogoIcon className="h-5 w-5" strokeWidth={1.75} />
                        </span>
                        <span className="text-lg font-semibold tracking-tight text-fg-primary">CryptoRust</span>
                    </Link>
                </div>

                <section
                    aria-labelledby="auth-heading"
                    className="relative overflow-hidden rounded-[20px] border border-[rgba(255,255,255,0.09)] bg-surface p-6 shadow-(--shadow-floating) sm:p-8"
                >
                    {/* Localized corner nebula glow */}
                    <div
                        aria-hidden="true"
                        className="pointer-events-none absolute inset-0"
                        style={{
                            background:
                                'radial-gradient(circle at 90% 8%, rgba(124, 92, 255, 0.18) 0%, transparent 55%)',
                        }}
                    />

                    <div className="relative">
                        <header className="mb-6">
                            <h1
                                id="auth-heading"
                                className="text-[22px] font-semibold tracking-[-0.02em] text-fg-primary"
                            >
                                {title}
                            </h1>
                            {subtitle && <p className="mt-1.5 text-sm leading-relaxed text-fg-secondary">{subtitle}</p>}
                        </header>

                        {children}
                    </div>
                </section>

                <p className="mt-6 text-center text-xs text-fg-muted">
                    Non-custodial futures execution &amp; risk control console
                </p>
            </main>
        </div>
    );
}
