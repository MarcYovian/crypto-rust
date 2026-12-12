export function formatDecimal(value: string | number | null | undefined, decimals = 2, fallback = '—'): string {
    if (value === null || value === undefined || value === '') return fallback;
    const parsed = Number(value);
    if (!Number.isFinite(parsed)) return String(value);
    return parsed.toLocaleString('en-US', {
        minimumFractionDigits: decimals,
        maximumFractionDigits: decimals,
    });
}

export function formatPrice(value: string | number | null | undefined, fallback = '—'): string {
    if (value === null || value === undefined || value === '') return fallback;
    const parsed = Number(value);
    if (!Number.isFinite(parsed)) return String(value);
    const abs = Math.abs(parsed);
    const decimals = abs >= 1000 ? 2 : abs >= 1 ? 4 : 6;
    return parsed.toLocaleString('en-US', {
        minimumFractionDigits: 2,
        maximumFractionDigits: decimals,
    });
}

export function formatSignedUsdt(value: string | number | null | undefined): string {
    if (value === null || value === undefined || value === '') return '$0.00';
    const parsed = Number(value);
    if (!Number.isFinite(parsed)) return `$${value}`;
    const sign = parsed > 0 ? '+' : parsed < 0 ? '-' : '';
    return `${sign}$${Math.abs(parsed).toLocaleString('en-US', {
        minimumFractionDigits: 2,
        maximumFractionDigits: 2,
    })}`;
}

export function formatSignedPct(value: string | number | null | undefined, decimals = 2): string {
    if (value === null || value === undefined || value === '') return '0.00%';
    const parsed = Number(value);
    if (!Number.isFinite(parsed)) return `${value}%`;
    const sign = parsed > 0 ? '+' : '';
    return `${sign}${parsed.toFixed(decimals)}%`;
}

export function formatTimestamp(value: string | number | null | undefined): string {
    if (value === null || value === undefined || value === '') return '—';
    const date = typeof value === 'number' ? new Date(value > 1e12 ? value : value * 1000) : new Date(value);
    if (Number.isNaN(date.getTime())) return String(value);
    return date.toLocaleString('en-US', {
        month: 'short',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        second: '2-digit',
        hour12: false,
    });
}

export function formatRelativeAge(ageSeconds: number | null | undefined): string {
    if (ageSeconds === null || ageSeconds === undefined) return 'Never';
    if (ageSeconds < 5) return 'Just now';
    if (ageSeconds < 60) return `${ageSeconds}s ago`;
    const mins = Math.floor(ageSeconds / 60);
    if (mins < 60) return `${mins}m ago`;
    const hours = Math.floor(mins / 60);
    return `${hours}h ago`;
}

export function getSideBadgeClasses(side: string): string {
    const upper = side.toUpperCase();
    if (upper === 'LONG' || upper === 'BUY') {
        return 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text';
    }
    if (upper === 'SHORT' || upper === 'SELL') {
        return 'border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.13)] text-danger-text';
    }
    return 'border-[rgba(255,255,255,0.09)] bg-surface-alt text-fg-secondary';
}

export function getTradeStatusBadgeClasses(status: string): string {
    const upper = status.toUpperCase();
    switch (upper) {
        case 'OPEN':
        case 'FILLED':
        case 'HIT':
        case 'VALID':
        case 'RESOLVED':
            return 'border-[rgba(34,229,139,0.28)] bg-[rgba(34,229,139,0.12)] text-success-text';
        case 'PENDING_APPROVAL':
        case 'PARTIALLY_CLOSED':
        case 'PARTIALLY_FILLED':
        case 'NEW':
        case 'PENDING':
            return 'border-[rgba(250,204,21,0.28)] bg-[rgba(250,204,21,0.12)] text-warning-text';
        case 'SL_MOVED_TO_BE':
        case 'TRAILING_ACTIVE':
            return 'border-[rgba(56,189,248,0.28)] bg-[rgba(56,189,248,0.12)] text-info-text';
        case 'SL_HIT':
        case 'REJECTED':
        case 'FAILED':
        case 'EXPIRED':
        case 'EMERGENCY_CLOSED':
            return 'border-[rgba(244,63,94,0.30)] bg-[rgba(244,63,94,0.13)] text-danger-text';
        case 'CLOSED':
        case 'CANCELLED':
        case 'CANCELED':
        default:
            return 'border-[rgba(255,255,255,0.10)] bg-surface-alt text-fg-secondary';
    }
}
