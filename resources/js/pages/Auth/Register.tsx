import type { FormEvent } from 'react';
import { Head, Link, useForm } from '@inertiajs/react';
import { AlertCircleIcon } from '@/components/Icons';
import AuthLayout from '@/layouts/AuthLayout';

export default function Register() {
    const { data, setData, post, processing, errors, reset } = useForm({
        name: '',
        email: '',
        password: '',
        password_confirmation: '',
    });

    const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        post('/register', {
            onFinish: () => reset('password', 'password_confirmation'),
        });
    };

    return (
        <AuthLayout
            title="Create your account"
            subtitle="Set up your trading workspace and link your Telegram identity later."
        >
            <Head title="Create Account" />

            <form onSubmit={handleSubmit} className="space-y-4" noValidate>
                <div>
                    <label htmlFor="name" className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]">
                        Display name
                    </label>
                    <input
                        id="name"
                        name="name"
                        type="text"
                        autoComplete="name"
                        required
                        value={data.name}
                        onChange={(e) => setData('name', e.target.value)}
                        aria-invalid={Boolean(errors.name)}
                        aria-describedby={errors.name ? 'name-error' : undefined}
                        placeholder="Alex Mercer"
                        className={[
                            'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                            errors.name
                                ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                        ].join(' ')}
                    />
                    {errors.name && (
                        <p
                            id="name-error"
                            role="alert"
                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                        >
                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                            <span>{errors.name}</span>
                        </p>
                    )}
                </div>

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
                        autoComplete="new-password"
                        required
                        value={data.password}
                        onChange={(e) => setData('password', e.target.value)}
                        aria-invalid={Boolean(errors.password)}
                        aria-describedby={errors.password ? 'password-error' : undefined}
                        placeholder="Minimum 8 characters"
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

                <div>
                    <label
                        htmlFor="password_confirmation"
                        className="mb-1.5 block text-[13px] font-medium text-[#C4C8DC]"
                    >
                        Confirm password
                    </label>
                    <input
                        id="password_confirmation"
                        name="password_confirmation"
                        type="password"
                        autoComplete="new-password"
                        required
                        value={data.password_confirmation}
                        onChange={(e) => setData('password_confirmation', e.target.value)}
                        aria-invalid={Boolean(errors.password_confirmation)}
                        aria-describedby={errors.password_confirmation ? 'password-confirmation-error' : undefined}
                        placeholder="Repeat your password"
                        className={[
                            'h-11 w-full rounded-[12px] border bg-input px-3.5 text-sm text-fg-primary placeholder:text-fg-muted transition-colors focus:outline-none sm:h-10',
                            errors.password_confirmation
                                ? 'border-danger focus:border-danger focus:ring-3 focus:ring-[rgba(244,63,94,0.20)]'
                                : 'border-[rgba(255,255,255,0.09)] focus:border-accent-400 focus:ring-3 focus:ring-[rgba(155,130,255,0.24)]',
                        ].join(' ')}
                    />
                    {errors.password_confirmation && (
                        <p
                            id="password-confirmation-error"
                            role="alert"
                            className="mt-1.5 flex items-center gap-1.5 text-xs text-danger-text"
                        >
                            <AlertCircleIcon className="h-3.5 w-3.5 shrink-0" />
                            <span>{errors.password_confirmation}</span>
                        </p>
                    )}
                </div>

                <button
                    type="submit"
                    disabled={processing}
                    className="btn-nebula-primary mt-2 flex h-11 w-full items-center justify-center rounded-[12px] px-4 text-sm font-medium disabled:cursor-not-allowed disabled:opacity-50"
                >
                    {processing ? 'Creating account...' : 'Create account'}
                </button>
            </form>

            <p className="mt-6 text-center text-[13px] text-fg-secondary">
                Already have an account?{' '}
                <Link href="/login" className="font-medium text-accent-300 transition-colors hover:text-accent-200">
                    Sign in
                </Link>
            </p>
        </AuthLayout>
    );
}
