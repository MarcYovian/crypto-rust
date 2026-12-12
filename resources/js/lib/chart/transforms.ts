import type { CandleData } from '@/lib/indicators/types';
import type { ChartTimeframe, DateRangePreset } from '@/types';

export interface TimezoneOption {
    value: string;
    label: string;
    isLocal?: boolean;
}

const TIMEFRAME_SECONDS: Record<ChartTimeframe, number> = {
    '1m': 60,
    '3m': 180,
    '5m': 300,
    '15m': 900,
    '30m': 1800,
    '1h': 3600,
    '2h': 7200,
    '4h': 14400,
    '1d': 86400,
    '1w': 604800,
};

export function getTimeframeSeconds(tf: ChartTimeframe): number {
    return TIMEFRAME_SECONDS[tf] ?? 3600;
}

export function nextHeikinAshiBar(prevHa: CandleData | null, rawBar: CandleData): CandleData {
    const haClose = (rawBar.open + rawBar.high + rawBar.low + rawBar.close) / 4;
    const haOpen = prevHa ? (prevHa.open + prevHa.close) / 2 : (rawBar.open + rawBar.close) / 2;
    const haHigh = Math.max(rawBar.high, haOpen, haClose);
    const haLow = Math.min(rawBar.low, haOpen, haClose);

    return {
        time: rawBar.time,
        open: haOpen,
        high: haHigh,
        low: haLow,
        close: haClose,
        volume: rawBar.volume,
        is_closed: rawBar.is_closed,
    };
}

export function toHeikinAshi(candles: CandleData[]): CandleData[] {
    if (candles.length === 0) return [];
    const result: CandleData[] = [];
    let prev: CandleData | null = null;
    for (let i = 0; i < candles.length; i += 1) {
        const bar = nextHeikinAshiBar(prev, candles[i]);
        result.push(bar);
        prev = bar;
    }
    return result;
}

export function formatCountdown(remainingSeconds: number): string {
    const clamped = Math.max(0, Math.floor(remainingSeconds));
    const hours = Math.floor(clamped / 3600);
    const minutes = Math.floor((clamped % 3600) / 60);
    const seconds = clamped % 60;

    const mm = String(minutes).padStart(2, '0');
    const ss = String(seconds).padStart(2, '0');
    if (hours > 0) {
        return `${String(hours).padStart(2, '0')}:${mm}:${ss}`;
    }
    return `${mm}:${ss}`;
}

export function computeRangeBounds(preset: DateRangePreset, lastBarTime: number): { from: number; to: number } | null {
    if (preset === 'All' || !Number.isFinite(lastBarTime) || lastBarTime <= 0) {
        return null;
    }

    const DAY = 86400;
    let from = lastBarTime;

    switch (preset) {
        case '1D':
            from = lastBarTime - DAY;
            break;
        case '5D':
            from = lastBarTime - 5 * DAY;
            break;
        case '1M':
            from = lastBarTime - 30 * DAY;
            break;
        case '3M':
            from = lastBarTime - 90 * DAY;
            break;
        case '6M':
            from = lastBarTime - 180 * DAY;
            break;
        case 'YTD': {
            const year = new Date(lastBarTime * 1000).getUTCFullYear();
            from = Math.floor(Date.UTC(year, 0, 1, 0, 0, 0) / 1000);
            break;
        }
        case '1Y':
            from = lastBarTime - 365 * DAY;
            break;
    }

    return { from, to: lastBarTime };
}

export function getBrowserTimeZone(): string {
    try {
        const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
        return typeof tz === 'string' && tz.trim().length > 0 ? tz : 'UTC';
    } catch {
        return 'UTC';
    }
}

function safeTimeZone(timeZone: string): string {
    try {
        Intl.DateTimeFormat('en-US', { timeZone }).format(new Date(0));
        return timeZone;
    } catch {
        return 'UTC';
    }
}

export function getUtcOffsetLabel(timeZone: string, date: Date = new Date()): string {
    const tz = safeTimeZone(timeZone);
    if (tz === 'UTC' || tz === 'Etc/UTC') {
        return 'UTC';
    }

    try {
        const parts = new Intl.DateTimeFormat('en-US', {
            timeZone: tz,
            timeZoneName: 'shortOffset',
        }).formatToParts(date);
        const tzPart = parts.find((p) => p.type === 'timeZoneName')?.value ?? '';
        if (tzPart === 'GMT' || tzPart === 'UTC' || tzPart === 'GMT+0' || tzPart === 'GMT-0') {
            return 'UTC';
        }
        if (tzPart.startsWith('GMT')) {
            return `UTC${tzPart.slice(3)}`;
        }
        if (tzPart.startsWith('UTC')) {
            return tzPart;
        }
    } catch {
        // Fallback below
    }

    return 'UTC';
}

export function formatCompactVolume(value: number): string {
    if (!Number.isFinite(value)) return '—';
    const abs = Math.abs(value);
    const trimZeros = (num: number) => num.toFixed(2).replace(/\.?0+$/, '');
    if (abs >= 1_000_000_000) {
        return `${trimZeros(value / 1_000_000_000)}B`;
    }
    if (abs >= 1_000_000) {
        return `${trimZeros(value / 1_000_000)}M`;
    }
    if (abs >= 1_000) {
        return `${trimZeros(value / 1_000)}K`;
    }
    return value.toLocaleString('en-US', {
        minimumFractionDigits: 0,
        maximumFractionDigits: 2,
    });
}

export function formatClockInTz(date: Date, timeZone: string, showSeconds = true): string {
    const tz = safeTimeZone(timeZone);
    const timeStr = new Intl.DateTimeFormat('en-GB', {
        timeZone: tz,
        hour: '2-digit',
        minute: '2-digit',
        ...(showSeconds ? { second: '2-digit' as const } : {}),
        hour12: false,
    }).format(date);

    return `${timeStr} ${getUtcOffsetLabel(tz, date)}`;
}

export function formatTimestampInTz(epochSec: number, timeZone: string): string {
    const tz = safeTimeZone(timeZone);
    const date = new Date(epochSec * 1000);
    const parts = new Intl.DateTimeFormat('en-GB', {
        timeZone: tz,
        day: '2-digit',
        month: 'short',
        year: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        hour12: false,
    }).formatToParts(date);

    const get = (type: Intl.DateTimeFormatPartTypes) => parts.find((p) => p.type === type)?.value ?? '';
    return `${get('day')} ${get('month')} '${get('year')} ${get('hour')}:${get('minute')}`;
}

export function formatTickMarkInTz(epochSec: number, tickMarkType: number, timeZone: string): string {
    const tz = safeTimeZone(timeZone);
    const date = new Date(epochSec * 1000);

    switch (tickMarkType) {
        case 0: // Year
            return new Intl.DateTimeFormat('en-GB', { timeZone: tz, year: 'numeric' }).format(date);
        case 1: // Month
            return new Intl.DateTimeFormat('en-GB', { timeZone: tz, month: 'short' }).format(date);
        case 2: // DayOfMonth
            return new Intl.DateTimeFormat('en-GB', {
                timeZone: tz,
                day: 'numeric',
                month: 'short',
            }).format(date);
        case 4: // TimeWithSeconds
            return new Intl.DateTimeFormat('en-GB', {
                timeZone: tz,
                hour: '2-digit',
                minute: '2-digit',
                second: '2-digit',
                hour12: false,
            }).format(date);
        default: // 3: Time
            return new Intl.DateTimeFormat('en-GB', {
                timeZone: tz,
                hour: '2-digit',
                minute: '2-digit',
                hour12: false,
            }).format(date);
    }
}

const PRESET_TIMEZONES: ReadonlyArray<{ value: string; label: string }> = [
    { value: 'UTC', label: 'UTC' },
    { value: 'Asia/Jakarta', label: 'Jakarta (WIB)' },
    { value: 'Asia/Singapore', label: 'Singapore (SGT)' },
    { value: 'Asia/Tokyo', label: 'Tokyo (JST)' },
    { value: 'Europe/London', label: 'London (GMT/BST)' },
    { value: 'America/New_York', label: 'New York (EST/EDT)' },
];

export function getTimezoneOptions(): TimezoneOption[] {
    const localTz = getBrowserTimeZone();
    const localOption: TimezoneOption = {
        value: localTz,
        label: `Local (${localTz})`,
        isLocal: true,
    };

    const rest: TimezoneOption[] = PRESET_TIMEZONES.filter((opt) => opt.value !== localTz).map((opt) => ({
        value: opt.value,
        label: opt.label,
    }));

    return [localOption, ...rest];
}

export const TIMEZONE_OPTIONS: TimezoneOption[] = getTimezoneOptions();
