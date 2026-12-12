# Obsidian Nebula Design System (`DESIGN.md`)

> **Version**: 1.0.0
> **Architecture**: Domain-Agnostic Dark Analytical & Operational Web Interface System
> **Target Stack**: CSS Custom Properties + Tailwind CSS v4 (`@theme`) / v3 Compatible, React 19, TypeScript
> **Accessibility Baseline**: WCAG 2.2 Level AA (4.5:1 normal text, 3:1 large text & UI controls)

---

## 1. Design Philosophy & Visual Direction

### Core Aesthetic Identity: "Obsidian Nebula"
This design system defines a high-contrast, dark-first interface language built for dense analytical dashboards, operational consoles, and modular SaaS applications. It pairs near-black obsidian foundations with deep navy-charcoal translucent surfaces, hairline borders, and restrained cosmic violet-lavender accents.

Visual energy is never sprayed across the canvas. Instead, the interface relies on **structural quietness** (flat dark navigation chrome and low-noise containers) punctuated by **localized luminance**: soft radial ambient washes tucked into card corners, crisp squircle icon badges, and glowing active data nodes.

### Visual Signatures
- **Layered Obsidian Depth**: Five distinct luminance tiers separate navigation chrome, main canvas, modular bento cards, elevated controls, and floating glassmorphic overlays without muddy drop shadows.
- **Localized Ambient Glows**: Subtle radial color washes (`10%` to `26%` peak opacity) anchor semantic KPI cards and featured nebula cards while keeping text zones dark and legible.
- **Hairline Precision**: `1px` low-opacity white borders (`rgba(255, 255, 255, 0.06)` to `0.12`) define container edges cleanly in dark environments.
- **Selective Glassmorphism**: Backdrop blur (`12px` to `16px`) is reserved strictly for floating overlays (tooltips, popovers, modal dialogs, active navigation pills) and never applied to scrolling data tables or dense text surfaces.
- **Optical Data Clarity**: Large tabular figures, thin smooth cubic-bezier charts, floating rounded table header bars, and high-contrast squircle icon containers establish instant visual hierarchy.

---

## 2. Design Principles

1. **Function Over Decoration**
   Ambient glows, gradients, and glass surfaces exist to clarify hierarchy and focus attention. If any visual effect degrades text contrast below WCAG 2.2 AA or slows scanning, remove the effect.
2. **Dark-First Luminance Discipline**
   Build depth through subtle surface luminance stepping and `1px` borders rather than heavy black shadows. Reserve pure white (`#FFFFFF`) only for peak focal points (active chart markers, primary figures, high-emphasis icons).
3. **Color Carries Meaning**
   Neutral cool-grays build 90% of the structural UI. Chromatic hues (violet, emerald, crimson, amber, cyan) are reserved for primary brand actions, active states, and semantic feedback.
4. **Concentric Spatial Harmony**
   Every nested rounded container obeys the concentric radius rule (`child_radius <= parent_radius - padding`) and sits on a strict `4px` / `8px` spatial grid.
5. **Chrome Stability & Zero Layout Shift**
   Persistent chrome (sidebar, top header, search bar, status regions) maintains constant dimensions across all states. Dynamic values use `tabular-nums` so live updates never cause horizontal jitter.
6. **Accessible by Default**
   Native semantic HTML precedes custom ARIA. Every interactive control has a `>= 44x44px` touch target on touch viewports, a visible `focus-visible` ring, and redundant semantic cues (icon + label, never color alone).

---

## 3. Color Palette

All interface colors map to semantic tokens. Raw hex values must never be hardcoded directly inside components.

### 3.1 Core Surfaces & Backgrounds

| Token | Role | HEX / RGBA | Usage |
| :--- | :--- | :--- | :--- |
| `--color-bg-void` | Level 0 Sidebar / Shell | `#07080C` | Fixed sidebar rail, deep frame background |
| `--color-bg-canvas` | Level 1 App Canvas | `#0B0C10` | Main scrollable application workspace |
| `--color-bg-surface` | Level 2 Standard Card | `#12131A` | Primary bento cards, data containers |
| `--color-bg-surface-alt` | Level 2 Inset / Header Strip | `#181A24` | Table header bar, inset wells, secondary panels |
| `--color-bg-elevated` | Level 3 Interactive Surface | `#1F2130` | Hover rows, active pills, raised buttons, inputs on hover |
| `--color-bg-overlay` | Level 4 Floating Glass | `rgba(24, 24, 38, 0.84)` | Tooltips, popovers, dropdown menus, modals |
| `--color-bg-scrim` | Modal Backdrop | `rgba(5, 6, 10, 0.72)` | Dimming overlay behind dialogs and mobile drawers |

### 3.2 Text & Foreground Hierarchy

| Token | Role | HEX / RGBA | Contrast on `#12131A` | Usage |
| :--- | :--- | :--- | :--- | :--- |
| `--color-text-primary` | Primary Foreground | `#F4F5FA` | `17.2:1` (AAA) | Headings, KPI figures, primary table values, active nav |
| `--color-text-secondary` | Secondary Foreground | `#A0A4B8` | `7.58:1` (AAA) | Body copy, key-value labels, inactive nav items |
| `--color-text-muted` | Muted Foreground | `#7E8299` | `4.94:1` (AA) | Metadata, captions, chart axis labels, placeholders |
| `--color-text-disabled` | Disabled Foreground | `#52566B` | `2.5:1` (Exempt) | Disabled controls and unavailable options only |
| `--color-text-inverse` | Dark Ink on Bright Accent | `#090A0F` | `12.0:1+` on badges | Icons/text inside vibrant squircle badges (emerald, amber, lavender) |

### 3.3 Borders & Dividers

| Token | Role | RGBA Value | Usage |
| :--- | :--- | :--- | :--- |
| `--color-border-subtle` | Hairline Divider | `rgba(255, 255, 255, 0.06)` | Sidebar divider, table row separators, subtle card outline |
| `--color-border-default` | Standard Control Border | `rgba(255, 255, 255, 0.09)` | Default cards, inputs, secondary buttons, icon frames |
| `--color-border-strong` | Hover / Active Border | `rgba(255, 255, 255, 0.16)` | Hovered cards, active nav pill, floating tooltip outline |
| `--color-border-accent` | Brand Emphasis Border | `rgba(167, 139, 250, 0.38)` | Featured card highlight, focused input, active glass pill |

### 3.4 Brand & Primary Accent Scale (Nebula Violet & Lavender)

| Token | HEX | RGBA Equivalent | Usage |
| :--- | :--- | :--- | :--- |
| `--color-accent-50` | `#F5F3FF` | `rgba(245, 243, 255, 1)` | Active chart node core, brightest specular highlight |
| `--color-accent-200` | `#DDD6FE` | `rgba(221, 214, 254, 1)` | Primary chart stroke highlight, soft text accent |
| `--color-accent-300` | `#B8A9FF` | `rgba(184, 169, 255, 1)` | Featured card squircle badge fill, active icon tint |
| `--color-accent-400` | `#9B82FF` | `rgba(155, 130, 255, 1)` | Interactive links, focus ring, primary chart line |
| `--color-accent-500` | `#7C5CFF` | `rgba(124, 92, 255, 1)` | Nebula glow core, active progress track, brand emblem |
| `--color-accent-600` | `#6D4AFF` | `rgba(109, 74, 255, 1)` | Primary CTA button fill (`5.16:1` with `#FFFFFF` text) |
| `--color-accent-700` | `#5B38EB` | `rgba(91, 56, 235, 1)` | Primary CTA button hover/active fill (`6.4:1` with `#FFFFFF`) |
| `--color-accent-subtle` | - | `rgba(124, 92, 255, 0.14)` | Accent badge background, selected row tint |

### 3.5 Semantic Feedback Colors

Each semantic state provides five coordinated tokens: `solid` (squircle badge / indicator), `text` (WCAG AA on dark cards), `bg` (tinted pill fill), `border` (pill stroke), and `glow` (localized ambient wash).

| Semantic Group | Solid (`--*-solid`) | Text (`--*-text`) | Pill BG (`--*-bg`) | Pill Border (`--*-border`) | Ambient Glow (`--*-glow`) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Success (Emerald)** | `#22E58B` | `#34D399` | `rgba(34, 229, 139, 0.12)` | `rgba(34, 229, 139, 0.28)` | `rgba(34, 229, 139, 0.16)` |
| **Danger (Crimson)** | `#F43F5E` | `#FB7185` | `rgba(244, 63, 94, 0.13)` | `rgba(244, 63, 94, 0.30)` | `rgba(244, 63, 94, 0.16)` |
| **Warning (Amber)** | `#FACC15` | `#FBBF24` | `rgba(250, 204, 21, 0.12)` | `rgba(250, 204, 21, 0.28)` | `rgba(250, 204, 21, 0.15)` |
| **Info (Cyan)** | `#38BDF8` | `#67E8F9` | `rgba(56, 189, 248, 0.12)` | `rgba(56, 189, 248, 0.28)` | `rgba(56, 189, 248, 0.14)` |

### 3.6 Verified WCAG 2.2 AA Contrast Pairings

| Foreground | Background | Ratio | Compliance |
| :--- | :--- | :--- | :--- |
| `#F4F5FA` (`text-primary`) | `#0B0C10` (`bg-canvas`) | `18.1:1` | AAA Pass |
| `#F4F5FA` (`text-primary`) | `#12131A` (`bg-surface`) | `17.2:1` | AAA Pass |
| `#A0A4B8` (`text-secondary`) | `#12131A` (`bg-surface`) | `7.58:1` | AAA Pass |
| `#7E8299` (`text-muted`) | `#12131A` (`bg-surface`) | `4.94:1` | AA Pass |
| `#FFFFFF` (Button Label) | `#6D4AFF` (`accent-600`) | `5.16:1` | AA Pass |
| `#090A0F` (`text-inverse`) | `#22E58B` (`success-solid`) | `12.0:1` | AAA Pass |
| `#090A0F` (`text-inverse`) | `#FACC15` (`warning-solid`) | `13.1:1` | AAA Pass |
| `#090A0F` (`text-inverse`) | `#B8A9FF` (`accent-300`) | `9.67:1` | AAA Pass |
| `#090A0F` (`text-inverse`) | `#F43F5E` (`danger-solid`) | `5.44:1` | AA Pass |
| `#34D399` (`success-text`) | `#12131A` (`bg-surface`) | `10.0:1` | AAA Pass |
| `#FB7185` (`danger-text`) | `#12131A` (`bg-surface`) | `6.80:1` | AA+ Pass |
| `#FBBF24` (`warning-text`) | `#12131A` (`bg-surface`) | `10.9:1` | AAA Pass |

---

## 4. Typography System

### 4.1 Font Families
- **Primary UI Sans**: `'Inter', ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif`
- **Data / Code Monospace**: `'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace`

> **Usage Discipline**: Use `Inter` for all headings, navigation, labels, KPI numbers, and body text. Reserve `JetBrains Mono` strictly for aligned tabular IDs, code snippets, hashes, or fixed-column timestamps. Never apply monospace decoratively to headings or eyebrows.

### 4.2 Type Scale

| Token | Size (rem / px) | Weight | Line Height | Letter Spacing | Usage |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `--text-display` | `2rem` (`32px`) | `600` (Semibold) | `1.15` (`37px`) | `-0.03em` | Hero KPI metric figure, primary summary total |
| `--text-kpi` | `1.75rem` (`28px`) | `600` (Semibold) | `1.20` (`34px`) | `-0.025em` | Standard metric card primary value |
| `--text-h1` | `1.5rem` (`24px`) | `600` (Semibold) | `1.25` (`30px`) | `-0.02em` | Top-level page title in header bar |
| `--text-h2` | `1.125rem` (`18px`) | `600` (Semibold) | `1.35` (`24px`) | `-0.015em` | Section heading, modal title, featured metric |
| `--text-h3` | `0.9375rem` (`15px`) | `500` (Medium) | `1.40` (`21px`) | `-0.01em` | Card header title, panel title |
| `--text-body` | `0.875rem` (`14px`) | `400` / `500` | `1.50` (`21px`) | `0em` | Standard UI copy, table cells, form inputs, nav items |
| `--text-sm` | `0.8125rem` (`13px`) | `400` / `500` | `1.45` (`19px`) | `0em` | Key-value rows, secondary labels, table headers |
| `--text-xs` | `0.75rem` (`12px`) | `500` (Medium) | `1.35` (`16px`) | `0.01em` | Status pills, trend badges, timestamps, tooltips |
| `--text-micro` | `0.6875rem` (`11px`) | `500` (Medium) | `1.30` (`14px`) | `0.02em` | Chart axis ticks, compact meta tags (minimum readable floor) |

### 4.3 Numeric Formatting & FOUT Prevention
- **Tabular Figures Mandatory**: Apply `font-variant-numeric: tabular-nums lining-nums;` to all KPI metrics, table numeric columns, percentages, badges, timers, and chart axes so numbers align vertically and update without horizontal jitter.
- **No FOUT / Layout Shift**: Self-host `Inter` as variable WOFF2, preload above-the-fold weights (`400`, `500`, `600`), and pair with metric-adjusted system fallback overrides (`size-adjust`, `ascent-override`) so typography never jumps on load.

---

## 5. Spacing Scale

All layout dimensions, padding, and gaps follow a `4px` base unit (`0.25rem`) with an `8px` structural rhythm.

| Token | Value | Pixels | Primary Application |
| :--- | :--- | :--- | :--- |
| `--space-1` | `0.25rem` | `4px` | Micro icon-to-text gap inside compact pills |
| `--space-2` | `0.5rem` | `8px` | Inline element gap, badge padding (Y), checkbox-to-label |
| `--space-3` | `0.75rem` | `12px` | Card header icon-to-title gap, compact button padding, nav item vertical gap |
| `--space-4` | `1rem` | `16px` | Standard grid gap (mobile/tablet), input horizontal padding, row spacing |
| `--space-5` | `1.25rem` | `20px` | Standard bento grid gap (desktop), standard card internal padding |
| `--space-6` | `1.5rem` | `24px` | Featured card internal padding, main workspace horizontal padding, modal padding |
| `--space-8` | `2rem` | `32px` | Section-to-section vertical separation, generous container margin |
| `--space-10` | `2.5rem` | `40px` | Empty-state vertical breathing room |
| `--space-12` | `3rem` | `48px` | Major layout region separation |

### Structural Spacing Rules
- **Card Padding**: `20px` (`--space-5`) for standard KPI/table cards; `24px` (`--space-6`) for featured chart and modal containers.
- **Bento Grid Gutter**: `16px` (`--space-4`) on `< 1280px`; `20px` (`--space-5`) on `>= 1280px`.
- **Sidebar Internal Padding**: `16px` horizontal, `20px` top/bottom; navigation item height `40px` (`44px` on touch devices) with `4px` vertical spacing between items.

---

## 6. Border Radius System

Corners are smooth and modern without looking cartoonish. Always enforce the **concentric nesting rule**: `child_radius = max(4px, parent_radius - padding)`.

| Token | Value | Usage |
| :--- | :--- | :--- |
| `--radius-xs` | `4px` | Checkboxes, miniature tick markers, inline code tags |
| `--radius-sm` | `8px` | Compact buttons, table row selection highlight, minor dropdown items, small status chips |
| `--radius-md` | `10px` | Squircle icon badges (`36px`), active sidebar nav items, table header strip |
| `--radius-lg` | `12px` | Search inputs, form controls, standard buttons, floating tooltips, `40px` icon badges |
| `--radius-xl` | `16px` | Standard KPI cards, list cards, sub-panels |
| `--radius-2xl` | `20px` | Featured nebula chart cards, data table cards, modal dialogs, drawers |
| `--radius-full` | `9999px` | Trend pills, status pills, circular icon buttons, avatars, active chart nodes |

---

## 7. Shadow, Gradient & Glow System

### 7.1 Elevation Shadows
In dark UIs, drop shadows primarily separate floating overlays from lower layers. Standard cards rely on `1px` borders and surface luminance rather than heavy shadows.

```css
--shadow-none: none;
--shadow-card: 0 1px 2px rgba(0, 0, 0, 0.35), inset 0 1px 0 rgba(255, 255, 255, 0.04);
--shadow-elevated: 0 8px 24px rgba(0, 0, 0, 0.45), inset 0 1px 0 rgba(255, 255, 255, 0.06);
--shadow-floating: 0 16px 40px rgba(0, 0, 0, 0.60), 0 0 0 1px rgba(255, 255, 255, 0.10);
--shadow-glow-accent: 0 0 20px rgba(124, 92, 255, 0.32);
--shadow-glow-node: 0 0 0 4px rgba(167, 139, 250, 0.25), 0 0 14px rgba(167, 139, 250, 0.65);
```

### 7.2 Surface Gradients
- **Standard Card Surface**:
  `linear-gradient(180deg, rgba(255, 255, 255, 0.03) 0%, rgba(255, 255, 255, 0.008) 100%)` layered over `#12131A`.
- **Featured Cosmic Nebula Card**:
  `radial-gradient(ellipse 85% 60% at 50% 105%, rgba(124, 92, 255, 0.26) 0%, rgba(88, 62, 196, 0.09) 48%, rgba(18, 19, 26, 0) 78%), linear-gradient(180deg, #12131C 0%, #0E0F18 100%)`
- **Active Navigation Pill**:
  `linear-gradient(180deg, rgba(255, 255, 255, 0.09) 0%, rgba(255, 255, 255, 0.03) 100%)`
- **Primary Button Surface**:
  `linear-gradient(180deg, #7B5CFF 0%, #6541FA 100%)`

### 7.3 Localized Semantic Ambient Glows
Used strictly inside KPI cards as subtle corner radial washes positioned behind the header icon (`top-left`) or sparkline (`bottom-right`):
- **Success Wash**: `radial-gradient(circle at 12% 18%, rgba(34, 229, 139, 0.14) 0%, transparent 55%)`
- **Danger Wash**: `radial-gradient(circle at 12% 18%, rgba(244, 63, 94, 0.14) 0%, transparent 55%)`
- **Warning Wash**: `radial-gradient(circle at 12% 18%, rgba(250, 204, 21, 0.13) 0%, transparent 55%)`
- **Info Wash**: `radial-gradient(circle at 12% 18%, rgba(56, 189, 248, 0.13) 0%, transparent 55%)`
- **Nebula Corner Wash**: `radial-gradient(circle at 85% 95%, rgba(124, 92, 255, 0.24) 0%, transparent 62%)`

### 7.4 Glassmorphism & Guardrails
- **Glass Token**: `background: rgba(24, 24, 38, 0.80); backdrop-filter: blur(12px) saturate(130%); border: 1px solid rgba(255, 255, 255, 0.12);`
- **Strict Guardrails**:
  1. Never stack more than **one** ambient glow per standard card, and cap glow peak opacity at `0.16` (semantic cards) or `0.26` (nebula floor behind charts).
  2. Never place neon glow shadows directly behind body paragraphs or data tables.
  3. Restrict `backdrop-filter: blur()` to Level 4 overlays (tooltips, popovers, dialogs, sticky mobile nav) to preserve 60fps scrolling performance.

---

## 8. Surface & Elevation System

| Level | Name | Background Token | Border | Shadow | Blur | Example Components |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Level 0** | Void / Chrome | `#07080C` (`--color-bg-void`) | `1px` right hairline (`0.06`) | None | None | Fixed sidebar rail, shell outer frame |
| **Level 1** | App Canvas | `#0B0C10` (`--color-bg-canvas`) | None | None | None | Main scrollable dashboard workspace |
| **Level 2** | Standard Card | `#12131A` (`--color-bg-surface`) | `1px` (`0.07` to `0.09`) | `--shadow-card` | None | KPI cards, chart cards, info lists, table cards |
| **Level 3** | Elevated / Interactive | `#181A24` / `#1F2130` (`--color-bg-elevated`) | `1px` (`0.10` to `0.14`) | `--shadow-elevated` | Optional `8px` | Active nav item, table header strip, search input, buttons |
| **Level 4** | Floating Overlay | `rgba(24, 24, 38, 0.84)` (`--color-bg-overlay`) | `1px` (`0.14` to `0.24`) | `--shadow-floating` | `12px` to `16px` | Tooltips, chart callouts, dropdown menus, modals, drawers |

---

## 9. Layout & Grid System

### 9.1 Application Shell Dimensions
- **Sidebar Width (Desktop)**: `240px` fixed (`220px` minimum, `260px` maximum). Collapsible to `72px` icon rail or off-canvas drawer on `< 1024px`.
- **Top Header Bar Height**: `72px` fixed (`64px` on mobile), sticky or pinned within the main column. Never wraps onto two lines.
- **Main Content Area**: Flexible fluid width (`flex: 1; min-width: 0;`), maximum readable container width `1440px` centered on ultrawide monitors (`>= 1600px`), `24px` horizontal padding on desktop (`16px` on mobile).

### 9.2 12-Column Responsive Bento Grid
Use CSS Grid (`display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); gap: 20px;`) for modular dashboard composition:

| Row Archetype | Desktop (`>= 1280px`) | Compact Desktop / Tablet (`768px-1279px`) | Mobile (`< 768px`) |
| :--- | :--- | :--- | :--- |
| **Summary KPI Row (3 cards)** | `col-span-4` x 3 | `col-span-6` (last full-width) or `col-span-4` x 3 | `col-span-12` stacked |
| **Summary KPI Row (4 cards)** | `col-span-3` x 4 | `col-span-6` x 4 (2x2 grid) | `col-span-12` or `col-span-6` |
| **Primary Chart + Side Info** | `col-span-8` + `col-span-4` | `col-span-12` + `col-span-12` | `col-span-12` stacked |
| **Secondary Gauge + Data Table** | `col-span-4` + `col-span-8` | `col-span-12` + `col-span-12` | `col-span-12` stacked |
| **Equal Split Panels** | `col-span-6` + `col-span-6` | `col-span-12` + `col-span-12` | `col-span-12` stacked |

### 9.3 Alignment & Whitespace Rules
- Align all card left edges, inner header icons, and primary titles strictly to the grid column baseline.
- Maintain equal heights for sibling cards within the same bento row (`align-items: stretch`).
- Keep at least `20px` internal whitespace between a card's header strip and its data visualization or metric body.

---

## 10. Component Styling Guidelines

### 10.1 Sidebar Navigation
- **Container**: `#07080C`, width `240px`, right border `1px solid rgba(255, 255, 255, 0.06)`, padding `20px 14px`.
- **Brand Header**: Height `40px`, `12px` icon-to-wordmark gap, bottom margin `24px`.
- **Nav Item (Default)**: Height `40px`, padding `0 12px`, radius `10px`, text `14px` Medium `#A0A4B8`, icon `18px` (`1.5px` stroke) `#7E8299`, gap `12px`.
- **Nav Item (Hover)**: Background `rgba(255, 255, 255, 0.04)`, text `#F4F5FA`, icon `#C4C8DC`.
- **Nav Item (Active / Selected)**: Background `linear-gradient(180deg, rgba(255, 255, 255, 0.09), rgba(255, 255, 255, 0.03))`, border `1px solid rgba(255, 255, 255, 0.12)`, text `#F4F5FA`, icon `#F4F5FA`, optional subtle `2px` inner highlight on top edge.

### 10.2 Top Header & Search Input
- **Layout**: Flex row, `justify-content: space-between; align-items: center; height: 72px;`.
- **Left**: Page title (`24px` Semibold `#F4F5FA`, single line truncated).
- **Right Cluster**: `12px` gap between Search Input, Notification Icon Button (`40px` circle, `rgba(255,255,255,0.04)` fill, `1px` border `rgba(255,255,255,0.09)`), and User Profile Trigger (avatar `36px` circle + 2-line handle/name + chevron).
- **Search Input**: Width `240px` to `300px`, height `40px`, background `#111218`, border `1px solid rgba(255, 255, 255, 0.08)`, radius `12px`, padding `0 38px 0 14px`, placeholder `#7E8299`, right-aligned magnifying glass icon (`16px`).

### 10.3 Metric / KPI Cards
- **Container**: `#12131A` + semantic corner radial glow, radius `18px`, padding `20px`, border `1px solid rgba(255, 255, 255, 0.07)`.
- **Header Row**: Flex row, `align-items: center; justify-content: space-between;`. Left side pairs a `36px x 36px` solid semantic squircle icon badge (`radius: 10px`, `#090A0F` icon) with the metric label (`14px` Medium `#F4F5FA`, `12px` gap). Right side holds a compact tinted trend pill (`height: 24px`, `radius: 9999px`, semantic `bg`/`border`/`text`, triangle arrow + percentage).
- **Body Row**: Flex row, `align-items: flex-end; justify-content: space-between; margin-top: 20px;`. Left side displays the primary figure (`28px` to `32px` Semibold `#F4F5FA`, `tabular-nums`). Right side displays an optional inline sparkline (`width: 110px-130px`, `height: 44px`).

### 10.4 Featured Content / Chart Cards
- **Container**: Featured nebula gradient surface, radius `20px`, padding `24px`, border `1px solid rgba(255, 255, 255, 0.08)`.
- **Header Row**: Left side pairs a `40px x 40px` high-contrast squircle badge (pure white `#FFFFFF` or soft lavender `#B8A9FF` with `#090A0F` icon) + stacked label (`12px` `#A0A4B8`) and primary value (`18px` Semibold `#F4F5FA`, `tabular-nums`). Right side holds secondary summary stats or timeframe selector pills.
- **Chart Canvas**: Minimum height `220px` to `260px`, full card width, generous bottom padding for X-axis labels.

### 10.5 Key-Value Info / Summary Cards
- **Container**: Standard or nebula-tinted card (`radius: 20px`, `padding: 20px-24px`).
- **Header**: `36px` soft lavender squircle badge (`#B8A9FF`) + card title (`15px` Medium `#F4F5FA`).
- **Row Anatomy**: Flex row, `align-items: center; justify-content: space-between; min-height: 40px; padding: 6px 0;`.
  - Left: `28px x 28px` dark muted squircle (`rgba(255,255,255,0.05)`, border `rgba(255,255,255,0.08)`, radius `8px`, `14px` icon) + `10px` gap + label (`13px` `#A0A4B8`).
  - Right: Primary value (`13px` Medium `#F4F5FA`, `tabular-nums`) OR semantic status pill.

### 10.6 Data Tables
- **Outer Card**: `#12131A`, radius `20px`, padding `20px`, border `1px solid rgba(255, 255, 255, 0.07)`.
- **Table Header Bar**: Floating rounded inner bar (`background: #181A24`, `border: 1px solid rgba(255, 255, 255, 0.06)`, `border-radius: 10px`, `height: 42px`). Column titles in `13px` Medium `#E2E5F0`.
- **Table Rows**: Minimum height `48px`, bottom hairline divider `1px solid rgba(255, 255, 255, 0.05)` (none on last row). Cell text `13px` `#C4C8DC`, primary identifiers `#F4F5FA`, numeric columns right-aligned with `tabular-nums`.
- **Row Hover & Selection**: Hover fills row with `rgba(255, 255, 255, 0.03)`. Selected row fills with `rgba(124, 92, 255, 0.10)`.
- **Checkboxes**: `16px x 16px` (`radius: 4px`), border `1.5px solid rgba(255, 255, 255, 0.22)`, transparent fill unchecked; `#6D4AFF` fill + crisp `#FFFFFF` checkmark when checked.
- **Pagination Footer**: Flex row `justify-content: space-between; align-items: center; padding-top: 16px;`. Left shows record count (`12px` `#7E8299`), right shows prev/next + page number buttons (`32px x 32px`, `radius: 8px`).

### 10.7 Buttons

| Variant | Background | Text Color | Border | Hover State |
| :--- | :--- | :--- | :--- | :--- |
| **Primary** | `linear-gradient(180deg, #7B5CFF, #6541FA)` | `#FFFFFF` | `1px solid rgba(255,255,255,0.16)` | `#5B38EB` + `--shadow-glow-accent` |
| **Secondary** | `#181A24` | `#F4F5FA` | `1px solid rgba(255,255,255,0.10)` | `#222534`, border `rgba(255,255,255,0.18)` |
| **Ghost** | `transparent` | `#A0A4B8` | `1px solid transparent` | `rgba(255,255,255,0.06)`, text `#F4F5FA` |
| **Danger** | `rgba(244, 63, 94, 0.14)` | `#FB7185` | `1px solid rgba(244, 63, 94, 0.32)` | `rgba(244, 63, 94, 0.22)`, text `#FDA4AF` |
| **Icon-Only** | `rgba(255, 255, 255, 0.04)` | `#C4C8DC` | `1px solid rgba(255, 255, 255, 0.09)` | `rgba(255, 255, 255, 0.09)`, text `#F4F5FA` |

- **Sizes**: `sm` (`height: 32px`, `px: 12px`, `text: 12px`, `radius: 8px`), `md` (`height: 40px`, `px: 16px`, `text: 14px`, `radius: 10px`), `lg` (`height: 44px`, `px: 20px`, `text: 14px`, `radius: 12px`).

### 10.8 Form Inputs & Selects
- **Container**: Height `40px` (`44px` on mobile), background `#111218`, border `1px solid rgba(255, 255, 255, 0.09)`, radius `10px` to `12px`, text `14px` `#F4F5FA`, placeholder `#7E8299`.
- **Label**: `13px` Medium `#C4C8DC`, bottom margin `6px`.
- **Focus**: Border `#9B82FF`, outer ring `0 0 0 3px rgba(155, 130, 255, 0.24)`.
- **Error**: Border `#F43F5E`, outer ring `0 0 0 3px rgba(244, 63, 94, 0.20)`, helper message `12px` `#FB7185` with alert icon.

### 10.9 Badges & Status Pills
- **Geometry**: Height `24px` (compact) or `28px` (standard), horizontal padding `8px` to `10px`, border radius `6px` (tag chip) or `9999px` (pill), font `12px` Medium, `tabular-nums`.
- **Styling**: Tinted translucent background (`12%` semantic hue), `1px` matching border (`28%` hue), high-contrast text (`--color-*-text`). Always pair icon/symbol + text for status clarity.

### 10.10 Modals & Drawers
- **Backdrop**: `rgba(5, 6, 10, 0.72)` with `backdrop-filter: blur(6px)`.
- **Modal Panel**: Max-width `520px` (standard) or `720px` (wide), background `#14151F`, border `1px solid rgba(255, 255, 255, 0.12)`, radius `20px`, padding `24px`, shadow `--shadow-floating`.
- **Drawer**: Full viewport height, width `320px` to `420px`, `#0D0E15`, inner edge `1px solid rgba(255, 255, 255, 0.10)`.
- **Focus Trap**: Traps `Tab` / `Shift+Tab`, closes on `Escape`, restores focus to trigger element on close.

### 10.11 Tooltips & Popovers
- **Tooltip**: Background `rgba(28, 27, 46, 0.90)`, `backdrop-filter: blur(12px)`, border `1px solid rgba(196, 181, 253, 0.28)`, radius `9999px` (single metric) or `10px` (multi-line), padding `6px 12px`, text `12px` Medium `#F4F5FA`, shadow `--shadow-floating`.
- **Popover**: Background `rgba(20, 21, 32, 0.94)`, `backdrop-filter: blur(16px)`, border `1px solid rgba(255, 255, 255, 0.12)`, radius `14px`, padding `12px`, shadow `--shadow-floating`.

---

## 11. Iconography Guidelines

- **Recommended Library**: `lucide-react` (thin, geometric, consistent optical balance).
- **Stroke Weight**: `1.5px` default for `16px` to `20px` UI icons; `1.75px` for `14px` micro icons and solid-badge inverted icons to preserve legibility.
- **Sizing Scale**:
  - `14px`: Inline badge icons, table cell meta icons, chevrons.
  - `16px`: Input icons, button icons, compact list row icons.
  - `18px`: Sidebar navigation icons, card header icons inside `36px` squircles.
  - `20px`: Featured card header icons (`40px` squircles), topbar action buttons.
  - `24px`: Empty state / modal header focal icons.
- **Squircle Container Spec**:
  - Standard Card Header: `36px x 36px`, `border-radius: 10px`, solid semantic or soft lavender fill, `#090A0F` stroke icon.
  - Featured Card Header: `40px x 40px`, `border-radius: 12px`, `#FFFFFF` or `#B8A9FF` fill, `#090A0F` stroke icon.
  - List Row Prefix: `28px x 28px`, `border-radius: 8px`, `rgba(255, 255, 255, 0.05)` fill, `1px solid rgba(255, 255, 255, 0.08)`, `#A0A4B8` stroke icon.
- **Accessibility**: Decorative icons adjacent to visible text must set `aria-hidden="true"`. Standalone icon-only buttons must provide an explicit `aria-label`.

---

## 12. Chart & Data Visualization Styling

### 12.1 Primary Area & Line Charts
- **Curve Type**: Smooth monotone cubic-bezier (`monotoneX`) preventing artificial overshoot.
- **Stroke**: `1.75px` to `2px` solid or horizontal gradient (`#B8A9FF` -> `#DDD6FE`).
- **Area Fill**: Vertical linear gradient from `rgba(124, 92, 255, 0.32)` at top to `rgba(124, 92, 255, 0.00)` at baseline.
- **Gridlines**: Minimal horizontal dashed reference lines (`1px dashed rgba(255, 255, 255, 0.08)`). Omit vertical gridlines to reduce visual clutter.
- **Axes**: Hide axis domain lines. Tick labels in `11px` to `12px` `#7E8299`, `tabular-nums`.
- **Active Node Marker**: `8px` circle (`#FFFFFF` fill, `2px` `#9B82FF` stroke) with outer luminous halo (`--shadow-glow-node`), paired with a glassmorphic floating pill tooltip offset `12px` above the point.

### 12.2 Inline KPI Sparklines
- **Dimensions**: `100px` to `130px` wide, `40px` to `48px` tall, zero axes or gridlines.
- **Stroke & Fill**: `1.75px` stroke in card semantic solid color (`#22E58B`, `#F43F5E`, or `#FACC15`) with vertical fill fading from `18%` opacity to `0%`.
- **Highlight Point**: Single circular hollow-core marker (`6px` diameter, `#12131A` center, `2px` semantic stroke + subtle glow) marking the latest or peak datum.

### 12.3 Horizontal Tick-Mark Gauge / Scale Track
- **Tick Marks**: Evenly spaced `1px` vertical lines alternating between minor (`10px` tall, `rgba(255, 255, 255, 0.10)`) and major (`18px` tall, `rgba(255, 255, 255, 0.18)`).
- **Track Line**: `2px` horizontal rail centered vertically across the ticks; unfilled segment `rgba(255, 255, 255, 0.12)`, filled segment `linear-gradient(90deg, rgba(124, 92, 255, 0.35), #B8A9FF)`.
- **Thumb & Callout**: `10px` glowing lavender-white node at current value, topped by a dark glassmorphic callout badge (`radius: 8px`, downward pointer caret, `11px` `#F4F5FA` tabular text).

### 12.4 Multi-Series Color Sequence
When plotting multiple series on one chart, assign colors in this perceptual-separation order (always pair with distinct dash patterns or marker shapes for color-blind accessibility):
1. **Series 1 (Primary)**: `#A78BFA` (Nebula Lavender)
2. **Series 2**: `#38BDF8` (Electric Cyan)
3. **Series 3**: `#34D399` (Mint Emerald)
4. **Series 4**: `#FBBF24` (Solar Amber)
5. **Series 5**: `#FB7185` (Coral Crimson)
6. **Series 6**: `#E879F9` (Orchid Magenta)

---

## 13. Interaction States

All state transitions animate only compositor-friendly properties (`background-color`, `border-color`, `color`, `opacity`, `transform`, `box-shadow`).

| State | Visual Specification | Timing & Easing |
| :--- | :--- | :--- |
| **Default** | Base surface token, `--color-border-default`, resting foreground | - |
| **Hover** | Luminance lifts by +1 step (`rgba(255,255,255,0.04-0.06)`), border shifts to `--color-border-strong`, foreground contrast increases (never decreases) | `150ms cubic-bezier(0.2, 0, 0, 1)` |
| **Active / Pressed** | Subtle scale `0.98` on buttons/pills, slightly deeper fill (`-4%` lightness) | `80ms ease-out` |
| **Focus (`focus-visible`)** | Crisp `2px solid #9B82FF` outline with `2px` offset + `0 0 0 4px rgba(155, 130, 255, 0.22)` outer halo. Never remove focus outlines. | `120ms ease-out` |
| **Selected** | Active pill glass gradient OR `rgba(124, 92, 255, 0.14)` fill + `1px solid rgba(167, 139, 250, 0.38)` border + `#F4F5FA` text | `180ms cubic-bezier(0.2, 0, 0, 1)` |
| **Disabled** | `opacity: 0.45`, `--color-text-disabled`, `cursor: not-allowed`, `pointer-events: none` (keep `aria-disabled="true"` when tooltip needed) | Immediate |
| **Loading (Skeleton)** | Dark shimmer gradient (`#181A24` -> `#232636` -> `#181A24`) matching exact final card/row geometry to guarantee `0` CLS | `1.5s linear infinite` |
| **Empty** | Centered subtle `48px` muted squircle icon, `15px` `#F4F5FA` title, `13px` `#A0A4B8` explanation, and 1 clear primary action button | `200ms fade-in` |
| **Error** | Border `#F43F5E`, tinted surface `rgba(244, 63, 94, 0.08)`, `#FB7185` message paired with alert icon and recovery action | `150ms ease-out` |
| **Success** | Border `#22E58B`, tinted surface `rgba(34, 229, 139, 0.08)`, `#34D399` confirmation with check icon; auto-dismiss toasts after `4000ms` | `180ms ease-out` |

---

## 14. Responsive Design Guidelines

### 14.1 Breakpoints

| Tier | Breakpoint | Layout Behavior |
| :--- | :--- | :--- |
| **Mobile** | `< 768px` (`360px` baseline) | Single-column (`12/12`) stack; sidebar becomes slide-over drawer triggered from `64px` top header; `16px` outer padding; `16px` grid gap |
| **Tablet** | `768px` to `1023px` | Collapsible icon rail (`72px`) or slide-over drawer; 2-column bento layout (`6/6`) for KPIs; featured charts and tables span full width (`12/12`) |
| **Compact Desktop** | `1024px` to `1279px` | Fixed `220px` sidebar; 3-column KPI row (`4/4/4`); featured chart + side panel (`8/4` or stacked if dense); `16px` grid gap |
| **Desktop / Wide** | `>= 1280px` | Full `240px` sidebar; full 12-column bento grid (`20px` gap, `24px` workspace padding); max-width `1440px` centered on `>= 1600px` |

### 14.2 Mobile Ergonomics & Overflow Rules
- **Touch Targets**: All interactive controls (buttons, nav links, icon triggers, checkboxes, pagination buttons) must have a minimum hit area of `44px x 44px` on touch viewports (`pointer: coarse`).
- **Safe Area Insets**: Apply `padding-bottom: env(safe-area-inset-bottom)` and `padding-top: env(safe-area-inset-top)` to mobile drawers and sticky bars.
- **Data Tables on Mobile**: Wrap tables in a horizontally scrollable container (`overflow-x: auto; -webkit-overflow-scrolling: touch;`) with a subtle right-edge fade mask, OR switch to stacked key-value record cards below `640px`.
- **Charts on Mobile**: Reduce X-axis tick density (4 to 5 labels max) and support tap-to-inspect tooltips instead of hover-only triggers.

---

## 15. Accessibility Guidelines (WCAG 2.2 AA)

1. **Contrast Compliance**:
   - Normal text (`< 18px` regular / `< 14px` bold): `>= 4.5:1`.
   - Large text (`>= 18px` regular / `>= 14px` bold) & UI component boundaries/icons: `>= 3.0:1`.
   - Never rely on low-opacity white text (`rgba(255,255,255,0.35)`) for readable labels; always use `--color-text-muted` (`#7E8299`, `4.94:1` on `#12131A`).
2. **Keyboard Navigation**:
   - Full `Tab` / `Shift+Tab` traversal in logical visual order.
   - `Arrow` key navigation inside menus, tabs, radio groups, and data grid rows.
   - `Enter` / `Space` activation on custom interactive controls; `Escape` closes popovers, dropdowns, and modals.
   - Include a visually hidden "Skip to main content" link that reveals on `:focus-visible`.
3. **Reduced Motion (`prefers-reduced-motion: reduce`)**:
   - Disable skeleton shimmer movement (render static muted fill), collapse hover transforms, reduce transition durations to `0.01ms`, and freeze any ambient chart/background animations.
4. **Non-Color Semantic Redundancy**:
   - Never communicate status (positive/negative/warning/error) via color alone. Pair trend pills with directional arrows (`up`/`down`), alerts with distinct icons (`check`, `triangle-alert`, `circle-x`), and chart series with distinct labels/markers.
5. **Semantic HTML & ARIA**:
   - Use `<nav aria-label="Primary">`, `<main>`, `<header>`, `<button type="button">`, `<table>` with `<th scope="col">`, and `<dialog>` / Radix UI primitives.
   - Use `aria-live="polite"` for dynamic status toasts and `aria-live="assertive"` for critical form/system errors.
   - Chart containers must expose an accessible summary (`role="img" aria-label="..."` or visually hidden data table fallback).

---

## 16. CSS Variables / Design Tokens

Copy-paste-ready `:root` design token block. Place in your global stylesheet before component styles.

```css
:root {
  color-scheme: dark;

  /* === 1. Surfaces & Elevation === */
  --color-bg-void: #07080c;
  --color-bg-canvas: #0b0c10;
  --color-bg-surface: #12131a;
  --color-bg-surface-alt: #181a24;
  --color-bg-elevated: #1f2130;
  --color-bg-input: #111218;
  --color-bg-overlay: rgba(24, 24, 38, 0.84);
  --color-bg-scrim: rgba(5, 6, 10, 0.72);

  /* === 2. Foreground / Typography === */
  --color-text-primary: #f4f5fa;
  --color-text-secondary: #a0a4b8;
  --color-text-muted: #7e8299;
  --color-text-disabled: #52566b;
  --color-text-inverse: #090a0f;

  /* === 3. Borders & Dividers === */
  --color-border-subtle: rgba(255, 255, 255, 0.06);
  --color-border-default: rgba(255, 255, 255, 0.09);
  --color-border-strong: rgba(255, 255, 255, 0.16);
  --color-border-accent: rgba(167, 139, 250, 0.38);

  /* === 4. Brand Accent (Nebula Violet) === */
  --color-accent-50: #f5f3ff;
  --color-accent-200: #ddd6fe;
  --color-accent-300: #b8a9ff;
  --color-accent-400: #9b82ff;
  --color-accent-500: #7c5cff;
  --color-accent-600: #6d4aff;
  --color-accent-700: #5b38eb;
  --color-accent-subtle: rgba(124, 92, 255, 0.14);

  /* === 5. Semantic Colors === */
  --color-success-solid: #22e58b;
  --color-success-text: #34d399;
  --color-success-bg: rgba(34, 229, 139, 0.12);
  --color-success-border: rgba(34, 229, 139, 0.28);
  --color-success-glow: rgba(34, 229, 139, 0.16);

  --color-danger-solid: #f43f5e;
  --color-danger-text: #fb7185;
  --color-danger-bg: rgba(244, 63, 94, 0.13);
  --color-danger-border: rgba(244, 63, 94, 0.30);
  --color-danger-glow: rgba(244, 63, 94, 0.16);

  --color-warning-solid: #facc15;
  --color-warning-text: #fbbf24;
  --color-warning-bg: rgba(250, 204, 21, 0.12);
  --color-warning-border: rgba(250, 204, 21, 0.28);
  --color-warning-glow: rgba(250, 204, 21, 0.15);

  --color-info-solid: #38bdf8;
  --color-info-text: #67e8f9;
  --color-info-bg: rgba(56, 189, 248, 0.12);
  --color-info-border: rgba(56, 189, 248, 0.28);
  --color-info-glow: rgba(56, 189, 248, 0.14);

  /* === 6. Gradients & Glows === */
  --gradient-card: linear-gradient(180deg, rgba(255, 255, 255, 0.03) 0%, rgba(255, 255, 255, 0.008) 100%);
  --gradient-nebula-card: radial-gradient(ellipse 85% 60% at 50% 105%, rgba(124, 92, 255, 0.26) 0%, rgba(88, 62, 196, 0.09) 48%, rgba(18, 19, 26, 0) 78%), linear-gradient(180deg, #12131c 0%, #0e0f18 100%);
  --gradient-nav-active: linear-gradient(180deg, rgba(255, 255, 255, 0.09) 0%, rgba(255, 255, 255, 0.03) 100%);
  --gradient-btn-primary: linear-gradient(180deg, #7b5cff 0%, #6541fa 100%);
  --gradient-chart-area: linear-gradient(180deg, rgba(124, 92, 255, 0.32) 0%, rgba(124, 92, 255, 0) 100%);

  /* === 7. Shadows & Blur === */
  --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.35), inset 0 1px 0 rgba(255, 255, 255, 0.04);
  --shadow-elevated: 0 8px 24px rgba(0, 0, 0, 0.45), inset 0 1px 0 rgba(255, 255, 255, 0.06);
  --shadow-floating: 0 16px 40px rgba(0, 0, 0, 0.60), 0 0 0 1px rgba(255, 255, 255, 0.10);
  --shadow-glow-accent: 0 0 20px rgba(124, 92, 255, 0.32);
  --shadow-glow-node: 0 0 0 4px rgba(167, 139, 250, 0.25), 0 0 14px rgba(167, 139, 250, 0.65);
  --focus-ring: 0 0 0 2px #0b0c10, 0 0 0 4px #9b82ff;
  --blur-overlay: 12px;
  --blur-popover: 16px;

  /* === 8. Typography === */
  --font-sans: 'Inter', ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
  --font-mono: 'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;

  --text-display: 2rem;
  --text-kpi: 1.75rem;
  --text-h1: 1.5rem;
  --text-h2: 1.125rem;
  --text-h3: 0.9375rem;
  --text-body: 0.875rem;
  --text-sm: 0.8125rem;
  --text-xs: 0.75rem;
  --text-micro: 0.6875rem;

  /* === 9. Spacing === */
  --space-1: 0.25rem;
  --space-2: 0.5rem;
  --space-3: 0.75rem;
  --space-4: 1rem;
  --space-5: 1.25rem;
  --space-6: 1.5rem;
  --space-8: 2rem;
  --space-10: 2.5rem;
  --space-12: 3rem;
  --sidebar-width: 15rem;      /* 240px */
  --topbar-height: 4.5rem;     /* 72px */

  /* === 10. Border Radii === */
  --radius-xs: 4px;
  --radius-sm: 8px;
  --radius-md: 10px;
  --radius-lg: 12px;
  --radius-xl: 16px;
  --radius-2xl: 20px;
  --radius-full: 9999px;

  /* === 11. Z-Index Layers === */
  --z-base: 0;
  --z-sticky: 20;
  --z-sidebar: 30;
  --z-dropdown: 40;
  --z-modal: 50;
  --z-popover: 60;
  --z-tooltip: 70;
  --z-toast: 80;

  /* === 12. Motion & Transitions === */
  --ease-standard: cubic-bezier(0.2, 0, 0, 1);
  --ease-decelerate: cubic-bezier(0, 0, 0.2, 1);
  --duration-fast: 120ms;
  --duration-base: 180ms;
  --duration-slow: 260ms;
}

@media (prefers-reduced-motion: reduce) {
  :root {
    --duration-fast: 0.01ms;
    --duration-base: 0.01ms;
    --duration-slow: 0.01ms;
  }
}
```

---

## 17. Tailwind CSS Configuration Recommendations

### 17.1 Tailwind CSS v4 (CSS-First `@theme` - Installed in This Repository)
This workspace runs **Tailwind CSS `v4.3.3`** via `@tailwindcss/vite`. Define semantic tokens directly in `resources/css/app.css` using `@theme` so utilities like `bg-surface`, `text-muted`, `border-subtle`, `rounded-card`, and `shadow-floating` are generated automatically:

```css
@import 'tailwindcss';

@source '../js';
@source not '../../src';
@source not '../../storage';
@source not '../../target';

@theme {
  /* Typography */
  --font-sans: 'Inter', ui-sans-serif, system-ui, sans-serif;
  --font-mono: 'JetBrains Mono', ui-monospace, SFMono-Regular, monospace;

  /* Surfaces */
  --color-void: #07080c;
  --color-canvas: #0b0c10;
  --color-surface: #12131a;
  --color-surface-alt: #181a24;
  --color-elevated: #1f2130;
  --color-input: #111218;

  /* Text */
  --color-fg-primary: #f4f5fa;
  --color-fg-secondary: #a0a4b8;
  --color-fg-muted: #7e8299;
  --color-fg-disabled: #52566b;
  --color-fg-inverse: #090a0f;

  /* Brand Accent */
  --color-accent-300: #b8a9ff;
  --color-accent-400: #9b82ff;
  --color-accent-500: #7c5cff;
  --color-accent-600: #6d4aff;
  --color-accent-700: #5b38eb;

  /* Semantic */
  --color-success: #22e58b;
  --color-success-text: #34d399;
  --color-danger: #f43f5e;
  --color-danger-text: #fb7185;
  --color-warning: #facc15;
  --color-warning-text: #fbbf24;
  --color-info: #38bdf8;
  --color-info-text: #67e8f9;

  /* Radii */
  --radius-badge: 10px;
  --radius-control: 12px;
  --radius-card: 18px;
  --radius-panel: 20px;

  /* Shadows */
  --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.35), inset 0 1px 0 rgba(255, 255, 255, 0.04);
  --shadow-elevated: 0 8px 24px rgba(0, 0, 0, 0.45), inset 0 1px 0 rgba(255, 255, 255, 0.06);
  --shadow-floating: 0 16px 40px rgba(0, 0, 0, 0.60), 0 0 0 1px rgba(255, 255, 255, 0.10);
  --shadow-glow-accent: 0 0 20px rgba(124, 92, 255, 0.32);
}
```

### 17.2 Reusable Utility Recipes (`@layer components`)
Add these composable patterns to `resources/css/app.css` to enforce visual consistency across components:

```css
@layer components {
  .obsidian-card {
    background-color: var(--color-bg-surface);
    background-image: var(--gradient-card);
    border: 1px solid var(--color-border-subtle);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-card);
  }

  .nebula-card {
    background-image: var(--gradient-nebula-card);
    border: 1px solid var(--color-border-default);
    border-radius: var(--radius-2xl);
    box-shadow: var(--shadow-card);
  }

  .glass-overlay {
    background-color: var(--color-bg-overlay);
    backdrop-filter: blur(var(--blur-overlay)) saturate(130%);
    border: 1px solid var(--color-border-strong);
    box-shadow: var(--shadow-floating);
  }

  .tabular-metric {
    font-variant-numeric: tabular-nums lining-nums;
    letter-spacing: -0.025em;
  }
}
```

### 17.3 Tailwind CSS v3 Portability Reference (`tailwind.config.ts`)
For projects still running Tailwind v3, map the exact same tokens under `theme.extend`:

```ts
import type { Config } from 'tailwindcss';

const config: Config = {
  darkMode: 'class',
  theme: {
    extend: {
      fontFamily: {
        sans: ['Inter', 'ui-sans-serif', 'system-ui', 'sans-serif'],
        mono: ['JetBrains Mono', 'ui-monospace', 'SFMono-Regular', 'monospace'],
      },
      colors: {
        void: '#07080c',
        canvas: '#0b0c10',
        surface: { DEFAULT: '#12131a', alt: '#181a24', elevated: '#1f2130' },
        fg: { primary: '#f4f5fa', secondary: '#a0a4b8', muted: '#7e8299', inverse: '#090a0f' },
        accent: { 300: '#b8a9ff', 400: '#9b82ff', 500: '#7c5cff', 600: '#6d4aff', 700: '#5b38eb' },
        success: { DEFAULT: '#22e58b', text: '#34d399' },
        danger: { DEFAULT: '#f43f5e', text: '#fb7185' },
        warning: { DEFAULT: '#facc15', text: '#fbbf24' },
        info: { DEFAULT: '#38bdf8', text: '#67e8f9' },
      },
      borderRadius: {
        badge: '10px',
        control: '12px',
        card: '18px',
        panel: '20px',
      },
    },
  },
};

export default config;
```

---

## 18. Obsidian Pro Charting Terminal (`/chart`)

> **Note:** `DESIGN.md` already defines Sections 1-17 for the core Obsidian Nebula system; this extension appends the specialized layout geometry, responsive rules, and canvas color tokens implemented for the `/chart` workspace (`resources/js/pages/Chart/Index.tsx` and `resources/js/layouts/TerminalShell.tsx`).

### 18.1 Full-Viewport `TerminalShell` Geometry (`100dvh`)
The `/chart` route swaps `AppShell` for `TerminalShell` (`h-dvh w-screen flex-col overflow-hidden bg-void`) to eliminate page scrolling and maximize chart canvas real estate:

| Region | Component | Desktop Dimensions (`>= md`) | Surface & Border | Role |
| :--- | :--- | :--- | :--- | :--- |
| **Top Bar** | `TopToolbar` | Height `48px` (`h-12`), full width | `bg-surface` (`#12131a`), bottom `1px` `rgba(255,255,255,0.06)` | App drawer trigger, symbol search (`/`), timeframe strip (`1m`..`1w`), 7 chart styles, indicators, alerts, replay, settings, layouts, PNG screenshot, fullscreen, WS status pill |
| **Left Rail** | `LeftDrawingRail` | Width `44px` (`w-11`), full main height | `bg-surface` (`#12131a`), right `1px` `rgba(255,255,255,0.06)` | 11 drawing tools (`select`, 9 persisted primitives, `ruler`), Magnet, Lock All, Hide All, Undo/Redo, Clear All |
| **Main Canvas** | `TradingChart` | Fluid (`flex-1 min-w-0 h-full`) | `bg-canvas` (`#0b0c10`) | `lightweight-charts` canvas, OHLCV + countdown HUD, interactive indicator legend, floating `DrawingToolbar` & `ReplayControlBar` |
| **Right Dock** | `RightPanel` | Collapsible `300px` (`md-lg`) / `320px` (`xl+`) + fixed `40px` (`w-10`) rail | `bg-surface` (`#12131a`), left `1px` `rgba(255,255,255,0.06)` | Tabbed Watchlist + `SymbolDetailsCard` + `AlertsPanel`; 40px rail holds Watchlist, Symbol Details, and Price Alerts triggers (with active badge) |
| **Bottom Bar** | `BottomBar` | Height `32px` (`h-8`), full width | `bg-surface` (`#12131a`), top `1px` `rgba(255,255,255,0.06)` | Quick date range presets (`1D`..`All`), live UTC/locale clock + timezone popover, `%` / `log` / `auto` scale toggles |

### 18.2 Responsive Mobile Behavior (`< md` / `< sm`)
- **TopToolbar (`< md`):** Timeframes collapse into a compact dropdown for all 10 intervals; secondary controls move into a **Tools Bottom Sheet** (`fixed inset-x-2 bottom-2 z-50 max-h-[82dvh] rounded-2xl bg-surface`, triggered by `MoreHorizontalIcon`) containing the 3-column Chart Style grid, Chart Settings toggles, Saved Layouts manager, and Quick Actions (`Price Alert`, `Bar Replay`, `Screenshot PNG`, `Fullscreen`).
- **LeftDrawingRail (`< md`):** The 44px rail hides and switches to a floating `36px x 36px` circular trigger (`fixed bottom-10 left-2 z-20 glass-overlay`) opening a `232px` 5-column drawing palette (`bottom-20 left-2`).
- **RightPanel (`< md`):** The docked panel and 40px rail collapse into a slide-over right drawer (`w-[300px] max-w-[90vw] z-50`) with a `44px` tabbed header (`Watchlist`, `Details`, `Alerts`) over a `rgba(5, 6, 10, 0.72)` scrim.
- **BottomBar (`< sm`):** Inline date range presets collapse into a **`Range`** popover trigger (`w-56` 4-column grid), and the live clock displays a compact `HH:MM UTC+...` label without seconds.
- **App Navigation Drawer:** `TerminalShell` mounts an on-demand `272px` (`max-w-[85vw]`) slide-over drawer (`bg-void`, `Escape` / scrim dismissible) linking `/dashboard`, `/chart`, `/risk`, `/credentials`, and `/profile`.

### 18.3 Chart, Indicator & Drawing Color Tokens
All chart canvas, indicator, alert, and drawing colors align with the Obsidian Nebula semantic palette:

| Surface / Element | Hex / RGBA Token | Usage |
| :--- | :--- | :--- |
| **Chart Background & Text** | `#0B0C10` / `#A0A4B8` | `TradingChart` solid canvas & axis text (`Inter` 11px) |
| **Gridlines & Pane Separators** | `rgba(255, 255, 255, 0.05)` / `0.08` | Optional gridlines (`showGrid`) and multi-pane divider (hover `rgba(124, 92, 255, 0.40)`) |
| **Crosshair Line & Label** | `rgba(155, 130, 255, 0.45)` / `#1F2130` | Normal & magnet crosshair lines and axis badge backgrounds |
| **Bullish / Bearish Series** | `#22E58B` / `#F43F5E` | Candlestick, Hollow Candle border/wick, OHLC Bar, Baseline top/bottom |
| **Volume Histogram** | `rgba(34, 229, 139, 0.26)` / `rgba(244, 63, 94, 0.26)` | Up/down volume bars pinned to bottom 20% (`scaleMargins.top = 0.8`) |
| **Line & Area Series** | `#9B82FF` / `rgba(124, 92, 255, 0.30)` -> `0.0` | Line stroke (`2px`) and Area vertical gradient fill |
| **HUD & Floating Overlays** | `rgba(11, 12, 16, 0.78)` / `.glass-overlay` | OHLCV HUD (`0.78`), legend chips (`0.72`), `DrawingToolbar`, `ReplayControlBar`, alert toasts |
| **Drawing Palette (`DRAWING_COLOR_PALETTE`)** | `#9B82FF`, `#22E58B`, `#F43F5E`, `#FACC15`, `#38BDF8`, `#F4F5FA` | Trendline/Ray/Fib/Rect/Ruler (`#9B82FF`/`#38BDF8`), HLine (`#FACC15`), Long/Short zones (`#22E58B`/`#F43F5E`), Text (`#F4F5FA`), Fib `0.618` golden level (`#FACC15`) |
| **Price Alert Chart Lines** | `#22E58B` / `#F43F5E` / `#FACC15` | Dashed `createPriceLine` (`crossing_up`, `crossing_down`, `crossing`) |
| **Watchlist Color Badges** | `#9b82ff`, `#22e58b`, `#f43f5e`, `#facc15`, `#38bdf8` | `violet`, `emerald`, `rose`, `amber`, `sky` list indicators |
