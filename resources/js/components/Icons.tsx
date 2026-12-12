import type { SVGProps } from 'react';

type IconProps = SVGProps<SVGSVGElement>;

const baseProps: IconProps = {
    viewBox: '0 0 24 24',
    fill: 'none',
    stroke: 'currentColor',
    strokeWidth: 1.5,
    strokeLinecap: 'round',
    strokeLinejoin: 'round',
    'aria-hidden': true,
};

export function NebulaLogoIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M12 2L14.8 9.2L22 12L14.8 14.8L12 22L9.2 14.8L2 12L9.2 9.2L12 2Z" />
        </svg>
    );
}

export function DashboardIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="7" height="9" x="3" y="3" rx="1.5" />
            <rect width="7" height="5" x="14" y="3" rx="1.5" />
            <rect width="7" height="9" x="14" y="12" rx="1.5" />
            <rect width="7" height="5" x="3" y="16" rx="1.5" />
        </svg>
    );
}

export function ShieldIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" />
            <path d="m9 12 2 2 4-4" />
        </svg>
    );
}

export function KeyIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="m15.5 7.5 2.3 2.3a1 1 0 0 0 1.4 0l2.1-2.1a1 1 0 0 0 0-1.4L19 4" />
            <path d="m21 2-9.6 9.6" />
            <circle cx="7.5" cy="15.5" r="5.5" />
        </svg>
    );
}

export function UserIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2" />
            <circle cx="12" cy="7" r="4" />
        </svg>
    );
}

export function LogOutIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" />
            <polyline points="16 17 21 12 16 7" />
            <line x1="21" x2="9" y1="12" y2="12" />
        </svg>
    );
}

export function MenuIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <line x1="4" x2="20" y1="6" y2="6" />
            <line x1="4" x2="20" y1="12" y2="12" />
            <line x1="4" x2="20" y1="18" y2="18" />
        </svg>
    );
}

export function CloseIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M18 6 6 18" />
            <path d="m6 6 12 12" />
        </svg>
    );
}

export function ActivityIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2" />
        </svg>
    );
}

export function PercentIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <line x1="19" x2="5" y1="5" y2="19" />
            <circle cx="6.5" cy="6.5" r="2.5" />
            <circle cx="17.5" cy="17.5" r="2.5" />
        </svg>
    );
}

export function AlertTriangleIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3" />
            <path d="M12 9v4" />
            <path d="M12 17h.01" />
        </svg>
    );
}

export function CheckCircleIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="12" cy="12" r="10" />
            <path d="m9 12 2 2 4-4" />
        </svg>
    );
}

export function PauseCircleIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="12" cy="12" r="10" />
            <line x1="10" x2="10" y1="15" y2="9" />
            <line x1="14" x2="14" y1="15" y2="9" />
        </svg>
    );
}

export function ArrowRightIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M5 12h14" />
            <path d="m12 5 7 7-7 7" />
        </svg>
    );
}

export function AlertCircleIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="12" cy="12" r="10" />
            <line x1="12" x2="12" y1="8" y2="12" />
            <line x1="12" x2="12.01" y1="16" y2="16" />
        </svg>
    );
}

export function PlusIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M5 12h14" />
            <path d="M12 5v14" />
        </svg>
    );
}

export function TrashIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M3 6h18" />
            <path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6" />
            <path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2" />
        </svg>
    );
}

export function LockIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="18" height="11" x="3" y="11" rx="2" ry="2" />
            <path d="M7 11V7a5 5 0 0 1 10 0v4" />
        </svg>
    );
}

export function SendIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z" />
            <path d="m21.854 2.147-10.94 10.939" />
        </svg>
    );
}

export function PlayCircleIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="12" cy="12" r="10" />
            <polygon points="10 8 16 12 10 16 10 8" />
        </svg>
    );
}

export function EyeIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" />
            <circle cx="12" cy="12" r="3" />
        </svg>
    );
}

export function EyeOffIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49" />
            <path d="M14.084 14.158a3 3 0 0 1-4.242-4.242" />
            <path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143" />
            <path d="m2 2 20 20" />
        </svg>
    );
}

export function InfoIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="12" cy="12" r="10" />
            <path d="M12 16v-4" />
            <path d="M12 8h.01" />
        </svg>
    );
}

export function StarIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />
        </svg>
    );
}

export function CopyIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="14" height="14" x="8" y="8" rx="2" ry="2" />
            <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
        </svg>
    );
}

export function CheckIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M20 6 9 17l-5-5" />
        </svg>
    );
}

export function CandlestickChartIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M9 5v4" />
            <rect width="4" height="6" x="7" y="9" rx="1" />
            <path d="M9 15v2" />
            <path d="M17 3v2" />
            <rect width="4" height="8" x="15" y="5" rx="1" />
            <path d="M17 13v3" />
            <path d="M3 3v16a2 2 0 0 0 2 2h16" />
        </svg>
    );
}

export function SearchIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="11" cy="11" r="8" />
            <path d="m21 21-4.3-4.3" />
        </svg>
    );
}

export function SlidersIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <line x1="21" x2="14" y1="4" y2="4" />
            <line x1="10" x2="3" y1="4" y2="4" />
            <line x1="21" x2="12" y1="12" y2="12" />
            <line x1="8" x2="3" y1="12" y2="12" />
            <line x1="21" x2="16" y1="20" y2="20" />
            <line x1="12" x2="3" y1="20" y2="20" />
            <line x1="14" x2="14" y1="2" y2="6" />
            <line x1="8" x2="8" y1="10" y2="14" />
            <line x1="16" x2="16" y1="18" y2="22" />
        </svg>
    );
}

export function BookmarkIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z" />
        </svg>
    );
}

export function ChevronDownIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="m6 9 6 6 6-6" />
        </svg>
    );
}

export function LayersIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z" />
            <path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65" />
            <path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65" />
        </svg>
    );
}

export function CameraIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z" />
            <circle cx="12" cy="13" r="3" />
        </svg>
    );
}

export function MaximizeIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M8 3H5a2 2 0 0 0-2 2v3" />
            <path d="M21 8V5a2 2 0 0 0-2-2h-3" />
            <path d="M3 16v3a2 2 0 0 0 2 2h3" />
            <path d="M16 21h3a2 2 0 0 0 2-2v-3" />
        </svg>
    );
}

export function MinimizeIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M8 3v3a2 2 0 0 1-2 2H3" />
            <path d="M21 8h-3a2 2 0 0 1-2-2V3" />
            <path d="M3 16h3a2 2 0 0 1 2 2v3" />
            <path d="M16 21v-3a2 2 0 0 1 2-2h3" />
        </svg>
    );
}

export function MagnetIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="m6 15-4-4 6.75-6.77a7.79 7.79 0 0 1 11 11L13 22l-4-4 6.39-6.36a2.14 2.14 0 0 0-3-3L6 15" />
            <path d="m5 8 4 4" />
            <path d="m12 15 4 4" />
        </svg>
    );
}

export function ClockIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="12" cy="12" r="10" />
            <polyline points="12 6 12 12 16 14" />
        </svg>
    );
}

export function GridIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="18" height="18" x="3" y="3" rx="2" />
            <path d="M3 9h18" />
            <path d="M3 15h18" />
            <path d="M9 3v18" />
            <path d="M15 3v18" />
        </svg>
    );
}

export function SettingsIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
            <circle cx="12" cy="12" r="3" />
        </svg>
    );
}

export function BarChartIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <line x1="6" x2="6" y1="7" y2="18" />
            <line x1="4" x2="6" y1="11" y2="11" />
            <line x1="6" x2="8" y1="15" y2="15" />
            <line x1="12" x2="12" y1="4" y2="16" />
            <line x1="10" x2="12" y1="12" y2="12" />
            <line x1="12" x2="14" y1="7" y2="7" />
            <line x1="18" x2="18" y1="8" y2="20" />
            <line x1="16" x2="18" y1="11" y2="11" />
            <line x1="18" x2="20" y1="16" y2="16" />
        </svg>
    );
}

export function CrosshairIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="12" cy="12" r="9" />
            <line x1="22" x2="18" y1="12" y2="12" />
            <line x1="6" x2="2" y1="12" y2="12" />
            <line x1="12" x2="12" y1="6" y2="2" />
            <line x1="12" x2="12" y1="22" y2="18" />
        </svg>
    );
}

export function AppGridIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="5" height="5" x="3" y="3" rx="1" />
            <rect width="5" height="5" x="10" y="3" rx="1" />
            <rect width="5" height="5" x="17" y="3" rx="1" />
            <rect width="5" height="5" x="3" y="10" rx="1" />
            <rect width="5" height="5" x="10" y="10" rx="1" />
            <rect width="5" height="5" x="17" y="10" rx="1" />
            <rect width="5" height="5" x="3" y="17" rx="1" />
            <rect width="5" height="5" x="10" y="17" rx="1" />
            <rect width="5" height="5" x="17" y="17" rx="1" />
        </svg>
    );
}

export function ChevronRightIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="m9 18 6-6-6-6" />
        </svg>
    );
}

export function LineChartIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M3 17 9 11 13 15 21 7" />
        </svg>
    );
}

export function AreaChartIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M3 17 9 11 13 15 21 7v12H3z" fill="currentColor" fillOpacity="0.16" />
            <path d="M3 17 9 11 13 15 21 7" />
        </svg>
    );
}

export function BaselineChartIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M3 12h18" strokeDasharray="2 2" />
            <path d="M3 15 7 9 12 14 17 6 21 11" />
        </svg>
    );
}

export function MoreHorizontalIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="12" cy="12" r="1" fill="currentColor" />
            <circle cx="19" cy="12" r="1" fill="currentColor" />
            <circle cx="5" cy="12" r="1" fill="currentColor" />
        </svg>
    );
}

export function ListIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <line x1="8" x2="21" y1="6" y2="6" />
            <line x1="8" x2="21" y1="12" y2="12" />
            <line x1="8" x2="21" y1="18" y2="18" />
            <line x1="3" x2="3.01" y1="6" y2="6" />
            <line x1="3" x2="3.01" y1="12" y2="12" />
            <line x1="3" x2="3.01" y1="18" y2="18" />
        </svg>
    );
}

export function PanelRightIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="18" height="18" x="3" y="3" rx="2" />
            <path d="M15 3v18" />
        </svg>
    );
}

export function PanelRightCloseIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="18" height="18" x="3" y="3" rx="2" />
            <path d="M15 3v18" />
            <path d="m8 9 3 3-3 3" />
        </svg>
    );
}

export function TrendingUpIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <polyline points="22 7 13.5 15.5 8.5 10.5 2 17" />
            <polyline points="16 7 22 7 22 13" />
        </svg>
    );
}

export function FlameIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z" />
        </svg>
    );
}

export function TrendlineIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="5" cy="18" r="2" />
            <circle cx="19" cy="6" r="2" />
            <path d="M6.5 16.5 17.5 7.5" />
        </svg>
    );
}

export function RayIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <circle cx="5" cy="18" r="2" />
            <path d="M6.5 16.5 21 4" />
            <polyline points="15 4 21 4 21 10" />
        </svg>
    );
}

export function HorizontalLineIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <line x1="3" x2="21" y1="12" y2="12" />
            <circle cx="12" cy="12" r="2" fill="currentColor" />
        </svg>
    );
}

export function VerticalLineIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <line x1="12" x2="12" y1="3" y2="21" />
            <circle cx="12" cy="12" r="2" fill="currentColor" />
        </svg>
    );
}

export function FibIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <line x1="3" x2="21" y1="5" y2="5" />
            <line x1="3" x2="21" y1="10" y2="10" strokeDasharray="3 2" />
            <line x1="3" x2="21" y1="14.5" y2="14.5" strokeDasharray="3 2" />
            <line x1="3" x2="21" y1="19" y2="19" />
            <circle cx="7" cy="5" r="1.5" fill="currentColor" />
            <circle cx="17" cy="19" r="1.5" fill="currentColor" />
        </svg>
    );
}

export function RectangleIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="16" height="12" x="4" y="6" rx="1.5" />
            <circle cx="4" cy="6" r="1.5" fill="currentColor" />
            <circle cx="20" cy="18" r="1.5" fill="currentColor" />
        </svg>
    );
}

export function LongPositionIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="16" height="6" x="4" y="4" rx="1" fill="currentColor" fillOpacity="0.18" />
            <rect width="16" height="5" x="4" y="15" rx="1" />
            <line x1="3" x2="21" y1="12.5" y2="12.5" />
        </svg>
    );
}

export function ShortPositionIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="16" height="5" x="4" y="4" rx="1" />
            <rect width="16" height="6" x="4" y="14" rx="1" fill="currentColor" fillOpacity="0.18" />
            <line x1="3" x2="21" y1="11.5" y2="11.5" />
        </svg>
    );
}

export function RulerIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M21.3 15.3a2.4 2.4 0 0 1 0 3.4l-2.6 2.6a2.4 2.4 0 0 1-3.4 0L2.7 8.7a2.41 2.41 0 0 1 0-3.4l2.6-2.6a2.41 2.41 0 0 1 3.4 0Z" />
            <path d="m14.5 12.5 2-2" />
            <path d="m11.5 9.5 2-2" />
            <path d="m8.5 6.5 2-2" />
            <path d="m17.5 15.5 2-2" />
        </svg>
    );
}

export function TypeTextIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <polyline points="4 7 4 4 20 4 20 7" />
            <line x1="9" x2="15" y1="20" y2="20" />
            <line x1="12" x2="12" y1="4" y2="20" />
        </svg>
    );
}

export function UnlockIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="18" height="11" x="3" y="11" rx="2" ry="2" />
            <path d="M7 11V7a5 5 0 0 1 9.9-1" />
        </svg>
    );
}

export function UndoIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M3 7v6h6" />
            <path d="M21 17a9 9 0 0 0-9-9 9 9 0 0 0-6 2.3L3 13" />
        </svg>
    );
}

export function RedoIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M21 7v6h-6" />
            <path d="M3 17a9 9 0 0 1 9-9 9 9 0 0 1 6 2.3l3 2.7" />
        </svg>
    );
}

export function PencilIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z" />
            <path d="m15 5 4 4" />
        </svg>
    );
}

export function BellIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9" />
            <path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
        </svg>
    );
}

export function RewindIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <polygon points="11 19 2 12 11 5 11 19" />
            <polygon points="22 19 13 12 22 5 22 19" />
        </svg>
    );
}

export function PlayIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <polygon points="6 3 20 12 6 21 6 3" />
        </svg>
    );
}

export function PauseIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <rect width="4" height="16" x="6" y="4" rx="1" />
            <rect width="4" height="16" x="14" y="4" rx="1" />
        </svg>
    );
}

export function SkipForwardIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <polygon points="5 4 15 12 5 20 5 4" />
            <line x1="19" x2="19" y1="5" y2="19" />
        </svg>
    );
}

export function ZapIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z" />
        </svg>
    );
}

export function DatabaseIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <ellipse cx="12" cy="5" rx="9" ry="3" />
            <path d="M3 5v14a9 3 0 0 0 18 0V5" />
            <path d="M3 12a9 3 0 0 0 18 0" />
        </svg>
    );
}

export function ExternalLinkIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M15 3h6v6" />
            <path d="M10 14 21 3" />
            <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />
        </svg>
    );
}

export function RefreshCwIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" />
            <path d="M21 3v5h-5" />
            <path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" />
            <path d="M8 16H3v5" />
        </svg>
    );
}

export function TrendingDownIcon(props: IconProps) {
    return (
        <svg {...baseProps} {...props}>
            <polyline points="22 17 13.5 8.5 8.5 13.5 2 7" />
            <polyline points="16 17 22 17 22 11" />
        </svg>
    );
}
