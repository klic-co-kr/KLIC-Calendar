//! 테마 시스템 — KLIC-Todak 정본 포트(`src/lib/themes/presets.ts`·
//! `component-presets.ts`·`stores/appearance.svelte.ts`·`app.css`·`DESIGN.md`).
//!
//! 층위(정본 app.css 4층 구조를 앱 변수명에 맞춰 옮김):
//! 1. **프리미티브** `--p-*` — 활성 팔레트 17색 원값(디자인 테마·컬러 테마·
//!    다크 기본 팔레트 중 하나). 정본 `ColorTheme['colors']`와 1:1.
//! 2. **시맨틱** — 앱 CSS가 쓰는 이름(`--bg`·`--surface*`·`--line`·`--ink`·
//!    `--dim`·`--accent*`·`--on-accent`·`--success`… ). 프리미티브에서 파생.
//! 3. **토큰** — `--radius*`·`--shadow-*`·`--font-*`·모션(디자인 테마 소유).
//! 4. **컴포넌트 프리셋** — 정본 `html[data-design-theme]` 레이어의
//!    `--theme-*` 변수(앱 배경·카드·모달·팝오버·툴바·표 머리·행 호버·폼·탭·
//!    배지·오늘 칸·차트·모션). 앱 CSS는 이 변수만 참조한다.
//!
//! 우선순위(정본 DESIGN.md §14): 컬러 테마(전체 팔레트 덮어쓰기) > 강조색 >
//! 디자인 테마. 컬러 테마가 켜져도 디자인 테마의 비색 성격(radius·shadow·
//! 프리셋 모션)은 유지된다. 다크 모드에서 디자인 테마는 라이트 팔레트를
//! 강요하지 않는다 — 색은 정본 `.dark` 기본 팔레트, 비색 토큰만 테마 것.
//! `system` 모드는 `prefers-color-scheme` 미디어 쿼리로 라이트/다크 두
//! 블록을 함께 낸다(OS 전환 즉시 반영, JS 불필요).

use crate::state::SettingsValues;

// ───────────────────────────── 프리미티브 표 ─────────────────────────────

/// 정본 `ColorTheme['colors']` 17색(verbatim 문자열).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ThemeColors {
    pub bg_primary: &'static str,
    pub bg_secondary: &'static str,
    pub bg_tertiary: &'static str,
    pub bg_hover: &'static str,
    pub text_primary: &'static str,
    pub text_secondary: &'static str,
    pub text_muted: &'static str,
    pub text_disabled: &'static str,
    pub accent: &'static str,
    pub accent_hover: &'static str,
    pub accent_light: &'static str,
    pub success: &'static str,
    pub warning: &'static str,
    pub error: &'static str,
    pub info: &'static str,
    pub border_default: &'static str,
    pub border_hover: &'static str,
}

/// 정본 `DesignTheme` 1행 — 색 + radius·shadow 6단 + 기본 글꼴·설명.
pub(crate) struct DesignThemeTokens {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// 정본 componentPresetId(component-presets.ts).
    pub preset: &'static str,
    pub colors: ThemeColors,
    pub radius: &'static str,
    pub shadow_xs: &'static str,
    pub shadow_sm: &'static str,
    pub shadow_base: &'static str,
    pub shadow_md: &'static str,
    pub shadow_lg: &'static str,
    pub shadow_xl: &'static str,
    /// 정본 DESIGN_THEME_DEFAULT_FONTS.
    pub default_font: &'static str,
}

const DEFAULT_THEME: DesignThemeTokens = DesignThemeTokens {
    id: "default",
    name: "Default",
    description: "기본 행정형 테마",
    preset: "default-system",
    colors: ThemeColors {
        bg_primary: "#ffffff",
        bg_secondary: "#f8f9fa",
        bg_tertiary: "#e9ecef",
        bg_hover: "#dee2e6",
        text_primary: "#212529",
        text_secondary: "#495057",
        text_muted: "#6c757d",
        text_disabled: "#adb5bd",
        accent: "#004494",
        accent_hover: "#003A8A",
        accent_light: "rgba(74,144,226,0.15)",
        success: "#28A745",
        warning: "#FFC107",
        error: "#DC3545",
        info: "#17A2B8",
        border_default: "#DEE2E6",
        border_hover: "#80BDFF",
    },
    radius: "6px",
    shadow_xs: "0 1px 2px 0 rgba(0, 0, 0, 0.05)",
    shadow_sm: "0 1px 3px 0 rgba(0, 0, 0, 0.1), 0 1px 2px 0 rgba(0, 0, 0, 0.06)",
    shadow_base: "0 4px 6px -1px rgba(0, 0, 0, 0.1), 0 2px 4px -1px rgba(0, 0, 0, 0.06)",
    shadow_md: "0 10px 15px -3px rgba(0, 0, 0, 0.1), 0 4px 6px -2px rgba(0, 0, 0, 0.05)",
    shadow_lg: "0 20px 25px -5px rgba(0, 0, 0, 0.1), 0 10px 10px -5px rgba(0, 0, 0, 0.04)",
    shadow_xl: "0 25px 50px -12px rgba(0, 0, 0, 0.25)",
    default_font: "Pretendard GOV",
};

const TOSS_THEME: DesignThemeTokens = DesignThemeTokens {
    id: "toss",
    name: "Toss",
    description: "명확한 액션과 선명한 블루",
    preset: "toss-dynamic",
    colors: ThemeColors {
        bg_primary: "#ffffff",
        bg_secondary: "#f9fafb",
        bg_tertiary: "#f2f4f6",
        bg_hover: "#e5e8eb",
        text_primary: "#191f28",
        text_secondary: "#4e5968",
        text_muted: "#8b95a1",
        text_disabled: "#b0b8c1",
        accent: "#3182f6",
        accent_hover: "#2272eb",
        accent_light: "#e8f3ff",
        success: "#03b26c",
        warning: "#fe9800",
        error: "#f04452",
        info: "#18a5a5",
        border_default: "#e5e8eb",
        border_hover: "#3182f6",
    },
    radius: "12px",
    shadow_xs: "0 1px 3px rgba(0, 0, 0, 0.06)",
    shadow_sm: "0 1px 3px rgba(0, 0, 0, 0.06)",
    shadow_base: "0 2px 8px rgba(0, 0, 0, 0.08)",
    shadow_md: "0 4px 12px rgba(0, 0, 0, 0.1)",
    shadow_lg: "0 8px 24px rgba(0, 0, 0, 0.12)",
    shadow_xl: "0 12px 32px rgba(0, 0, 0, 0.16)",
    default_font: "Spoqa Han Sans Neo",
};

const NOTION_THEME: DesignThemeTokens = DesignThemeTokens {
    id: "notion",
    name: "Notion",
    description: "따뜻한 문서형 인터페이스",
    preset: "notion-calm",
    colors: ThemeColors {
        bg_primary: "#ffffff",
        bg_secondary: "#f6f5f4",
        bg_tertiary: "#ebe9e6",
        bg_hover: "#dfddd9",
        text_primary: "rgba(0, 0, 0, 0.95)",
        text_secondary: "#615d59",
        text_muted: "#a39e98",
        text_disabled: "#b8b3ad",
        accent: "#0075de",
        accent_hover: "#005bab",
        accent_light: "#f2f9ff",
        success: "#1aae39",
        warning: "#dd5b00",
        error: "#d92d20",
        info: "#097fe8",
        border_default: "rgba(0, 0, 0, 0.1)",
        border_hover: "#097fe8",
    },
    radius: "8px",
    shadow_xs: "rgba(0, 0, 0, 0.02) 0 1px 2px",
    shadow_sm: "rgba(0, 0, 0, 0.03) 0 2px 6px",
    shadow_base: "rgba(0, 0, 0, 0.04) 0 4px 18px, rgba(0, 0, 0, 0.02) 0 0.8px 2.925px",
    shadow_md: "rgba(0, 0, 0, 0.04) 0 8px 24px, rgba(0, 0, 0, 0.02) 0 2px 8px",
    shadow_lg: "rgba(0, 0, 0, 0.05) 0 14px 28px, rgba(0, 0, 0, 0.02) 0 3px 7px",
    shadow_xl: "rgba(0, 0, 0, 0.05) 0 23px 52px, rgba(0, 0, 0, 0.02) 0 7px 15px",
    default_font: "Freesentation",
};

const KLIC_THEME: DesignThemeTokens = DesignThemeTokens {
    id: "klic",
    name: "KLIC",
    description: "공공 신뢰감과 상담 보호 흐름",
    preset: "klic-care",
    colors: ThemeColors {
        bg_primary: "#FFFFFF",
        bg_secondary: "#F4F6FA",
        bg_tertiary: "#F2F4F8",
        bg_hover: "#ECEEF3",
        text_primary: "#1A1D29",
        text_secondary: "#4A5060",
        text_muted: "#8B92A3",
        text_disabled: "#B8BDC9",
        accent: "#2E6BFF",
        accent_hover: "#1F55E8",
        accent_light: "#E8F0FF",
        success: "#00C2A8",
        warning: "#F5A623",
        error: "#FF6B5A",
        info: "#6E5CE6",
        border_default: "#ECEEF3",
        border_hover: "#2E6BFF",
    },
    radius: "14px",
    shadow_xs: "0 1px 2px rgba(26, 29, 41, 0.04)",
    shadow_sm: "0 2px 6px rgba(26, 29, 41, 0.05)",
    shadow_base: "0 8px 24px rgba(26, 29, 41, 0.08)",
    shadow_md: "0 14px 32px rgba(26, 29, 41, 0.1)",
    shadow_lg: "0 20px 44px rgba(26, 29, 41, 0.12)",
    shadow_xl: "0 28px 64px rgba(26, 29, 41, 0.16)",
    default_font: "Paperlogy",
};

/// 4테마 표(정본 designThemes 배열 순서).
pub(crate) const DESIGN_THEMES: [DesignThemeTokens; 4] =
    [DEFAULT_THEME, TOSS_THEME, NOTION_THEME, KLIC_THEME];

/// 기본 디자인 테마(이 앱의 기본 노출 — 알 수 없는 id 폴백).
pub(crate) const DEFAULT_DESIGN_THEME: &str = "klic";

pub(crate) fn design_theme(id: &str) -> &'static DesignThemeTokens {
    DESIGN_THEMES.iter().find(|t| t.id == id).unwrap_or(&KLIC_THEME)
}

/// 정본 `app.css` `.dark` 블록(KRDS 다크) — 디자인 테마 다크 모드의 색 기반.
/// bg_primary=bg-main, bg_secondary=bg-sidebar, bg_tertiary=bg-elevated,
/// bg_hover=bg-subtle, text_*=text-primary/secondary/tertiary/disabled,
/// accent=krds-primary(dark), border=krds-border-default/strong. 고정 4색은
/// 다크에서 재정의가 없는 KRDS 값(error만 --destructive #F85149).
pub(crate) const BASE_DARK: ThemeColors = ThemeColors {
    bg_primary: "#0D1117",
    bg_secondary: "#161B22",
    bg_tertiary: "#1C2128",
    bg_hover: "#252B33",
    text_primary: "#E6EDF3",
    text_secondary: "#C9D1D9",
    text_muted: "#A7B0BA",
    text_disabled: "#7D8590",
    accent: "#5B9BD5",
    accent_hover: "#6DADE3",
    accent_light: "#1A3050",
    success: "#28A745",
    warning: "#FFC107",
    error: "#F85149",
    info: "#17A2B8",
    border_default: "#30363D",
    border_hover: "#8B949E",
};

/// 정본 `ColorTheme` — 전체 팔레트 덮어쓰기(고급 옵션).
pub(crate) struct ColorTheme {
    pub id: &'static str,
    pub name: &'static str,
    pub is_dark: bool,
    pub colors: ThemeColors,
}

/// 정본 allThemes 20종(presets.ts verbatim — 다크 10·라이트 10, 순서 동일).
pub(crate) const COLOR_THEMES: [ColorTheme; 20] = [
    ColorTheme { id: "klic-dark", name: "KLIC Dark", is_dark: true, colors: ThemeColors {
        bg_primary: "#09090b", bg_secondary: "#18181b", bg_tertiary: "#27272a", bg_hover: "#3f3f46", text_primary: "#fafafa", text_secondary: "#e4e4e7", text_muted: "#a1a1aa", text_disabled: "#52525b", accent: "#22d3ee", accent_hover: "#06b6d4", accent_light: "rgba(34,211,238,0.1)", success: "#22c55e", warning: "#eab308", error: "#ef4444", info: "#3b82f6", border_default: "rgba(255,255,255,0.1)", border_hover: "rgba(34,211,238,0.3)" } },
    ColorTheme { id: "one-dark", name: "One Dark Pro", is_dark: true, colors: ThemeColors {
        bg_primary: "#282c34", bg_secondary: "#21252b", bg_tertiary: "#2c313c", bg_hover: "#3e4452", text_primary: "#abb2bf", text_secondary: "#9da5b4", text_muted: "#5c6370", text_disabled: "#4b5263", accent: "#61afef", accent_hover: "#528bce", accent_light: "rgba(97,175,239,0.1)", success: "#98c379", warning: "#e5c07b", error: "#e06c75", info: "#61afef", border_default: "rgba(255,255,255,0.06)", border_hover: "rgba(97,175,239,0.3)" } },
    ColorTheme { id: "dracula", name: "Dracula", is_dark: true, colors: ThemeColors {
        bg_primary: "#282a36", bg_secondary: "#21222c", bg_tertiary: "#343746", bg_hover: "#44475a", text_primary: "#f8f8f2", text_secondary: "#e2e2dc", text_muted: "#6272a4", text_disabled: "#44475a", accent: "#bd93f9", accent_hover: "#a578e6", accent_light: "rgba(189,147,249,0.1)", success: "#50fa7b", warning: "#f1fa8c", error: "#ff5555", info: "#8be9fd", border_default: "rgba(255,255,255,0.08)", border_hover: "rgba(189,147,249,0.3)" } },
    ColorTheme { id: "github-dark", name: "GitHub Dark", is_dark: true, colors: ThemeColors {
        bg_primary: "#0d1117", bg_secondary: "#161b22", bg_tertiary: "#21262d", bg_hover: "#30363d", text_primary: "#e6edf3", text_secondary: "#c9d1d9", text_muted: "#8b949e", text_disabled: "#484f58", accent: "#58a6ff", accent_hover: "#4090e0", accent_light: "rgba(88,166,255,0.1)", success: "#3fb950", warning: "#d29922", error: "#f85149", info: "#58a6ff", border_default: "rgba(240,246,252,0.1)", border_hover: "rgba(88,166,255,0.3)" } },
    ColorTheme { id: "night-owl", name: "Night Owl", is_dark: true, colors: ThemeColors {
        bg_primary: "#011627", bg_secondary: "#0b2942", bg_tertiary: "#13344f", bg_hover: "#1d3b53", text_primary: "#d6deeb", text_secondary: "#c5d0de", text_muted: "#637777", text_disabled: "#44596b", accent: "#82aaff", accent_hover: "#6d96e8", accent_light: "rgba(130,170,255,0.1)", success: "#22da6e", warning: "#ffcb8b", error: "#ef5350", info: "#82aaff", border_default: "rgba(255,255,255,0.06)", border_hover: "rgba(130,170,255,0.3)" } },
    ColorTheme { id: "tokyo-night", name: "Tokyo Night", is_dark: true, colors: ThemeColors {
        bg_primary: "#1a1b26", bg_secondary: "#16161e", bg_tertiary: "#24283b", bg_hover: "#33467c", text_primary: "#c0caf5", text_secondary: "#a9b1d6", text_muted: "#565f89", text_disabled: "#3b4261", accent: "#7aa2f7", accent_hover: "#6990e6", accent_light: "rgba(122,162,247,0.1)", success: "#9ece6a", warning: "#e0af68", error: "#f7768e", info: "#7dcfff", border_default: "rgba(255,255,255,0.06)", border_hover: "rgba(122,162,247,0.3)" } },
    ColorTheme { id: "catppuccin-mocha", name: "Catppuccin Mocha", is_dark: true, colors: ThemeColors {
        bg_primary: "#1e1e2e", bg_secondary: "#181825", bg_tertiary: "#313244", bg_hover: "#45475a", text_primary: "#cdd6f4", text_secondary: "#bac2de", text_muted: "#6c7086", text_disabled: "#45475a", accent: "#cba6f7", accent_hover: "#b48ee0", accent_light: "rgba(203,166,247,0.1)", success: "#a6e3a1", warning: "#f9e2af", error: "#f38ba8", info: "#89b4fa", border_default: "rgba(255,255,255,0.06)", border_hover: "rgba(203,166,247,0.3)" } },
    ColorTheme { id: "rose-pine", name: "Rosé Pine", is_dark: true, colors: ThemeColors {
        bg_primary: "#191724", bg_secondary: "#1f1d2e", bg_tertiary: "#26233a", bg_hover: "#2a283e", text_primary: "#e0def4", text_secondary: "#c4c1db", text_muted: "#6e6a86", text_disabled: "#524f67", accent: "#c4a7e7", accent_hover: "#b094d4", accent_light: "rgba(196,167,231,0.1)", success: "#31748f", warning: "#f6c177", error: "#eb6f92", info: "#9ccfd8", border_default: "rgba(255,255,255,0.06)", border_hover: "rgba(196,167,231,0.3)" } },
    ColorTheme { id: "nord", name: "Nord", is_dark: true, colors: ThemeColors {
        bg_primary: "#2e3440", bg_secondary: "#272c36", bg_tertiary: "#3b4252", bg_hover: "#434c5e", text_primary: "#eceff4", text_secondary: "#d8dee9", text_muted: "#7b88a1", text_disabled: "#4c566a", accent: "#88c0d0", accent_hover: "#7ab0c0", accent_light: "rgba(136,192,208,0.1)", success: "#a3be8c", warning: "#ebcb8b", error: "#bf616a", info: "#81a1c1", border_default: "rgba(255,255,255,0.06)", border_hover: "rgba(136,192,208,0.3)" } },
    ColorTheme { id: "gruvbox-dark", name: "Gruvbox Dark", is_dark: true, colors: ThemeColors {
        bg_primary: "#282828", bg_secondary: "#1d2021", bg_tertiary: "#3c3836", bg_hover: "#504945", text_primary: "#ebdbb2", text_secondary: "#d5c4a1", text_muted: "#928374", text_disabled: "#665c54", accent: "#fabd2f", accent_hover: "#e5ab27", accent_light: "rgba(250,189,47,0.1)", success: "#b8bb26", warning: "#fabd2f", error: "#fb4934", info: "#83a598", border_default: "rgba(255,255,255,0.06)", border_hover: "rgba(250,189,47,0.3)" } },
    ColorTheme { id: "one-light", name: "One Light", is_dark: false, colors: ThemeColors {
        bg_primary: "#fafafa", bg_secondary: "#f0f0f0", bg_tertiary: "#e5e5e6", bg_hover: "#d0d0d2", text_primary: "#383a42", text_secondary: "#4f525e", text_muted: "#696c77", text_disabled: "#a0a1a7", accent: "#4078f2", accent_hover: "#3569d7", accent_light: "rgba(64,120,242,0.15)", success: "#50a14f", warning: "#c18401", error: "#e45649", info: "#4078f2", border_default: "rgba(0,0,0,0.15)", border_hover: "rgba(64,120,242,0.3)" } },
    ColorTheme { id: "quiet-light", name: "Quiet Light", is_dark: false, colors: ThemeColors {
        bg_primary: "#f5f5f5", bg_secondary: "#eaeaeb", bg_tertiary: "#dddcdd", bg_hover: "#cccbcc", text_primary: "#333333", text_secondary: "#555555", text_muted: "#6b6b6b", text_disabled: "#999999", accent: "#4b83cd", accent_hover: "#3a72b8", accent_light: "rgba(75,131,205,0.15)", success: "#7ca668", warning: "#c4841d", error: "#c4261c", info: "#4b83cd", border_default: "rgba(0,0,0,0.15)", border_hover: "rgba(75,131,205,0.3)" } },
    ColorTheme { id: "github-light", name: "GitHub Light", is_dark: false, colors: ThemeColors {
        bg_primary: "#ffffff", bg_secondary: "#f6f8fa", bg_tertiary: "#eaeef2", bg_hover: "#d0d7de", text_primary: "#1f2328", text_secondary: "#424a53", text_muted: "#656d76", text_disabled: "#8b949e", accent: "#0969da", accent_hover: "#0550ae", accent_light: "rgba(9,105,218,0.15)", success: "#1a7f37", warning: "#9a6700", error: "#cf222e", info: "#0969da", border_default: "rgba(0,0,0,0.15)", border_hover: "rgba(9,105,218,0.3)" } },
    ColorTheme { id: "catppuccin-latte", name: "Catppuccin Latte", is_dark: false, colors: ThemeColors {
        bg_primary: "#eff1f5", bg_secondary: "#e6e9ef", bg_tertiary: "#ccd0da", bg_hover: "#bcc0cc", text_primary: "#4c4f69", text_secondary: "#5c5f77", text_muted: "#7c7f93", text_disabled: "#9ca0b0", accent: "#7287fd", accent_hover: "#6270d6", accent_light: "rgba(114,135,253,0.15)", success: "#40a02b", warning: "#df8e1d", error: "#d20f39", info: "#1e66f5", border_default: "rgba(0,0,0,0.12)", border_hover: "rgba(114,135,253,0.3)" } },
    ColorTheme { id: "solarized-light", name: "Solarized Light", is_dark: false, colors: ThemeColors {
        bg_primary: "#fdf6e3", bg_secondary: "#eee8d5", bg_tertiary: "#ddd6c1", bg_hover: "#d0c8ae", text_primary: "#073642", text_secondary: "#586e75", text_muted: "#839496", text_disabled: "#93a1a1", accent: "#268bd2", accent_hover: "#1a6ba0", accent_light: "rgba(38,139,210,0.15)", success: "#859900", warning: "#b58900", error: "#dc322f", info: "#268bd2", border_default: "rgba(0,0,0,0.12)", border_hover: "rgba(38,139,210,0.3)" } },
    ColorTheme { id: "nord-light", name: "Nord Light", is_dark: false, colors: ThemeColors {
        bg_primary: "#eceff4", bg_secondary: "#e5e9f0", bg_tertiary: "#d8dee9", bg_hover: "#c8cdd8", text_primary: "#2e3440", text_secondary: "#3b4252", text_muted: "#4c566a", text_disabled: "#81a1c1", accent: "#5e81ac", accent_hover: "#4c6b8a", accent_light: "rgba(94,129,172,0.15)", success: "#a3be8c", warning: "#ebcb8b", error: "#bf616a", info: "#5e81ac", border_default: "rgba(0,0,0,0.12)", border_hover: "rgba(94,129,172,0.3)" } },
    ColorTheme { id: "gruvbox-light", name: "Gruvbox Light", is_dark: false, colors: ThemeColors {
        bg_primary: "#fbf1c7", bg_secondary: "#f2e5bc", bg_tertiary: "#ebdbb2", bg_hover: "#d5c4a1", text_primary: "#3c3836", text_secondary: "#504945", text_muted: "#665c54", text_disabled: "#928374", accent: "#076678", accent_hover: "#055560", accent_light: "rgba(7,102,120,0.15)", success: "#79740e", warning: "#b57614", error: "#9d0006", info: "#076678", border_default: "rgba(0,0,0,0.12)", border_hover: "rgba(7,102,120,0.3)" } },
    ColorTheme { id: "rose-pine-dawn", name: "Rosé Pine Dawn", is_dark: false, colors: ThemeColors {
        bg_primary: "#faf4ed", bg_secondary: "#fffaf3", bg_tertiary: "#f2e9e1", bg_hover: "#e0d6ce", text_primary: "#575279", text_secondary: "#6e6a86", text_muted: "#797593", text_disabled: "#9893a5", accent: "#907aa9", accent_hover: "#7a6490", accent_light: "rgba(144,122,169,0.15)", success: "#56949f", warning: "#ea9d34", error: "#b4637a", info: "#286983", border_default: "rgba(0,0,0,0.10)", border_hover: "rgba(144,122,169,0.3)" } },
    ColorTheme { id: "tokyo-day", name: "Tokyo Day", is_dark: false, colors: ThemeColors {
        bg_primary: "#e1e2e7", bg_secondary: "#d5d6db", bg_tertiary: "#c4c7d1", bg_hover: "#b4b7c4", text_primary: "#343b58", text_secondary: "#48507b", text_muted: "#686889", text_disabled: "#8a8ca0", accent: "#34548a", accent_hover: "#2a4472", accent_light: "rgba(52,84,138,0.15)", success: "#485e30", warning: "#8c6c3e", error: "#b14545", info: "#34548a", border_default: "rgba(0,0,0,0.12)", border_hover: "rgba(52,84,138,0.3)" } },
    ColorTheme { id: "alabaster", name: "Alabaster", is_dark: false, colors: ThemeColors {
        bg_primary: "#f7f7f7", bg_secondary: "#efefef", bg_tertiary: "#e3e3e3", bg_hover: "#d4d4d4", text_primary: "#2c2c2c", text_secondary: "#434343", text_muted: "#737373", text_disabled: "#a3a3a3", accent: "#4488cc", accent_hover: "#3670a8", accent_light: "rgba(68,136,204,0.15)", success: "#4a8c40", warning: "#b8860b", error: "#c44040", info: "#4488cc", border_default: "rgba(0,0,0,0.12)", border_hover: "rgba(68,136,204,0.3)" } },
];

pub(crate) fn color_theme(id: &str) -> Option<&'static ColorTheme> {
    if id.is_empty() {
        return None;
    }
    COLOR_THEMES.iter().find(|t| t.id == id)
}

// ───────────────────────────── 강조색 ─────────────────────────────

/// 정본 ACCENT_COLORS/ACCENT_VARIANTS — (id, 라벨, primary, light, deep).
pub(crate) struct AccentPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub primary: &'static str,
    pub light: &'static str,
    pub deep: &'static str,
}

pub(crate) const ACCENTS: [AccentPreset; 12] = [
    AccentPreset { id: "blue", label: "블루", primary: "#004494", light: "#4A90E2", deep: "#003070" },
    AccentPreset { id: "violet", label: "바이올렛", primary: "#6F42C1", light: "#9775D6", deep: "#5A32A3" },
    AccentPreset { id: "rose", label: "로즈", primary: "#CD2E3A", light: "#E8606A", deep: "#A8252F" },
    AccentPreset { id: "orange", label: "오렌지", primary: "#E8720C", light: "#F0993D", deep: "#C45F0A" },
    AccentPreset { id: "green", label: "그린", primary: "#28A745", light: "#5FCF78", deep: "#1E7E34" },
    AccentPreset { id: "cyan", label: "시안", primary: "#17A2B8", light: "#4DC4D8", deep: "#117A8B" },
    AccentPreset { id: "indigo", label: "인디고", primary: "#3F51B5", light: "#7986CB", deep: "#303F9F" },
    AccentPreset { id: "teal", label: "틸", primary: "#00897B", light: "#4DB6AC", deep: "#00695C" },
    AccentPreset { id: "amber", label: "앰버", primary: "#F59E0B", light: "#FBBF24", deep: "#B45309" },
    AccentPreset { id: "pink", label: "핑크", primary: "#DB2777", light: "#F472B6", deep: "#BE185D" },
    AccentPreset { id: "slate", label: "슬레이트", primary: "#475569", light: "#94A3B8", deep: "#334155" },
    AccentPreset { id: "lime", label: "라임", primary: "#65A30D", light: "#A3E635", deep: "#4D7C0F" },
];

/// "테마 기본" 강조색 id — 디자인 테마 고유 accent를 따른다(정본 기본값).
pub(crate) const THEME_ACCENT: &str = "theme";
/// settings `accent` 기본값. 값은 `theme` | 프리셋 id | `#RRGGBB`(사용자 지정 —
/// 구버전 저장값 호환).
pub(crate) const DEFAULT_ACCENT: &str = THEME_ACCENT;
/// hex가 필요한 곳(칩 틴트·블렌드 등)의 최종 폴백색.
pub(crate) const FALLBACK_ACCENT: &str = "#2E6BFF";

fn fallback_rgb() -> (u8, u8, u8) {
    parse_hex_color(FALLBACK_ACCENT).expect("상수는 유효 hex")
}

// ───────────────────────────── 글꼴 ─────────────────────────────

/// 정본 FONTS 9종 + FONT_STACKS(없는 항목은 정본 fallbackStack 규칙).
pub(crate) struct FontDef {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub stack: &'static str,
}

const SYS_TAIL: &str = "-apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif";

pub(crate) const FONTS: [FontDef; 9] = [
    FontDef { id: "Pretendard GOV", name: "Pretendard GOV", desc: "네오 그로테스크·공공 행정 최적화·높은 가독성",
              stack: "'Pretendard GOV', 'Pretendard', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
    FontDef { id: "Spoqa Han Sans Neo", name: "스포카 한 산스", desc: "지오메트릭 산스·선명한 획·템페스트 블루",
              stack: "'Spoqa Han Sans Neo', 'Paperlogy', 'Pretendard GOV', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
    FontDef { id: "Freesentation", name: "Freesentation", desc: "균형 잡힌 가독성·부드러운 곡선·다크 연한 대비",
              stack: "'Freesentation', 'Pretendard GOV', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
    FontDef { id: "Paperlogy", name: "페이퍼로지", desc: "둥근 터미널·따뜻한 라운드·친근한 느낌",
              stack: "'Paperlogy', 'Spoqa Han Sans Neo', 'Pretendard GOV', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
    FontDef { id: "Noto Sans KR", name: "Noto Sans", desc: "뉴트럴 고딕·모든 한글 음절 커버·유연한 웨이트",
              stack: "'Noto Sans KR', 'Spoqa Han Sans Neo', 'Pretendard GOV', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
    FontDef { id: "NanumGothic", name: "나눔고딕", desc: "전통 고딕 비례·안정적인 자형·본문 장시간 독서",
              stack: "'NanumGothic', 'Spoqa Han Sans Neo', 'Pretendard GOV', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
    FontDef { id: "Gmarket Sans", name: "Gmarket Sans", desc: "라운드 산스·볼드 임팩트·트렌디 스타트업",
              stack: "'Gmarket Sans', 'Spoqa Han Sans Neo', 'Pretendard GOV', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
    FontDef { id: "Mindeulleholssi", name: "민들레홀씨", desc: "자연스러운 펜 터치·캐주얼 손글씨·따뜻한 분위기",
              stack: "'Mindeulleholssi', 'Spoqa Han Sans Neo', 'Pretendard GOV', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
    FontDef { id: "Gabia Sai", name: "가비아 사이", desc: "감성 브러시·인간적인 붓 느낌·캐주얼 인사",
              stack: "'Gabia Sai', 'Spoqa Han Sans Neo', 'Pretendard GOV', -apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Malgun Gothic', system-ui, sans-serif" },
];

pub(crate) const FONT_MONO: &str = "'Geist Mono', 'D2Coding', ui-monospace, Menlo, Consolas, monospace";

/// CJK 폴백(스펙 3.8d) — 한국어 기본 글꼴 뒤에 일본어·중국어(간·번).
pub const CJK_FALLBACK: &str = "'Apple SD Gothic Neo', 'Hiragino Sans', 'PingFang SC', 'PingFang TC', 'Malgun Gothic', 'Yu Gothic UI', 'Microsoft YaHei UI', 'Microsoft JhengHei UI', 'Noto Sans CJK KR', sans-serif";

/// 설정 `font` → 실제 글꼴 id. 빈 값·알 수 없는 값은 디자인 테마 기본 글꼴
/// (정본 loadFont 규칙).
pub(crate) fn effective_font(settings: &SettingsValues) -> &'static FontDef {
    FONTS
        .iter()
        .find(|f| f.id == settings.font)
        .or_else(|| {
            let d = design_theme(&settings.design_theme).default_font;
            FONTS.iter().find(|f| f.id == d)
        })
        .unwrap_or(&FONTS[0])
}

pub(crate) fn font_stack(id: &str) -> String {
    FONTS
        .iter()
        .find(|f| f.id == id)
        .map(|f| f.stack.to_string())
        .unwrap_or_else(|| format!("'{id}', 'Pretendard GOV', {SYS_TAIL}"))
}

/// 번들 글꼴 파일(app/assets/fonts — 출처·라이선스 LICENSE.md). 웹뷰는
/// `/fonts/<파일>`로 요청하고 app()의 asset handler가 [`font_asset`]으로 응답한다.
const FONT_FILES: [(&str, &[u8]); 14] = [
    ("pretendard-regular.woff2", include_bytes!("../assets/fonts/pretendard-regular.woff2")),
    ("spoqa-han-sans-neo-regular.woff2", include_bytes!("../assets/fonts/spoqa-han-sans-neo-regular.woff2")),
    ("spoqa-han-sans-neo-medium.woff2", include_bytes!("../assets/fonts/spoqa-han-sans-neo-medium.woff2")),
    ("spoqa-han-sans-neo-bold.woff2", include_bytes!("../assets/fonts/spoqa-han-sans-neo-bold.woff2")),
    ("Freesentation-4Regular.ttf", include_bytes!("../assets/fonts/Freesentation-4Regular.ttf")),
    ("paperlogy-regular.woff2", include_bytes!("../assets/fonts/paperlogy-regular.woff2")),
    ("paperlogy-semibold.woff2", include_bytes!("../assets/fonts/paperlogy-semibold.woff2")),
    ("paperlogy-bold.woff2", include_bytes!("../assets/fonts/paperlogy-bold.woff2")),
    ("noto-sans-kr-regular.woff2", include_bytes!("../assets/fonts/noto-sans-kr-regular.woff2")),
    ("nanumgothic-regular.woff2", include_bytes!("../assets/fonts/nanumgothic-regular.woff2")),
    ("GmarketSansMedium.otf", include_bytes!("../assets/fonts/GmarketSansMedium.otf")),
    ("Hakgyoansim_MindeulleholssiOTFR.otf", include_bytes!("../assets/fonts/Hakgyoansim_MindeulleholssiOTFR.otf")),
    ("GabiaSai.otf", include_bytes!("../assets/fonts/GabiaSai.otf")),
    ("geist-mono-regular.woff2", include_bytes!("../assets/fonts/geist-mono-regular.woff2")),
];

/// 요청 경로(`/fonts/<파일>` 또는 `<파일>`) → (바이트, MIME). 목록 밖은 None
/// (경로 탐색 불가 — 고정 표 조회만).
pub(crate) fn font_asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    let name = path.trim_start_matches('/').trim_start_matches("fonts/");
    let (_, bytes) = FONT_FILES.iter().find(|(n, _)| *n == name)?;
    let mime = if name.ends_with(".woff2") {
        "font/woff2"
    } else if name.ends_with(".ttf") {
        "font/ttf"
    } else {
        "font/otf"
    };
    Some((bytes, mime))
}

/// 웹뷰마다(메인·위젯·토스트) `/fonts/<파일>` 응답 훅 — 컴포넌트 최상단에서 1회 호출.
pub(crate) fn use_font_handler() {
    dioxus::desktop::use_asset_handler("fonts", |req, responder| {
        use dioxus::desktop::wry::http::Response;
        let resp = match font_asset(req.uri().path()) {
            Some((bytes, mime)) => Response::builder()
                .header("Content-Type", mime)
                .header("Cache-Control", "max-age=31536000, immutable")
                .body(std::borrow::Cow::Borrowed(bytes)),
            None => Response::builder().status(404).body(std::borrow::Cow::Borrowed(&b""[..])),
        };
        if let Ok(r) = resp {
            responder.respond(r);
        }
    });
}

/// 현재 글꼴 스택(설정 동기화 지점 `widget::sync_look`이 갱신) — 별도 창 생성 시 읽는다.
static CURRENT_FONT_STACK: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn set_current_font(settings: &SettingsValues) {
    if let Ok(mut g) = CURRENT_FONT_STACK.lock() {
        *g = Some(effective_font(settings).stack.to_string());
    }
}

/// 위젯·토스트 창 head 조각 — 번들 @font-face + 현재 글꼴(생성 시점 고정).
pub(crate) fn aux_window_font_head() -> String {
    let stack = CURRENT_FONT_STACK
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(|| FONTS[3].stack.to_string()); // 기본 klic = Paperlogy
    format!("<style>{FONT_FACE_CSS}\n* {{ font-family: {stack} !important; }}</style>")
}

/// 정본 app.css @font-face 선언(IBM Plex·떡볶이 제외 — DESIGN.md §3).
pub(crate) const FONT_FACE_CSS: &str = r#"
@font-face { font-family: 'Pretendard GOV'; font-display: swap; src: url('/fonts/pretendard-regular.woff2') format('woff2'); font-weight: 400; }
@font-face { font-family: 'Noto Sans KR'; font-display: swap; src: url('/fonts/noto-sans-kr-regular.woff2') format('woff2'); }
@font-face { font-family: 'NanumGothic'; font-display: swap; src: url('/fonts/nanumgothic-regular.woff2') format('woff2'); }
@font-face { font-family: 'Freesentation'; font-display: swap; src: url('/fonts/Freesentation-4Regular.ttf') format('truetype'); }
@font-face { font-family: 'Gmarket Sans'; font-display: swap; src: url('/fonts/GmarketSansMedium.otf') format('opentype'); }
@font-face { font-family: 'Mindeulleholssi'; font-display: swap; src: url('/fonts/Hakgyoansim_MindeulleholssiOTFR.otf') format('opentype'); }
@font-face { font-family: 'Gabia Sai'; font-display: swap; src: url('/fonts/GabiaSai.otf') format('opentype'); }
@font-face { font-family: 'Spoqa Han Sans Neo'; font-display: swap; src: url('/fonts/spoqa-han-sans-neo-regular.woff2') format('woff2'); font-weight: 400; }
@font-face { font-family: 'Spoqa Han Sans Neo'; font-display: swap; src: url('/fonts/spoqa-han-sans-neo-medium.woff2') format('woff2'); font-weight: 500; }
@font-face { font-family: 'Spoqa Han Sans Neo'; font-display: swap; src: url('/fonts/spoqa-han-sans-neo-bold.woff2') format('woff2'); font-weight: 700; }
@font-face { font-family: 'Paperlogy'; font-display: swap; src: url('/fonts/paperlogy-regular.woff2') format('woff2'); font-weight: 400; }
@font-face { font-family: 'Paperlogy'; font-display: swap; src: url('/fonts/paperlogy-semibold.woff2') format('woff2'); font-weight: 600; }
@font-face { font-family: 'Paperlogy'; font-display: swap; src: url('/fonts/paperlogy-bold.woff2') format('woff2'); font-weight: 700; }
@font-face { font-family: 'Geist Mono'; font-display: swap; src: url('/fonts/geist-mono-regular.woff2') format('woff2'); }
"#;

// ───────────────────────────── 모드 ─────────────────────────────

/// 설정 `theme` — light | dark | system(정본 ThemeMode). 알 수 없는 값은 light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Light,
    Dark,
    System,
}

pub(crate) fn mode(settings: &SettingsValues) -> Mode {
    match settings.theme.as_str() {
        "dark" => Mode::Dark,
        "system" => Mode::System,
        _ => Mode::Light,
    }
}

/// 실제 다크 여부 — 컬러 테마가 켜져 있으면 그 테마의 명암이 우선한다(정본
/// applyTheme: `root.classList.toggle('dark', theme.isDark)`). `os_dark`는
/// system 모드에서만 쓰인다.
pub(crate) fn effective_dark(settings: &SettingsValues, os_dark: bool) -> bool {
    if let Some(ct) = color_theme(&settings.color_theme) {
        return ct.is_dark;
    }
    match mode(settings) {
        Mode::Dark => true,
        Mode::System => os_dark,
        Mode::Light => false,
    }
}

// ───────────────────────────── 색 유틸 ─────────────────────────────

/// hex색(`#RRGGBB`) → (r, g, b). 파싱 실패는 `None`. 바이트 단위 슬라이스라
/// 멀티바이트 입력에서도 panic하지 않는다(from_utf8 단계에서 None).
pub(crate) fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let b = hex.strip_prefix('#')?.as_bytes();
    if b.len() != 6 {
        return None;
    }
    let s = |r: std::ops::Range<usize>| std::str::from_utf8(&b[r]).ok();
    Some((
        u8::from_str_radix(s(0..2)?, 16).ok()?,
        u8::from_str_radix(s(2..4)?, 16).ok()?,
        u8::from_str_radix(s(4..6)?, 16).ok()?,
    ))
}

/// `base` 위에 `c`를 섞는 선형 블렌드 — `t`는 c 쪽 비율.
fn blend(base: (u8, u8, u8), (r, g, b): (u8, u8, u8), t: f64) -> (u8, u8, u8) {
    let mix = |base_c: u8, c: u8| (c as f64 * t + base_c as f64 * (1.0 - t)).round() as u8;
    (mix(base.0, r), mix(base.1, g), mix(base.2, b))
}

fn hex_css((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// WCAG 상대 휘도.
fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let c = c as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

pub(crate) fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

const WHITE: (u8, u8, u8) = (255, 255, 255);
const BLACK: (u8, u8, u8) = (0, 0, 0);
/// accent 위 글자 어두운 쪽(정본 dark `--krds-primary-text` #0D1117).
const ON_ACCENT_DARK: &str = "#0D1117";

/// accent 위 글자색 — 흰색 대비가 3:1(큰 글자·UI 기준) 이상이면 흰색, 아니면
/// 더 대비가 큰 쪽. 앰버·라임·다크 모드 밝은 accent에서 흰 글자가 뭉개지던 것 방지.
pub(crate) fn on_color(bg: (u8, u8, u8)) -> &'static str {
    let w = contrast(WHITE, bg);
    if w >= 3.0 || w >= contrast((13, 17, 23), bg) {
        "#FFFFFF"
    } else {
        ON_ACCENT_DARK
    }
}

/// 캘린더색 단색 바·종일 칩의 글자색 변수 — 바 배경은 CSS에서 `--ev`를 검정과
/// 섞은 값(라이트 88%·다크 70%)이라 같은 산식으로 배경을 재현해 대비 큰 쪽을
/// 고른다(노랑·연두 캘린더에서 흰 글자가 뭉개지던 문제). 인라인 style 뒤에 붙인다.
pub(crate) fn ev_ink_vars(ev: &str) -> String {
    let Some(rgb) = parse_hex_color(ev) else {
        return String::new();
    };
    // 작은 글자(11px)라 3:1 완화 없이 대비 큰 쪽(본문 4.5:1 목표).
    let pick = |bg: (u8, u8, u8)| {
        if contrast(WHITE, bg) >= contrast((13, 17, 23), bg) { "#FFFFFF" } else { ON_ACCENT_DARK }
    };
    let light = pick(blend(BLACK, rgb, 0.88));
    let dark = pick(blend(BLACK, rgb, 0.70));
    format!(";--ev-ink:{light};--ev-ink-d:{dark}")
}

// ───────────────────────────── 해석 ─────────────────────────────

/// 한 모드 블록의 해석 결과 — 프리미티브 + 시맨틱.
#[derive(Debug, Clone)]
pub(crate) struct Resolved {
    pub dark: bool,
    pub primitives: ThemeColors,
    pub bg: String,
    pub surface: String,
    pub surface_2: String,
    pub surface_3: String,
    pub line: String,
    pub ink: String,
    pub ink_2: String,
    pub dim: String,
    pub disabled: String,
    pub accent: String,
    pub accent_hover: String,
    pub accent_soft: String,
    pub on_accent: String,
    pub success: String,
    pub warning: String,
    pub danger: String,
    pub info: String,
    /// 컴포넌트 프리셋이 라이트 원색 리터럴을 써도 되는가(디자인 테마 라이트
    /// 팔레트 그대로일 때만 — 컬러 테마·다크에서는 변수 기반 중립 변형).
    pub native_preset: bool,
}

/// 팔레트 → 표면 계층. 두 배경 중 어두운 쪽이 앱 바닥(`--bg`), 밝은 쪽이 카드
/// (`--surface`) — 라이트(흰 카드가 회색 위)와 다크(카드가 위로 뜸) 모두 같은
/// 규칙이라 20개 컬러 테마의 primary/secondary 명암 순서 차이를 흡수한다.
fn surfaces(c: &ThemeColors) -> (&'static str, &'static str) {
    let l = |s: &str| parse_hex_color(s).map(luminance).unwrap_or(1.0);
    if l(c.bg_secondary) <= l(c.bg_primary) {
        (c.bg_secondary, c.bg_primary)
    } else {
        (c.bg_primary, c.bg_secondary)
    }
}

/// accent 해석 — (accent, hover, soft). 우선순위: 컬러 테마 > 강조색 설정 > 디자인 테마.
fn resolve_accent(
    settings: &SettingsValues,
    design: &DesignThemeTokens,
    palette: &ThemeColors,
    ct: Option<&ColorTheme>,
    dark: bool,
    surface_rgb: (u8, u8, u8),
) -> (String, String, String) {
    let soft_of = |hex: &str| {
        let a = parse_hex_color(hex).unwrap_or_else(fallback_rgb);
        hex_css(blend(surface_rgb, a, if dark { 0.22 } else { 0.12 }))
    };
    if let Some(ct) = ct {
        return (ct.colors.accent.into(), ct.colors.accent_hover.into(), ct.colors.accent_light.into());
    }
    let value = settings.accent.as_str();
    if let Some(p) = ACCENTS.iter().find(|a| a.id == value) {
        // 다크에서는 밝은 변형을 주색으로(어두운 primary는 어두운 표면에서 대비 부족).
        return if dark {
            let hover = hex_css(blend(parse_hex_color(p.light).unwrap_or(WHITE), WHITE, 0.18));
            (p.light.into(), hover, soft_of(p.light))
        } else {
            (p.primary.into(), p.deep.into(), soft_of(p.primary))
        };
    }
    if let Some(rgb) = parse_hex_color(value) {
        let hover = if dark { blend(rgb, WHITE, 0.18) } else { blend(rgb, BLACK, 0.15) };
        return (hex_css(rgb), hex_css(hover), soft_of(value));
    }
    // "theme"(기본) — 디자인 테마 고유 accent. 다크 default는 정본 다크 primary.
    if dark {
        if design.id == "default" {
            (palette.accent.into(), palette.accent_hover.into(), palette.accent_light.into())
        } else {
            let rgb = parse_hex_color(design.colors.accent).unwrap_or_else(fallback_rgb);
            (design.colors.accent.into(), hex_css(blend(rgb, WHITE, 0.18)), soft_of(design.colors.accent))
        }
    } else {
        (design.colors.accent.into(), design.colors.accent_hover.into(), design.colors.accent_light.into())
    }
}

/// (설정 × 다크 여부) → 한 블록 해석.
pub(crate) fn resolve(settings: &SettingsValues, dark_mode: bool) -> Resolved {
    let design = design_theme(&settings.design_theme);
    let ct = color_theme(&settings.color_theme);
    let (palette, dark, native, readable_muted) = match ct {
        Some(ct) => (ct.colors, ct.is_dark, false, ct.is_dark),
        None if dark_mode => (BASE_DARK, true, false, false),
        None => (design.colors, false, true, false),
    };
    let (bg, surface) = surfaces(&palette);
    let surface_rgb = parse_hex_color(surface).unwrap_or(if dark { (22, 27, 34) } else { WHITE });
    let (accent, accent_hover, accent_soft) =
        resolve_accent(settings, design, &palette, ct, dark, surface_rgb);
    let on_accent = on_color(parse_hex_color(&accent).unwrap_or_else(fallback_rgb)).to_string();
    // 정본 applyColorTheme readableMuted — 다크 컬러 테마의 textMuted는 너무
    // 어두워 보조 글자에 textSecondary를, 비활성에 textMuted를 쓴다.
    let (dim, disabled) = if readable_muted {
        (palette.text_secondary, palette.text_muted)
    } else {
        (palette.text_muted, palette.text_disabled)
    };
    Resolved {
        dark,
        primitives: palette,
        bg: bg.into(),
        surface: surface.into(),
        surface_2: palette.bg_tertiary.into(),
        surface_3: palette.bg_hover.into(),
        line: palette.border_default.into(),
        ink: palette.text_primary.into(),
        ink_2: palette.text_secondary.into(),
        dim: dim.into(),
        disabled: disabled.into(),
        accent,
        accent_hover,
        accent_soft,
        on_accent,
        success: palette.success.into(),
        warning: palette.warning.into(),
        danger: palette.error.into(),
        info: palette.info.into(),
        native_preset: native,
    }
}

// ───────────────────────────── CSS 산출 ─────────────────────────────

fn primitives_css(c: &ThemeColors) -> String {
    format!(
        "  --p-bg-primary: {}; --p-bg-secondary: {}; --p-bg-tertiary: {}; --p-bg-hover: {};\n  \
         --p-text-primary: {}; --p-text-secondary: {}; --p-text-muted: {}; --p-text-disabled: {};\n  \
         --p-accent: {}; --p-accent-hover: {}; --p-accent-light: {};\n  \
         --p-success: {}; --p-warning: {}; --p-error: {}; --p-info: {};\n  \
         --p-border-default: {}; --p-border-hover: {};\n",
        c.bg_primary, c.bg_secondary, c.bg_tertiary, c.bg_hover, c.text_primary, c.text_secondary,
        c.text_muted, c.text_disabled, c.accent, c.accent_hover, c.accent_light, c.success, c.warning,
        c.error, c.info, c.border_default, c.border_hover
    )
}

fn semantic_css(r: &Resolved) -> String {
    let surface_rgb = parse_hex_color(&r.surface).unwrap_or(WHITE);
    let accent_rgb = parse_hex_color(&r.accent).unwrap_or_else(fallback_rgb);
    let block_bg = hex_css(blend(surface_rgb, accent_rgb, if r.dark { 0.22 } else { 0.10 }));
    let block_hover = hex_css(blend(surface_rgb, accent_rgb, if r.dark { 0.32 } else { 0.20 }));
    let (ar, ag, ab) = accent_rgb;
    let danger_rgb = parse_hex_color(&r.danger).unwrap_or((220, 53, 69));
    format!(
        "  color-scheme: {scheme};\n  \
         --bg: {bg}; --bg-solid: {bg}; --surface: {surface}; --surface-solid: {surface};\n  \
         --surface-2: {s2}; --surface-3: {s3};\n  \
         --line: {line}; --line-strong: color-mix(in srgb, var(--ink) 24%, var(--line));\n  \
         --ink: {ink}; --ink-2: {ink2}; --dim: {dim}; --disabled: {disabled};\n  \
         --accent: {accent}; --accent-hover: {hover}; --accent-soft: {soft}; --on-accent: {on};\n  \
         --accent-tint: rgba({ar},{ag},{ab},{tint}); --block-bg: {block_bg}; --block-hover: {block_hover};\n  \
         --focus-ring: color-mix(in srgb, var(--accent) 40%, transparent);\n  \
         --selection-bg: color-mix(in srgb, var(--accent) 24%, transparent);\n  \
         --success: {success}; --warning: {warning}; --danger: {danger}; --info: {info};\n  \
         --on-danger: {on_danger};\n  \
         --danger-soft: color-mix(in srgb, var(--danger) {soft_pct}%, var(--surface-solid));\n  \
         --warning-soft: color-mix(in srgb, var(--warning) {soft_pct}%, var(--surface-solid));\n  \
         --success-soft: color-mix(in srgb, var(--success) {soft_pct}%, var(--surface-solid));\n  \
         --overlay: {overlay};\n  \
         --vol: {vol};\n  --vol-strong: {vol_strong};\n  --vol-card: {vol_card};\n  \
         --scrollbar-thumb: {thumb}; --scrollbar-thumb-hover: {thumb_hover};\n",
        scheme = if r.dark { "dark" } else { "light" },
        bg = r.bg,
        surface = r.surface,
        s2 = r.surface_2,
        s3 = r.surface_3,
        line = r.line,
        ink = r.ink,
        ink2 = r.ink_2,
        dim = r.dim,
        disabled = r.disabled,
        accent = r.accent,
        hover = r.accent_hover,
        soft = r.accent_soft,
        on = r.on_accent,
        tint = if r.dark { ".12" } else { ".05" },
        success = r.success,
        warning = r.warning,
        danger = r.danger,
        info = r.info,
        on_danger = on_color(danger_rgb),
        soft_pct = if r.dark { 18 } else { 10 },
        overlay = if r.dark { "rgba(0, 0, 0, 0.6)" } else { "rgba(10, 12, 16, 0.45)" },
        // 볼륨(색 띠 대신) — 오른쪽·오른쪽 아래로 갈수록 깊어지는 안쪽 음영.
        vol = if r.dark { "inset -14px -12px 18px -14px rgba(0, 0, 0, 0.42)" } else { "inset -14px -12px 18px -14px rgba(15, 23, 42, 0.13)" },
        vol_strong = if r.dark { "inset -16px -14px 20px -14px rgba(0, 0, 0, 0.5)" } else { "inset -16px -14px 20px -14px rgba(15, 23, 42, 0.2)" },
        vol_card = if r.dark { "inset -48px -48px 72px -60px rgba(0, 0, 0, 0.45)" } else { "inset -48px -48px 72px -60px rgba(15, 23, 42, 0.09)" },
        thumb = r.primitives.text_disabled,
        thumb_hover = r.primitives.text_muted,
    )
}

/// 모서리 둥글기 선택지(px) — 설정 `radius`. 빈 값·목록 밖 = 디자인 테마 기본.
pub(crate) const RADIUS_STEPS: [u32; 7] = [0, 4, 6, 8, 12, 14, 20];

/// 설정 `radius` → 사용자 지정 px(없으면 None = 테마 기본).
pub(crate) fn radius_override(settings: &SettingsValues) -> Option<u32> {
    let n: u32 = settings.radius.trim().trim_end_matches("px").parse().ok()?;
    RADIUS_STEPS.contains(&n).then_some(n)
}

/// 실제 `--radius` 값 — 사용자 지정 > 디자인 테마 토큰.
pub(crate) fn effective_radius(settings: &SettingsValues) -> String {
    match radius_override(settings) {
        Some(n) => format!("{n}px"),
        None => design_theme(&settings.design_theme).radius.to_string(),
    }
}

fn tokens_css(t: &DesignThemeTokens, font: &FontDef, radius: &str) -> String {
    // `--font-sans` — 정의 글꼴 스택 뒤에 CJK 폴백을 항상 붙인다(스펙 3.8d).
    // 스택이 이미 `sans-serif`로 끝나면 잘라 중복을 피한다.
    let base = font.stack.trim_end().trim_end_matches("sans-serif").trim_end().trim_end_matches(',');
    format!(
        "  --radius: {radius};\n  \
         --radius-xs: max(min(var(--radius), 3px), calc(var(--radius) - 8px));\n  \
         --radius-sm: max(min(var(--radius), 4px), calc(var(--radius) - 4px));\n  \
         --radius-md: max(min(var(--radius), 5px), calc(var(--radius) - 2px)); --radius-lg: var(--radius);\n  \
         --radius-xl: calc(var(--radius) + min(var(--radius), 4px));\n  \
         --shadow-xs: {xs};\n  --shadow-sm: {sm};\n  --shadow-base: {base};\n  --shadow-md: {md};\n  \
         --shadow-lg: {lg};\n  --shadow-xl: {xl};\n  \
         --font-sans: {font};\n  --font-mono: {mono};\n  \
         --motion-fast: 150ms; --motion-normal: 300ms; --motion-ease: cubic-bezier(0.25, 0.1, 0.25, 1);\n  \
         --motion-ease-out: cubic-bezier(0, 0, 0.58, 1);\n",
        radius = radius,
        xs = t.shadow_xs,
        sm = t.shadow_sm,
        base = t.shadow_base,
        md = t.shadow_md,
        lg = t.shadow_lg,
        xl = t.shadow_xl,
        font = format!("{base}, {CJK_FALLBACK}"),
        mono = FONT_MONO,
    )
}

/// 컴포넌트 프리셋(정본 app.css `html[data-design-theme]` 블록 포트).
/// `native`는 디자인 테마 라이트 팔레트 그대로일 때 — 정본 리터럴(#fff·#dfe6f2·
/// 민트 등)을 그대로 쓴다. 다크·컬러 테마에서는 같은 성격을 변수 기반으로
/// 옮긴 중립 변형(라이트 리터럴이 어두운/다른 팔레트 위에 뜨지 않게).
fn preset_css(preset: &str, native: bool, dark: bool) -> String {
    // 공통 기본값(정본 :root 프리셋 기본 — default-system).
    let deep_shadow = if dark { "0 24px 60px rgba(0, 0, 0, 0.55)" } else { "var(--shadow-xl)" };
    let mut v: Vec<(&str, String)> = vec![
        ("--theme-app-bg", "var(--bg)".into()),
        ("--theme-card-bg", "var(--surface)".into()),
        ("--theme-card-border", "var(--line)".into()),
        ("--theme-card-shadow", if dark { "none".into() } else { "var(--shadow-xs)".into() }),
        ("--theme-modal-bg", "var(--surface-solid)".into()),
        ("--theme-modal-border", "var(--line)".into()),
        ("--theme-modal-shadow", deep_shadow.into()),
        ("--theme-modal-animation", "theme-modal-fade var(--motion-fast) var(--motion-ease-out)".into()),
        ("--theme-popover-animation", "theme-modal-fade var(--motion-fast) var(--motion-ease-out)".into()),
        ("--theme-popover-shadow", if dark { "0 12px 32px rgba(0, 0, 0, 0.5)".into() } else { "var(--shadow-lg)".into() }),
        ("--theme-topbar-bg", "var(--surface)".into()),
        ("--theme-topbar-border", "var(--line)".into()),
        ("--theme-table-head-bg", "var(--surface)".into()),
        ("--theme-table-row-hover", "var(--surface-3)".into()),
        ("--theme-motion-duration", "var(--motion-fast)".into()),
        ("--theme-motion-ease", "var(--motion-ease)".into()),
        ("--theme-interaction-y", "0px".into()),
        ("--theme-badge-radius", "999px".into()),
        ("--theme-badge-border", "transparent".into()),
        ("--theme-form-bg", "var(--surface-2)".into()),
        ("--theme-form-border", "var(--line)".into()),
        ("--theme-form-focus", "var(--accent)".into()),
        ("--theme-tab-active-bg", "var(--surface-solid)".into()),
        ("--theme-tab-active-text", "var(--ink)".into()),
        ("--theme-calendar-today-bg", "color-mix(in srgb, var(--accent) 6%, transparent)".into()),
        ("--theme-timeline-dot", "var(--accent)".into()),
        ("--chart-1", "#4285F4".into()),
        ("--chart-2", "#34A853".into()),
        ("--chart-3", "#FBBC04".into()),
        ("--chart-4", "#EA4335".into()),
        ("--chart-5", "#9C27B0".into()),
    ];
    let mut set = |k: &'static str, val: String| {
        if let Some(e) = v.iter_mut().find(|(n, _)| *n == k) {
            e.1 = val;
        }
    };
    match preset {
        "toss-dynamic" => {
            set("--theme-app-bg", if native {
                "radial-gradient(circle at 8% 0%, color-mix(in srgb, var(--accent) 10%, transparent), transparent 28%), linear-gradient(180deg, #ffffff 0%, var(--bg) 46%, var(--surface-2) 100%)".into()
            } else {
                "radial-gradient(circle at 8% 0%, color-mix(in srgb, var(--accent) 9%, transparent), transparent 30%), var(--bg)".into()
            });
            set("--theme-card-border", "color-mix(in srgb, var(--accent) 16%, var(--line))".into());
            set("--theme-card-shadow", if dark { "0 10px 28px rgba(0, 0, 0, 0.35)".into() } else { "0 10px 28px color-mix(in srgb, var(--accent) 10%, transparent)".into() });
            set("--theme-modal-border", "color-mix(in srgb, var(--accent) 18%, var(--line))".into());
            set("--theme-modal-shadow", if dark { "0 24px 70px rgba(0, 0, 0, 0.6)".into() } else { "0 24px 70px color-mix(in srgb, var(--accent) 18%, transparent)".into() });
            set("--theme-modal-animation", "theme-modal-bottom-up 220ms cubic-bezier(0.2, 0.8, 0.2, 1)".into());
            set("--theme-popover-animation", "theme-popover-pop 170ms cubic-bezier(0.2, 0.8, 0.2, 1)".into());
            set("--theme-topbar-border", "color-mix(in srgb, var(--accent) 14%, var(--line))".into());
            set("--theme-table-head-bg", "color-mix(in srgb, var(--accent) 8%, var(--surface))".into());
            set("--theme-table-row-hover", "color-mix(in srgb, var(--accent) 7%, var(--surface))".into());
            set("--theme-motion-duration", "170ms".into());
            set("--theme-motion-ease", "cubic-bezier(0.2, 0.8, 0.2, 1)".into());
            set("--theme-interaction-y", "-1px".into());
            set("--theme-badge-border", "color-mix(in srgb, var(--accent) 18%, transparent)".into());
            set("--theme-form-bg", "var(--surface-solid)".into());
            set("--theme-form-border", "color-mix(in srgb, var(--accent) 14%, var(--line))".into());
            set("--theme-tab-active-bg", "color-mix(in srgb, var(--accent) 10%, var(--surface-solid))".into());
            set("--theme-tab-active-text", "var(--accent)".into());
            set("--theme-calendar-today-bg", "color-mix(in srgb, var(--accent) 12%, transparent)".into());
            set("--chart-1", "#3182f6".into());
            set("--chart-2", "#03b26c".into());
            set("--chart-3", "#fe9800".into());
            set("--chart-4", "#f04452".into());
            set("--chart-5", "#18a5a5".into());
        }
        "notion-calm" => {
            if native {
                set("--theme-app-bg", "linear-gradient(180deg, color-mix(in srgb, var(--bg) 88%, #f3efe8) 0%, var(--bg) 100%)".into());
                set("--theme-card-bg", "color-mix(in srgb, var(--surface) 94%, #fffaf2)".into());
                set("--theme-modal-bg", "color-mix(in srgb, var(--surface-solid) 92%, #fffaf2)".into());
                set("--theme-topbar-bg", "color-mix(in srgb, var(--surface) 90%, #fffaf2)".into());
                set("--theme-table-head-bg", "color-mix(in srgb, var(--surface-2) 84%, #fffaf2)".into());
                set("--theme-table-row-hover", "color-mix(in srgb, var(--surface-3) 76%, #fffaf2)".into());
                set("--theme-form-bg", "color-mix(in srgb, var(--surface-solid) 92%, #fffaf2)".into());
                set("--theme-card-border", "rgba(0, 0, 0, 0.1)".into());
                set("--theme-modal-border", "rgba(0, 0, 0, 0.12)".into());
                set("--theme-topbar-border", "rgba(0, 0, 0, 0.08)".into());
                set("--theme-form-border", "rgba(0, 0, 0, 0.12)".into());
                set("--theme-badge-border", "rgba(0, 0, 0, 0.08)".into());
            } else {
                set("--theme-badge-border", "color-mix(in srgb, var(--ink) 10%, transparent)".into());
            }
            set("--theme-card-shadow", if dark { "none".into() } else { "0 1px 0 rgba(0, 0, 0, 0.04)".into() });
            set("--theme-modal-shadow", if dark { "0 18px 48px rgba(0, 0, 0, 0.5)".into() } else { "0 18px 48px rgba(0, 0, 0, 0.08)".into() });
            set("--theme-popover-shadow", if dark { "0 10px 28px rgba(0, 0, 0, 0.45)".into() } else { "0 10px 28px rgba(0, 0, 0, 0.07)".into() });
            set("--theme-modal-animation", "theme-modal-quiet-fade 130ms ease-out".into());
            set("--theme-popover-animation", "theme-modal-quiet-fade 120ms ease-out".into());
            set("--theme-motion-duration", "130ms".into());
            set("--theme-motion-ease", "ease-out".into());
            set("--theme-badge-radius", "6px".into());
            set("--theme-form-focus", "color-mix(in srgb, var(--accent) 74%, #615d59)".into());
            set("--theme-tab-active-bg", "transparent".into());
            set("--theme-calendar-today-bg", "color-mix(in srgb, var(--accent) 8%, transparent)".into());
            set("--theme-timeline-dot", "color-mix(in srgb, var(--accent) 82%, #615d59)".into());
            set("--chart-1", "#0075de".into());
            set("--chart-2", "#1aae39".into());
            set("--chart-3", "#dd5b00".into());
            set("--chart-4", "#d92d20".into());
            set("--chart-5", "#615d59".into());
        }
        "klic-care" => {
            if native {
                set("--theme-app-bg", "radial-gradient(circle at 100% 0%, rgba(0, 194, 168, 0.08), transparent 30%), linear-gradient(180deg, #f7f9fe 0%, var(--bg) 54%, #eef3fb 100%)".into());
                set("--theme-card-bg", "#ffffff".into());
                set("--theme-card-border", "#e6ebf4".into());
                set("--theme-modal-bg", "#ffffff".into());
                set("--theme-modal-border", "#dfe6f2".into());
                set("--theme-topbar-bg", "linear-gradient(90deg, #ffffff 0%, #f4f7fc 100%)".into());
                set("--theme-topbar-border", "#dfe6f2".into());
                set("--theme-table-head-bg", "#f4f6fa".into());
                set("--theme-table-row-hover", "#f2f7fb".into());
                set("--theme-badge-border", "#dfe6f2".into());
                set("--theme-form-bg", "#ffffff".into());
                set("--theme-form-border", "#dfe6f2".into());
                set("--theme-tab-active-bg", "#e0f7f3".into());
                set("--theme-tab-active-text", "#008f82".into());
            } else {
                set("--theme-app-bg", "radial-gradient(circle at 100% 0%, rgba(0, 194, 168, 0.07), transparent 32%), var(--bg)".into());
                set("--theme-badge-border", "var(--line)".into());
                set("--theme-tab-active-bg", "color-mix(in srgb, #00c2a8 18%, var(--surface-solid))".into());
                set("--theme-tab-active-text", "color-mix(in srgb, #00c2a8 70%, var(--ink))".into());
            }
            set("--theme-card-shadow", if dark { "0 8px 24px rgba(0, 0, 0, 0.35)".into() } else { "0 8px 24px rgba(26, 29, 41, 0.07)".into() });
            set("--theme-modal-shadow", if dark { "0 28px 70px rgba(0, 0, 0, 0.6)".into() } else { "0 28px 70px rgba(20, 23, 42, 0.18)".into() });
            set("--theme-popover-shadow", if dark { "0 18px 42px rgba(0, 0, 0, 0.5)".into() } else { "0 18px 42px rgba(20, 23, 42, 0.16)".into() });
            set("--theme-modal-animation", "theme-modal-secure-rise 180ms cubic-bezier(0.25, 0.1, 0.25, 1)".into());
            set("--theme-popover-animation", "theme-modal-secure-rise 150ms cubic-bezier(0.25, 0.1, 0.25, 1)".into());
            set("--theme-motion-duration", "150ms".into());
            set("--theme-badge-radius", "6px".into());
            set("--theme-calendar-today-bg", "color-mix(in srgb, var(--accent) 9%, transparent)".into());
            set("--theme-timeline-dot", "#00c2a8".into());
            set("--chart-1", "#2e6bff".into());
            set("--chart-2", "#00c2a8".into());
            set("--chart-3", "#f5a623".into());
            set("--chart-4", "#ff6b5a".into());
            set("--chart-5", "#6e5ce6".into());
        }
        _ => {}
    }
    v.iter().map(|(k, val)| format!("  {k}: {val};\n")).collect()
}

/// 사용자 radius 지정 시 배지 모서리도 맞춘다(0px 각진 설정에서 알약 배지만
/// 둥글게 남지 않게 — 테마 배지 반경과 --radius 중 작은 쪽).
fn badge_override_css(settings: &SettingsValues) -> String {
    match radius_override(settings) {
        Some(_) => ":root { --theme-badge-radius: min(var(--radius), 6px); }\n".to_string(),
        None => String::new(),
    }
}

/// 다크 이벤트 톤 — 라이트용 파스텔(chip_tint, 흰색 혼합)은 어두운 표면에서
/// 눈부시게 떠서 표면 혼합으로 대체한다(인라인 `--ev`·!important — 인라인 색을 이긴다).
const DARK_EVENT_CSS: &str = "\
.wblock[style*='--ev'] { background: color-mix(in srgb, var(--ev) 30%, var(--surface-solid)) !important;\
  color: color-mix(in srgb, var(--ev) 35%, #ffffff) !important; }\n\
.wblock.past[style*='--ev'] { background: color-mix(in srgb, var(--ev) 12%, var(--surface-solid)) !important;\
  color: color-mix(in srgb, var(--ink) 62%, var(--surface-solid)) !important; }\n\
.mbar, .dayband .chip, .band .chip { background: color-mix(in srgb, var(--ev, var(--accent)) 70%, #000) !important;\
  color: var(--ev-ink-d, #fff) !important; }\n";

/// 생활 대시보드 토큰(스펙 2026-10-04 §6) — 납기=파랑·구독=보라·인간관계=초록.
/// 라이트/다크 자동: 배경 파생이 var(--surface-solid)와 color-mix라 다크
/// 블록(`--surface-solid` 교체)만으로 뒤따른다. 별도 다크 정의는 없다.
const LIFE_CSS: &str = ":root { \
  --life-bill: #3b82f6; --life-sub: #8b5cf6; --life-person: #22c55e; \
  --life-bill-bg: color-mix(in srgb, var(--life-bill) 14%, var(--surface-solid)); \
  --life-sub-bg: color-mix(in srgb, var(--life-sub) 14%, var(--surface-solid)); \
  --life-person-bg: color-mix(in srgb, var(--life-person) 14%, var(--surface-solid)); }\n";

fn block_css(settings: &SettingsValues, r: &Resolved) -> String {
    let design = design_theme(&settings.design_theme);
    format!(
        ":root {{\n{}{}{}}}\n",
        primitives_css(&r.primitives),
        semantic_css(r),
        preset_css(design.preset, r.native_preset, r.dark)
    )
}

/// 설정 → 전체 테마 CSS(`:root` 토큰 + 필요 시 system 다크 미디어 블록).
/// app() 주입점 1곳에서만 쓴다(단일 출처).
pub(crate) fn root_css(settings: &SettingsValues) -> String {
    let design = design_theme(&settings.design_theme);
    let font = effective_font(settings);
    let mut css = format!(
        ":root {{\n{}  --hour-h: {}px; --half-line: {};\n}}\n",
        tokens_css(design, font, &effective_radius(settings)),
        crate::viewmodel::hour_px(settings),
        // 넉넉한 칸(56px+)엔 30분 보조선(RSI 20) — 기본·촘촘은 선 없음(밀도 유지).
        if crate::viewmodel::hour_px(settings) >= 56.0 { "color-mix(in srgb, var(--line) 60%, transparent)" } else { "transparent" }
    );
    let has_ct = color_theme(&settings.color_theme).is_some();
    match (has_ct, mode(settings)) {
        (false, Mode::System) => {
            css += &block_css(settings, &resolve(settings, false));
            css += "@media (prefers-color-scheme: dark) {\n";
            css += &block_css(settings, &resolve(settings, true));
            css += DARK_EVENT_CSS;
            css += "}\n";
        }
        _ => {
            let r = resolve(settings, mode(settings) == Mode::Dark);
            css += &block_css(settings, &r);
            if r.dark {
                css += DARK_EVENT_CSS;
            }
        }
    }
    css += LIFE_CSS;
    css + &badge_override_css(settings)
}

/// 본체 "배경만 투명" 토큰 덮어쓰기 — 면 토큰(--bg·--surface*)을 투명하게 하고
/// 알파는 **맨 바깥 한 겹(.appwrap)만** 진다(겹칠수록 진해지는 영역별 차이 방지).
/// 팝오버·모달은 `--surface-solid`로 불투명 유지. alpha ≥ 0.999면 빈 문자열.
pub(crate) fn translucent_css(alpha: f64) -> String {
    if alpha >= 0.999 {
        return String::new();
    }
    let pct = (alpha.clamp(0.0, 1.0) * 100.0).round();
    format!(
        ":root {{ --bg: transparent; --surface: transparent; \
         --surface-2: color-mix(in srgb, var(--ink) 4%, transparent); \
         --surface-3: color-mix(in srgb, var(--ink) 8%, transparent); \
         --theme-app-bg: transparent; --theme-card-bg: transparent; --theme-topbar-bg: transparent; \
         --theme-table-head-bg: transparent; }}\n\
         html, body {{ background: transparent !important; }}\n\
         .appwrap {{ background: color-mix(in srgb, var(--bg-solid) {pct}%, transparent) !important; }}\n\
         .editor, .settings, .search-box, .help, .hovercard, .drag-confirm, .sb-quick-menu, .bell-panel, .detail, .life-pop \
         {{ background: var(--surface-solid) !important; }}"
    )
}

// ───────────────────────────── 설정 미리보기 ─────────────────────────────

/// 디자인 테마 카드 미리보기 색·토큰(정본 SettingsModal 미니 앱 프리뷰 입력).
pub(crate) struct Preview {
    pub bg: String,
    pub surface: String,
    pub surface_2: String,
    pub line: String,
    pub ink: String,
    pub dim: String,
    pub accent: String,
    pub accent_soft: String,
    pub warning: String,
    pub radius: String,
    pub shadow: &'static str,
    pub font_stack: &'static str,
    pub font_label: &'static str,
}

/// `theme_id`를 골랐을 때의 모습 — 현재 강조색·명암 설정을 반영한다(컬러 테마는
/// 디자인 테마 선택 시 해제되므로 미리보기에서 제외).
pub(crate) fn design_preview(settings: &SettingsValues, theme_id: &str, dark: bool) -> Preview {
    let mut s = settings.clone();
    s.design_theme = theme_id.to_string();
    s.color_theme = String::new();
    let r = resolve(&s, dark);
    let t = design_theme(theme_id);
    let font = FONTS.iter().find(|f| f.id == t.default_font).unwrap_or(&FONTS[0]);
    Preview {
        bg: r.bg,
        surface: r.surface,
        surface_2: r.surface_2,
        line: r.line,
        ink: r.ink,
        dim: r.dim,
        accent: r.accent,
        accent_soft: r.accent_soft,
        warning: r.warning,
        radius: radius_override(settings).map_or_else(|| t.radius.to_string(), |n| format!("{n}px")),
        shadow: t.shadow_sm,
        font_stack: font.stack,
        font_label: font.name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(design: &str, theme: &str, accent: &str) -> SettingsValues {
        SettingsValues {
            design_theme: design.to_string(),
            theme: theme.to_string(),
            accent: accent.to_string(),
            ..SettingsValues::default()
        }
    }

    /// KLIC 행 presets.ts 실측값 문자열 일치(상시 실행 핀).
    #[test]
    fn klic_row_pins_match_presets_ts() {
        let klic = design_theme("klic");
        assert_eq!(klic.colors.accent, "#2E6BFF");
        assert_eq!(klic.colors.bg_secondary, "#F4F6FA");
        assert_eq!(klic.colors.border_default, "#ECEEF3");
        assert_eq!(klic.radius, "14px");
        assert_eq!(klic.shadow_md, "0 14px 32px rgba(26, 29, 41, 0.1)");
        assert_eq!(klic.default_font, "Paperlogy");
        assert_eq!(COLOR_THEMES.len(), 20);
        assert_eq!(COLOR_THEMES.iter().filter(|t| t.is_dark).count(), 10);
    }

    /// 전 조합에서 앱 CSS가 참조하는 토큰이 모두 정의된다.
    #[test]
    fn root_css_defines_all_tokens() {
        let mut cases = vec![];
        for d in ["default", "toss", "notion", "klic"] {
            for m in ["light", "dark", "system"] {
                cases.push(settings(d, m, "theme"));
            }
        }
        let mut ct = settings("toss", "light", "theme");
        ct.color_theme = "dracula".into();
        cases.push(ct);
        for s in cases {
            let css = root_css(&s);
            for var in [
                "--p-bg-primary:", "--p-accent:", "--bg:", "--bg-solid:", "--surface:", "--surface-solid:",
                "--surface-2:", "--surface-3:", "--line:", "--line-strong:", "--ink:", "--ink-2:", "--dim:",
                "--disabled:", "--accent:", "--accent-hover:", "--accent-soft:", "--on-accent:",
                "--accent-tint:", "--block-bg:", "--block-hover:", "--focus-ring:", "--selection-bg:",
                "--success:", "--warning:", "--danger:", "--info:", "--on-danger:", "--danger-soft:",
                "--overlay:", "--vol:", "--vol-strong:", "--vol-card:", "--scrollbar-thumb:", "--radius:", "--radius-sm:", "--radius-md:",
                "--radius-xl:", "--shadow-xs:", "--shadow-sm:", "--shadow-md:", "--shadow-lg:",
                "--shadow-xl:", "--font-sans:", "--font-mono:", "--theme-app-bg:", "--theme-card-bg:",
                "--theme-modal-bg:", "--theme-modal-animation:", "--theme-topbar-bg:",
                "--theme-table-head-bg:", "--theme-table-row-hover:", "--theme-form-bg:",
                "--theme-tab-active-bg:", "--theme-badge-radius:", "--theme-calendar-today-bg:",
                "--chart-1:", "color-scheme:",
                "--life-bill:", "--life-sub:", "--life-person:",
                "--life-bill-bg:", "--life-sub-bg:", "--life-person-bg:",
            ] {
                assert!(css.contains(var), "누락 {var} ({}/{}/{})\n{css}", s.design_theme, s.theme, s.color_theme);
            }
        }
    }

    /// klic 라이트 — 표면 계층(bg=밝기 낮은 쪽)·토큰·네이티브 프리셋.
    #[test]
    fn klic_light_mapping() {
        let css = root_css(&settings("klic", "light", "theme"));
        assert!(css.contains("--bg: #F4F6FA;"));
        assert!(css.contains("--surface: #FFFFFF;"));
        assert!(css.contains("--surface-2: #F2F4F8;"));
        assert!(css.contains("--line: #ECEEF3;"));
        assert!(css.contains("--ink: #1A1D29;"));
        assert!(css.contains("--dim: #8B92A3;"));
        assert!(css.contains("--accent: #2E6BFF;"));
        assert!(css.contains("--accent-soft: #E8F0FF;"));
        assert!(css.contains("--on-accent: #FFFFFF;"));
        assert!(css.contains("--radius: 14px;"));
        assert!(css.contains("--theme-tab-active-text: #008f82;"), "klic 네이티브 민트 탭");
        assert!(css.contains("'Paperlogy'"), "klic 기본 글꼴");
        assert!(css.contains("color-scheme: light;"));
        assert!(!css.contains("@media"));
    }

    /// 다크 — 정본 .dark 팔레트 + 테마 비색 토큰 유지, 라이트 리터럴 미사용.
    #[test]
    fn dark_uses_base_palette_and_keeps_tokens() {
        let css = root_css(&settings("klic", "dark", "theme"));
        assert!(css.contains("--bg: #0D1117;"));
        assert!(css.contains("--surface: #161B22;"));
        assert!(css.contains("--ink: #E6EDF3;"));
        assert!(css.contains("--radius: 14px;"), "비색 토큰 유지");
        assert!(css.contains("--accent: #2E6BFF;"), "테마 고유 accent 유지");
        assert!(!css.contains("#e0f7f3"), "라이트 민트 탭 리터럴이 다크에 새지 않는다");
        assert!(!css.contains("--theme-card-bg: #ffffff"));
        assert!(css.contains("color-scheme: dark;"));
        assert!(css.contains(".wblock[style*='--ev']"), "다크 이벤트 톤");
        let d = root_css(&settings("default", "dark", "theme"));
        assert!(d.contains("--accent: #5B9BD5;"), "default 다크 = 정본 dark primary");
        assert!(d.contains("--on-accent: #0D1117;"), "밝은 accent 위 글자는 어둡게");
    }

    /// system — 라이트 블록 + prefers-color-scheme 다크 블록.
    #[test]
    fn system_mode_emits_media_block() {
        let css = root_css(&settings("toss", "system", "theme"));
        let (light, dark) = css.split_once("@media (prefers-color-scheme: dark)").expect("미디어 블록");
        assert!(light.contains("--bg: #f9fafb;"));
        assert!(dark.contains("--bg: #0D1117;"));
        assert!(dark.contains(".wblock[style*='--ev']"));
        assert!(!light.contains(".wblock[style*='--ev']"));
    }

    /// 컬러 테마 — 전체 팔레트 덮어쓰기·명암은 테마가 결정·디자인 radius 유지.
    #[test]
    fn color_theme_overrides_palette() {
        let mut s = settings("toss", "light", "rose");
        s.color_theme = "dracula".into();
        let css = root_css(&s);
        assert!(css.contains("--bg: #21222c;"), "어두운 쪽이 바닥");
        assert!(css.contains("--surface: #282a36;"));
        assert!(css.contains("--accent: #bd93f9;"), "컬러 테마 accent가 강조색보다 우선");
        assert!(css.contains("--dim: #e2e2dc;"), "readableMuted — 다크는 textSecondary");
        assert!(css.contains("--radius: 12px;"), "디자인 테마 비색 토큰 유지");
        assert!(css.contains("color-scheme: dark;"));
        assert!(!css.contains("@media"));
        let mut l = settings("klic", "dark", "theme");
        l.color_theme = "solarized-light".into();
        let lc = root_css(&l);
        assert!(lc.contains("color-scheme: light;"), "라이트 컬러 테마는 다크 모드여도 라이트");
        assert!(lc.contains("--bg: #eee8d5;"));
        assert!(!lc.contains("#e0f7f3"), "컬러 테마에서는 프리셋 라이트 리터럴 미사용");
    }

    /// 강조색 — 프리셋(라이트 primary / 다크 light)·사용자 hex·무효값 폴백.
    #[test]
    fn accent_presets_custom_and_fallback() {
        let css = root_css(&settings("klic", "light", "violet"));
        assert!(css.contains("--accent: #6F42C1;"));
        assert!(css.contains("--accent-hover: #5A32A3;"));
        let dark = root_css(&settings("klic", "dark", "violet"));
        assert!(dark.contains("--accent: #9775D6;"));
        let amber = root_css(&settings("klic", "light", "amber"));
        assert!(amber.contains("--on-accent: #0D1117;"), "앰버 위 글자 어둡게: {amber}");
        let custom = root_css(&settings("klic", "light", "#3366CC"));
        assert!(custom.contains("--accent: #3366CC;"));
        assert!(custom.contains("--accent-tint: rgba(51,102,204,.05);"));
        // #3366CC×0.10+白 = #EBF0FA, ×0.20 = #D6E0F5.
        assert!(custom.contains("--block-bg: #EBF0FA;"), "{custom}");
        assert!(custom.contains("--block-hover: #D6E0F5;"));
        let bad = root_css(&settings("toss", "light", "not-a-color"));
        assert!(bad.contains("--accent: #3182f6;"), "무효값은 테마 기본");
    }

    #[test]
    fn unknown_design_theme_falls_back_to_klic() {
        let css = root_css(&settings("garbage", "light", "theme"));
        assert!(css.contains("--bg: #F4F6FA;"));
    }

    #[test]
    fn font_selection_and_design_default() {
        let mut s = settings("toss", "light", "theme");
        assert_eq!(effective_font(&s).id, "Spoqa Han Sans Neo");
        s.font = "Gmarket Sans".into();
        assert_eq!(effective_font(&s).id, "Gmarket Sans");
        assert!(root_css(&s).contains("--font-sans: 'Gmarket Sans'"));
        s.font = "IBM Plex Sans KR".into();
        assert_eq!(effective_font(&s).id, "Spoqa Han Sans Neo", "목록 밖 글꼴은 테마 기본");
    }

    #[test]
    fn 사용자_글꼴에도_cjk_폴백이_붙는다() {
        let mut s = settings("toss", "light", "theme");
        s.font = "Gmarket Sans".into();
        let css = root_css(&s);
        assert!(css.contains("--font-sans: 'Gmarket Sans'"), "기존 단언 유지");
        assert!(css.contains("'Hiragino Sans'"));
        assert!(css.contains("'Microsoft YaHei UI'"));
    }

    /// 글꼴 파일 — 모든 @font-face url이 번들 표에 있고 MIME이 맞다, 경로 탐색 차단.
    #[test]
    fn radius_override_and_scale() {
        let mut s = settings("klic", "light", "theme");
        assert!(root_css(&s).contains("--radius: 14px;"), "테마 기본");
        s.radius = "0".into();
        let css = root_css(&s);
        assert!(css.contains("--radius: 0px;"));
        assert!(css.contains("--radius-sm: max(min(var(--radius), 4px), calc(var(--radius) - 4px));"), "0이면 파생도 0");
        assert!(css.contains("--theme-badge-radius: min(var(--radius), 6px);"));
        s.radius = "20".into();
        assert!(root_css(&s).contains("--radius: 20px;"));
        s.radius = "13".into();
        assert!(root_css(&s).contains("--radius: 14px;"), "목록 밖 값은 테마 기본");
        s.radius = "abc".into();
        assert_eq!(radius_override(&s), None);
        s.radius = "8px".into();
        assert_eq!(radius_override(&s), Some(8));
        s.design_theme = "default".into();
        s.radius = String::new();
        assert!(root_css(&s).contains("--radius: 6px;"));
    }

    #[test]
    fn aux_font_head_follows_settings() {
        let mut s = settings("toss", "light", "theme");
        set_current_font(&s);
        assert!(aux_window_font_head().contains("font-family: 'Spoqa Han Sans Neo'"));
        s.font = "Gmarket Sans".into();
        set_current_font(&s);
        let h = aux_window_font_head();
        assert!(h.contains("font-family: 'Gmarket Sans'") && h.contains("@font-face"));
    }

    #[test]
    fn font_assets_cover_font_faces() {
        for part in FONT_FACE_CSS.split("url('").skip(1) {
            let path = &part[..part.find('\'').unwrap()];
            let (bytes, mime) = font_asset(path).unwrap_or_else(|| panic!("번들 누락 {path}"));
            assert!(bytes.len() > 10_000, "{path}");
            assert!(mime.starts_with("font/"));
        }
        assert!(font_asset("/fonts/../Cargo.toml").is_none());
        assert!(font_asset("/fonts/nope.woff2").is_none());
    }

    #[test]
    fn translucent_css_uses_solid_tokens() {
        assert_eq!(translucent_css(1.0), "");
        let t = translucent_css(0.6);
        assert!(t.contains(".appwrap { background: color-mix(in srgb, var(--bg-solid) 60%, transparent) !important; }"), "{t}");
        assert!(t.contains("--surface: transparent"));
        assert!(t.contains(".editor, .settings"));
    }

    #[test]
    fn ev_ink_picks_readable_text() {
        assert_eq!(ev_ink_vars("#F6BF26"), ";--ev-ink:#0D1117;--ev-ink-d:#0D1117", "노랑 — 어두운 글자");
        assert_eq!(ev_ink_vars("#3F51B5"), ";--ev-ink:#FFFFFF;--ev-ink-d:#FFFFFF");
        assert_eq!(ev_ink_vars("bad"), "");
    }

    /// 왼쪽 색 띠 금지(사용자 지적 — AI 슬롭) — 앱 CSS·테마 산출 어디에도 왼쪽 안쪽 띠
    /// (`inset Npx 0 0 …`)나 색 있는 굵은 `border-left`가 없다. 볼륨은 오른쪽·오른쪽 아래 음영.
    #[test]
    fn no_left_accent_stripes() {
        let css = crate::styles::CSS;
        for (i, _) in css.match_indices("inset ") {
            let tail = &css[i + 6..(i + 24).min(css.len())];
            let first = tail.split_whitespace().next().unwrap_or("");
            let second = tail.split_whitespace().nth(1).unwrap_or("");
            let third = tail.split_whitespace().nth(2).unwrap_or("");
            let px = first.trim_end_matches("px").parse::<f64>().unwrap_or(0.0);
            assert!(!(px > 0.0 && second == "0" && third.starts_with('0')), "왼쪽 띠: …{}…", &css[i..(i + 40).min(css.len())]);
        }
        for (i, _) in css.match_indices("border-left:") {
            let decl = &css[i..(i + 60).min(css.len())];
            assert!(decl.contains("1px solid var(--line)") || decl.contains("2px solid var(--dim)"), "색 있는 왼쪽 보더: {decl}");
        }
        let root = root_css(&settings("klic", "light", "theme"));
        assert!(root.contains("--vol: inset -14px -12px"), "오른쪽 아래 볼륨 토큰");
    }

    #[test]
    fn contrast_and_on_color() {
        assert!((contrast(WHITE, BLACK) - 21.0).abs() < 0.01);
        assert_eq!(on_color((0x2E, 0x6B, 0xFF)), "#FFFFFF");
        assert_eq!(on_color((0xF5, 0x9E, 0x0B)), ON_ACCENT_DARK);
        assert_eq!(on_color((0x5B, 0x9B, 0xD5)), ON_ACCENT_DARK);
    }

    /// 모든 컬러 테마 — 본문 글자 대비 4.5:1 이상(가독성 회귀 가드).
    #[test]
    fn color_themes_body_text_is_readable() {
        for ct in &COLOR_THEMES {
            let (_, surface) = surfaces(&ct.colors);
            let c = contrast(parse_hex_color(surface).unwrap(), parse_hex_color(ct.colors.text_primary).unwrap());
            assert!(c >= 4.5, "{} 본문 대비 {c:.2}", ct.id);
        }
    }

    #[test]
    fn parse_hex_color_multibyte_is_none_not_panic() {
        assert_eq!(parse_hex_color("#2E6BFF"), Some((0x2E, 0x6B, 0xFF)));
        assert_eq!(parse_hex_color("가나"), None);
        assert_eq!(parse_hex_color("#가나"), None);
        assert_eq!(parse_hex_color("#2E6BF"), None);
        assert_eq!(parse_hex_color(""), None);
    }

    #[test]
    fn default_accent_single_source() {
        assert_eq!(crate::state::SettingsValues::default().accent, DEFAULT_ACCENT);
        assert!(parse_hex_color(FALLBACK_ACCENT).is_some());
    }

    // ── presets.ts 자동 diff — KLIC-Todak 클론을 직접 파싱해 4 디자인 테마 +
    // 20 컬러 테마가 표와 문자열 일치하는지 검증. 경로는 KLIC_TODAK_PRESETS로
    // 재지정(기본 /tmp/klic-todak). 클론이 없으면 스킵.

    fn presets_path() -> String {
        std::env::var("KLIC_TODAK_PRESETS")
            .unwrap_or_else(|_| "/tmp/klic-todak/src/lib/themes/presets.ts".to_string())
    }

    fn extract_block<'a>(src: &'a str, name: &str) -> &'a str {
        let start = src.find(&format!("const {name}:")).unwrap_or_else(|| panic!("presets.ts에 {name} 없음"));
        let end = src[start..].find("\n}").map(|i| start + i).expect("블록 종료 없음");
        &src[start..end]
    }

    fn field_str(block: &str, key: &str) -> String {
        let pat = format!("{key}: '");
        let i = block.find(&pat).unwrap_or_else(|| panic!("{key} 필드 없음"));
        let rest = &block[i + pat.len()..];
        rest[..rest.find('\'').expect("닫는 따옴표")].to_string()
    }

    fn color_pairs(c: &ThemeColors) -> [(&'static str, &'static str); 17] {
        [
            ("bgPrimary", c.bg_primary), ("bgSecondary", c.bg_secondary), ("bgTertiary", c.bg_tertiary),
            ("bgHover", c.bg_hover), ("textPrimary", c.text_primary), ("textSecondary", c.text_secondary),
            ("textMuted", c.text_muted), ("textDisabled", c.text_disabled), ("accent", c.accent),
            ("accentHover", c.accent_hover), ("accentLight", c.accent_light), ("success", c.success),
            ("warning", c.warning), ("error", c.error), ("info", c.info),
            ("borderDefault", c.border_default), ("borderHover", c.border_hover),
        ]
    }

    #[test]
    fn presets_ts_auto_diff() {
        let path = presets_path();
        let Ok(src) = std::fs::read_to_string(&path) else {
            eprintln!("skip: presets.ts 없음({path}) — KLIC-Todak 클론 후 재실행");
            return;
        };
        for (name, t) in [
            ("defaultDesignTheme", &DESIGN_THEMES[0]),
            ("tossDesignTheme", &DESIGN_THEMES[1]),
            ("notionDesignTheme", &DESIGN_THEMES[2]),
            ("klicDesignTheme", &DESIGN_THEMES[3]),
        ] {
            let b = extract_block(&src, name);
            assert_eq!(field_str(b, "id"), t.id);
            assert_eq!(field_str(b, "componentPresetId"), t.preset);
            for (k, want) in color_pairs(&t.colors) {
                assert_eq!(field_str(b, k), want, "{name}.{k}");
            }
            for (k, want) in [
                ("radius", t.radius), ("shadowXs", t.shadow_xs), ("shadowSm", t.shadow_sm),
                ("shadowBase", t.shadow_base), ("shadowMd", t.shadow_md), ("shadowLg", t.shadow_lg),
                ("shadowXl", t.shadow_xl),
            ] {
                assert_eq!(field_str(b, k), want, "{name}.{k}");
            }
        }
        for ct in &COLOR_THEMES {
            let i = src.find(&format!("id: '{}'", ct.id)).unwrap_or_else(|| panic!("{} 없음", ct.id));
            let b = &src[i..i + src[i..].find("\n}").unwrap()];
            assert_eq!(field_str(b, "name"), ct.name);
            assert_eq!(b.contains("isDark: true"), ct.is_dark, "{}", ct.id);
            for (k, want) in color_pairs(&ct.colors) {
                assert_eq!(field_str(b, k), want, "{}.{k}", ct.id);
            }
        }
    }
}
