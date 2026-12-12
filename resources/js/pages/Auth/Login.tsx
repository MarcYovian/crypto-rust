import type { FormEvent } from 'react';
import { Head, Link, useForm } from '@inertiajs/react';
import { AlertCircleIcon } from '@/components/Icons';
import AuthLayout from '@/layouts/AuthLayout';

interface LoginProps {
    status?: string | null;
}

export default function Login({ status }: LoginProps) {
    const { data, setData, post, processing, errors, reset } = useForm({
        email: '',
        password: '',
        remember: false,
    });

    const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        post('/login', {
            onFinish: () => reset('password'),
        });
    };

    return (
        <AuthLayout
            title="Sign in to your account"
            subtitle="Access your futures risk controls, exchange vault, and execution logs."
        >
            <Head title="Sign In" />

            {status && (
                <div
                    role="status"
                    className="mb-5 rounded-[12px] border border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.08)] px-3.5 py-2.5 text-sm text-success-text"
                >
                    {status}
                </div>
            )}

            <form onSubmit={handleSubmit} className="space-y-4" noValidate>
                <div>
                    <label htmlFor="email" className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]">
                        Email address
                    </label>
                    <input
                        id="email"
                        name="email"
                        type="email"
                        autoComplete="email"
                        required
                        value={data.email}
                        onChange={(e) => setData('email', e.target.value)}
                        aria-invalid={Boolean(errors.email)}
                        aria-describedby={errors.email ? 'email-error' : undefined}
                        placeholder="trader@example.com"
                        className={[
                            'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                            errors.email
                                ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                        ].join(' ')}
                    />
                    {errors.email && (
                        <p
                            id="email-error"
                            role="alert"
                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                        >
                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                            <span>{errors.email}</span>
                        </p>
                    )}
                </div>

                <div>
                    <label htmlFor="password" className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]">
                        Password
                    </label>
                    <input
                        id="password"
                        name="password"
                        type="password"
                        autoComplete="current-password"
                        required
                        value={data.password}
                        onChange={(e) => setData('password', e.target.value)}
                        aria-invalid={Boolean(errors.password)}
                        aria-describedby={errors.password ? 'password-error' : undefined}
                        placeholder="Enter your password"
                        className={[
                            'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                            errors.password
                                ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                        ].join(' ')}
                    />
                    {errors.password && (
                        <p
                            id="password-error"
                            role="alert"
                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                        >
                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                            <span>{errors.password}</span>
                        </p>
                    )}
                </div>

                <div className="flex items-center justify-between pt-1">
                    <label
                        htmlFor="remember"
                        className="inline-flex cursor-pointer items-center gap-2.5 text-[13px] text-fg-secondary select-none"
                    >
                        <input
                            id="remember"
                            name="remember"
                            type="checkbox"
                            checked={data.remember}
                            onChange={(e) => setData('remember', e.target.checked)}
                            className="h-4 w-4 rounded-[4px] border border-[rgba(255,255,255,0.22)] bg-transparent text-accent-600 accent-accent-600"
                        />
                        <span>Keep me signed in</span>
                    </label>
                </div>

                <button
                    type="submit"
                    disabled={processing}
                    className="btn-nebula-primary mt-2 flex h-11 w-full items-center justify-center rounded-[12px] px-4 text-sm font-medium disabled:cursor-not-allowed disabled:opacity-50"
                >
                    {processing ? 'Signing in...' : 'Sign in'}
                </button>
            </form>

            <p className="mt-6 text-center text-[13px] text-fg-secondary">
                New to CryptoRust?{' '}
                <Link href="/register" className="font-medium text-accent-300 transition-colors hover:text-accent-200">
                    Create an account
                </Link>
            </p>
        </AuthLayout>
    );
}
