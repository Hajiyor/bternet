//! BterNet design tokens, curated low-eye-strain themes, refined accents, sleek scrollbars, and BiDi helpers.

use iced::font::{Family, Weight};
use iced::widget::scrollable::{self, Rail, Scroller};
use iced::widget::text::Shaping;
use iced::widget::{button, container, horizontal_space, text, text_input};
use iced::{Background, Border, Color, Element, Font, Length, Shadow, Vector};

use crate::state::LangChoice;

pub const SCALE: f32 = 1.18;
pub const WIN_W: f32 = 464.0;
pub const SIDEBAR_W: f32 = 416.0;
pub const EXPANDED_W: f32 = WIN_W + SIDEBAR_W;
pub const WIN_H: f32 = 802.0;

pub const fn s(px: f32) -> f32 {
    px * SCALE
}

pub fn ui_font(weight: Weight) -> Font {
    Font {
        family: Family::Name("Vazirmatn"),
        weight,
        ..Font::DEFAULT
    }
}

pub fn mono_font() -> Font {
    Font {
        family: Family::Name("Cascadia Mono"),
        ..Font::DEFAULT
    }
}

/// Anchors the iced 0.13 paragraph box at x=0 (`\u{200E}`) while isolating the
/// content as true Right-to-Left (`\u{2067}...\u{2069}`), so mixed Persian +
/// English sentences (e.g. "جعل دامنه‌ی SNI روی هسته Xray") read in exact RTL order.
pub fn fa(content: &str) -> String {
    format!("\u{200E}\u{2067}{content}\u{2069}")
}

/// Formats a UI string according to the active language direction.
pub fn bidi_for(lang: LangChoice, content: &str) -> String {
    if matches!(lang, LangChoice::Fa) {
        fa(content)
    } else {
        content.to_owned()
    }
}

pub fn txt<'a>(content: impl Into<String>, size: f32, weight: Weight, color: Color) -> text::Text<'a> {
    text(fa(&content.into()))
        .size(s(size))
        .font(ui_font(weight))
        .shaping(Shaping::Advanced)
        .color(color)
}

/// Language-aware text helper: applies RTL BiDi isolation for Persian and natural LTR for En/Ru/Zh.
pub fn txt_for<'a>(
    lang: LangChoice,
    content: impl Into<String>,
    size: f32,
    weight: Weight,
    color: Color,
) -> text::Text<'a> {
    let raw = content.into();
    let formatted = bidi_for(lang, &raw);
    text(formatted)
        .size(s(size))
        .font(ui_font(weight))
        .shaping(Shaping::Advanced)
        .color(color)
}

pub fn mono<'a>(content: impl Into<String>, size: f32, color: Color) -> text::Text<'a> {
    text(content.into())
        .size(s(size))
        .font(mono_font())
        .color(color)
}

pub fn divider<'a, M: 'a>(color: Color) -> Element<'a, M> {
    container(horizontal_space())
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            ..Default::default()
        })
        .into()
}

pub fn vscroll_dir() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(3.5)
            .scroller_width(3.5)
            .margin(1.0),
    )
}

pub fn scroll_style(p: Palette) -> impl Fn(&iced::Theme, scrollable::Status) -> scrollable::Style {
    move |_, status| {
        let hovered = matches!(
            status,
            scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. }
        );
        let scroller_color = if hovered {
            with_alpha(p.accent, 0.55)
        } else {
            with_alpha(p.muted, 0.22)
        };
        let rail = Rail {
            background: None,
            border: Border::default(),
            scroller: Scroller {
                color: scroller_color,
                border: Border {
                    radius: 99.0.into(),
                    ..Default::default()
                },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
        }
    }
}

pub fn input_style(p: Palette) -> impl Fn(&iced::Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let border_color = match status {
            text_input::Status::Focused => p.accent,
            text_input::Status::Hovered => p.border,
            _ => p.border2,
        };
        text_input::Style {
            background: Background::Color(p.panel2),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: s(9.0).into(),
            },
            icon: p.muted,
            placeholder: p.muted,
            value: p.text,
            selection: with_alpha(p.accent, 0.26),
        }
    }
}

pub fn card_style(p: Palette, radius: f32) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.panel)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(radius).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, if p.is_dark { 0.16 } else { 0.06 }),
            offset: Vector::new(0.0, s(3.0)),
            blur_radius: s(12.0),
        },
        ..Default::default()
    }
}

pub fn card2_style(p: Palette, radius: f32) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.panel2)),
        border: Border {
            color: p.border2,
            width: 1.0,
            radius: s(radius).into(),
        },
        ..Default::default()
    }
}

pub fn ghost_btn_style(
    p: Palette,
    radius: f32,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    let hover_bg = mix_srgb(p.panel2, p.text, if p.is_dark { 0.06 } else { 0.05 });
    move |_, status| button::Style {
        background: Some(Background::Color(match status {
            button::Status::Hovered | button::Status::Pressed => hover_bg,
            _ => p.panel2,
        })),
        border: Border {
            color: match status {
                button::Status::Hovered | button::Status::Pressed => p.border,
                _ => p.border2,
            },
            width: 1.0,
            radius: s(radius).into(),
        },
        text_color: p.text,
        ..Default::default()
    }
}

pub fn primary_btn_style(
    p: Palette,
    radius: f32,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(if hovered {
                Background::Color(p.accent_end)
            } else {
                p.accent_gradient()
            }),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: s(radius).into(),
            },
            shadow: if hovered {
                Shadow {
                    color: with_alpha(p.accent, if p.is_dark { 0.24 } else { 0.18 }),
                    offset: Vector::new(0.0, s(3.0)),
                    blur_radius: s(10.0),
                }
            } else {
                Shadow::default()
            },
            text_color: p.on_accent,
        }
    }
}

pub fn nav_dock_style(p: Palette) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.panel)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(22.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, if p.is_dark { 0.34 } else { 0.08 }),
            offset: Vector::new(0.0, s(5.0)),
            blur_radius: s(16.0),
        },
        ..Default::default()
    }
}

pub fn nav_pill_style(
    p: Palette,
    active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    let active_bg = mix_srgb(p.panel, p.accent, if p.is_dark { 0.15 } else { 0.13 });
    let active_hover_bg = mix_srgb(p.panel, p.accent, if p.is_dark { 0.20 } else { 0.18 });
    let active_bd = mix_srgb(p.panel, p.accent, if p.is_dark { 0.32 } else { 0.30 });
    let hover_bg = mix_srgb(p.panel, p.text, if p.is_dark { 0.06 } else { 0.05 });
    let press_bg = mix_srgb(p.panel, p.text, if p.is_dark { 0.10 } else { 0.08 });

    move |_, status| {
        if active {
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => active_hover_bg,
                _ => active_bg,
            };
            button::Style {
                background: Some(Background::Color(bg)),
                border: Border {
                    color: active_bd,
                    width: 1.0,
                    radius: s(17.0).into(),
                },
                text_color: p.chip_tx,
                ..Default::default()
            }
        } else {
            let bg = match status {
                button::Status::Hovered => Some(Background::Color(hover_bg)),
                button::Status::Pressed => Some(Background::Color(press_bg)),
                _ => None,
            };
            button::Style {
                background: bg,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 1.0,
                    radius: s(17.0).into(),
                },
                text_color: p.muted,
                ..Default::default()
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeName {
    Betrnet,
    Dark,
    Carbon,
    Light,
    Latte,
    Midnight,
    Nord,
    Plum,
    Sand,
}

impl ThemeName {
    pub const ALL: [ThemeName; 9] = [
        ThemeName::Betrnet,
        ThemeName::Dark,
        ThemeName::Carbon,
        ThemeName::Light,
        ThemeName::Latte,
        ThemeName::Midnight,
        ThemeName::Nord,
        ThemeName::Plum,
        ThemeName::Sand,
    ];

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "dark" => ThemeName::Dark,
            "carbon" | "oled" => ThemeName::Carbon,
            "light" => ThemeName::Light,
            "latte" | "cream" => ThemeName::Latte,
            "midnight" => ThemeName::Midnight,
            "nord" => ThemeName::Nord,
            "plum" => ThemeName::Plum,
            "sand" => ThemeName::Sand,
            _ => ThemeName::Betrnet,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            ThemeName::Betrnet => "betrnet",
            ThemeName::Dark => "dark",
            ThemeName::Carbon => "carbon",
            ThemeName::Light => "light",
            ThemeName::Latte => "latte",
            ThemeName::Midnight => "midnight",
            ThemeName::Nord => "nord",
            ThemeName::Plum => "plum",
            ThemeName::Sand => "sand",
        }
    }

    pub fn label_fa(self) -> &'static str {
        crate::i18n::theme_name(LangChoice::Fa, self)
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, ThemeName::Light | ThemeName::Latte)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentName {
    Green,
    Blue,
    Teal,
    Indigo,
    Amber,
    Rose,
}

impl AccentName {
    pub const ALL: [AccentName; 6] = [
        AccentName::Green,
        AccentName::Blue,
        AccentName::Teal,
        AccentName::Indigo,
        AccentName::Amber,
        AccentName::Rose,
    ];

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "blue" | "cyan" | "sky" => AccentName::Blue,
            "teal" => AccentName::Teal,
            "indigo" | "violet" | "purple" => AccentName::Indigo,
            "amber" | "gold" | "orange" => AccentName::Amber,
            "rose" | "coral" | "pink" => AccentName::Rose,
            _ => AccentName::Green,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            AccentName::Green => "green",
            AccentName::Blue => "blue",
            AccentName::Teal => "teal",
            AccentName::Indigo => "indigo",
            AccentName::Amber => "amber",
            AccentName::Rose => "rose",
        }
    }

    pub fn label_fa(self) -> &'static str {
        crate::i18n::accent_name(LangChoice::Fa, self)
    }

    /// Refined, balanced, low-eye-strain accents tuned separately for dark and light themes.
    pub fn colors(self, dark: bool) -> AccentPalette {
        if dark {
            match self {
                AccentName::Green => AccentPalette {
                    main: rgb(0x34, 0xB8, 0x7A),
                    end: rgb(0x27, 0x9B, 0x65),
                    text: rgb(0x7C, 0xD8, 0xA9),
                    on_accent: rgb(0x09, 0x17, 0x10),
                },
                AccentName::Blue => AccentPalette {
                    main: rgb(0x4C, 0x9E, 0xEB),
                    end: rgb(0x38, 0x83, 0xCC),
                    text: rgb(0x8C, 0xC4, 0xF5),
                    on_accent: rgb(0x0A, 0x14, 0x20),
                },
                AccentName::Teal => AccentPalette {
                    main: rgb(0x39, 0xA9, 0xA3),
                    end: rgb(0x2B, 0x8C, 0x87),
                    text: rgb(0x7D, 0xD3, 0xCE),
                    on_accent: rgb(0x08, 0x17, 0x16),
                },
                AccentName::Indigo => AccentPalette {
                    main: rgb(0x84, 0x7C, 0xE6),
                    end: rgb(0x6B, 0x63, 0xCC),
                    text: rgb(0xB4, 0xAE, 0xF5),
                    on_accent: rgb(0x0F, 0x0D, 0x1F),
                },
                AccentName::Amber => AccentPalette {
                    main: rgb(0xD9, 0x9B, 0x4E),
                    end: rgb(0xBF, 0x82, 0x38),
                    text: rgb(0xEC, 0xC2, 0x8B),
                    on_accent: rgb(0x1A, 0x12, 0x07),
                },
                AccentName::Rose => AccentPalette {
                    main: rgb(0xD9, 0x71, 0x84),
                    end: rgb(0xBE, 0x58, 0x6B),
                    text: rgb(0xEE, 0xA5, 0xB3),
                    on_accent: rgb(0x1B, 0x0C, 0x10),
                },
            }
        } else {
            match self {
                AccentName::Green => AccentPalette {
                    main: rgb(0x23, 0x8C, 0x5B),
                    end: rgb(0x1B, 0x72, 0x49),
                    text: rgb(0x16, 0x65, 0x40),
                    on_accent: rgb(0xF8, 0xFA, 0xFC),
                },
                AccentName::Blue => AccentPalette {
                    main: rgb(0x2A, 0x74, 0xBA),
                    end: rgb(0x20, 0x5E, 0x99),
                    text: rgb(0x1C, 0x54, 0x8A),
                    on_accent: rgb(0xF8, 0xFA, 0xFC),
                },
                AccentName::Teal => AccentPalette {
                    main: rgb(0x22, 0x7F, 0x7A),
                    end: rgb(0x1A, 0x67, 0x63),
                    text: rgb(0x16, 0x5C, 0x58),
                    on_accent: rgb(0xF8, 0xFA, 0xFC),
                },
                AccentName::Indigo => AccentPalette {
                    main: rgb(0x5B, 0x53, 0xB8),
                    end: rgb(0x4A, 0x43, 0x9B),
                    text: rgb(0x43, 0x3C, 0x91),
                    on_accent: rgb(0xF8, 0xFA, 0xFC),
                },
                AccentName::Amber => AccentPalette {
                    main: rgb(0xB0, 0x72, 0x24),
                    end: rgb(0x94, 0x5D, 0x19),
                    text: rgb(0x82, 0x51, 0x14),
                    on_accent: rgb(0xFA, 0xF8, 0xF5),
                },
                AccentName::Rose => AccentPalette {
                    main: rgb(0xB5, 0x4A, 0x5F),
                    end: rgb(0x99, 0x3B, 0x4E),
                    text: rgb(0x87, 0x31, 0x43),
                    on_accent: rgb(0xFA, 0xF8, 0xF9),
                },
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AccentPalette {
    pub main: Color,
    pub end: Color,
    pub text: Color,
    pub on_accent: Color,
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg_top: Color,
    pub bg_bottom: Color,
    pub panel: Color,
    pub panel2: Color,
    pub border: Color,
    pub border2: Color,
    pub text: Color,
    pub muted: Color,
    pub tborder: Color,
    pub nav: Color,
    pub chip_bg: Color,
    pub chip_bd: Color,
    pub chip_tx: Color,
    pub menu_bg: Color,
    pub accent: Color,
    pub accent_end: Color,
    pub on_accent: Color,
    pub blue: Color,
    pub orange: Color,
    pub red: Color,
    pub toggle_off: Color,
    pub toggle_knob_off: Color,
}

impl Palette {
    /// Curated, low-fatigue sRGB palettes with clean surface elevation and crisp readability.
    pub fn of(theme: ThemeName, accent_name: AccentName) -> Self {
        let dark = theme.is_dark();
        let accent = accent_name.colors(dark);

        let (bg_top, bg_bottom, panel, panel2, border, border2, text, muted, tborder, nav, menu_bg) =
            match theme {
                // Deep muted forest-slate (brand theme without harsh neon green cast)
                ThemeName::Betrnet => (
                    rgb(0x0E, 0x19, 0x14),
                    rgb(0x09, 0x11, 0x0E),
                    rgb(0x13, 0x20, 0x1A),
                    rgb(0x10, 0x1B, 0x16),
                    rgb(0x21, 0x36, 0x2C),
                    rgb(0x1A, 0x2B, 0x23),
                    rgb(0xE4, 0xEF, 0xE9),
                    rgb(0x8A, 0xA3, 0x96),
                    rgb(0x1B, 0x2D, 0x25),
                    rgb(0x0B, 0x14, 0x10),
                    rgb(0x15, 0x24, 0x1D),
                ),
                // Clean neutral graphite/obsidian
                ThemeName::Dark => (
                    rgb(0x13, 0x14, 0x16),
                    rgb(0x0E, 0x0F, 0x11),
                    rgb(0x1A, 0x1C, 0x1F),
                    rgb(0x16, 0x18, 0x1B),
                    rgb(0x2A, 0x2E, 0x33),
                    rgb(0x22, 0x25, 0x2A),
                    rgb(0xE8, 0xEA, 0xED),
                    rgb(0x94, 0x9B, 0xA4),
                    rgb(0x22, 0x25, 0x2A),
                    rgb(0x11, 0x12, 0x14),
                    rgb(0x1D, 0x20, 0x24),
                ),
                // Pure soft OLED charcoal
                ThemeName::Carbon => (
                    rgb(0x0A, 0x0B, 0x0D),
                    rgb(0x07, 0x08, 0x09),
                    rgb(0x12, 0x14, 0x17),
                    rgb(0x0E, 0x10, 0x13),
                    rgb(0x22, 0x26, 0x2B),
                    rgb(0x1A, 0x1D, 0x21),
                    rgb(0xE4, 0xE7, 0xEB),
                    rgb(0x87, 0x8E, 0x99),
                    rgb(0x1B, 0x1E, 0x23),
                    rgb(0x09, 0x0A, 0x0C),
                    rgb(0x16, 0x19, 0x1D),
                ),
                // Soft cool-stone off-white (never blinding pure white, crystal-clear dark ink)
                ThemeName::Light => (
                    rgb(0xE9, 0xED, 0xF2),
                    rgb(0xE5, 0xEA, 0xF0),
                    rgb(0xF5, 0xF7, 0xFA),
                    rgb(0xED, 0xF0, 0xF5),
                    rgb(0xCD, 0xD5, 0xE0),
                    rgb(0xD8, 0xDF, 0xE8),
                    rgb(0x18, 0x20, 0x2B),
                    rgb(0x52, 0x60, 0x71),
                    rgb(0xD1, 0xD9, 0xE3),
                    rgb(0xF5, 0xF7, 0xFA),
                    rgb(0xF8, 0xFA, 0xFC),
                ),
                // Warm soft cream/parchment light theme
                ThemeName::Latte => (
                    rgb(0xEF, 0xEC, 0xE5),
                    rgb(0xEA, 0xE6, 0xDD),
                    rgb(0xF8, 0xF5, 0xEF),
                    rgb(0xF1, 0xED, 0xE5),
                    rgb(0xD9, 0xD2, 0xC5),
                    rgb(0xE3, 0xDD, 0xD1),
                    rgb(0x26, 0x21, 0x1B),
                    rgb(0x6A, 0x5F, 0x52),
                    rgb(0xDC, 0xD5, 0xC8),
                    rgb(0xF8, 0xF5, 0xEF),
                    rgb(0xFA, 0xF8, 0xF3),
                ),
                // Calm deep navy-slate
                ThemeName::Midnight => (
                    rgb(0x12, 0x19, 0x26),
                    rgb(0x0C, 0x11, 0x1B),
                    rgb(0x18, 0x22, 0x33),
                    rgb(0x14, 0x1C, 0x2B),
                    rgb(0x28, 0x37, 0x50),
                    rgb(0x20, 0x2D, 0x42),
                    rgb(0xE5, 0xEC, 0xF6),
                    rgb(0x8F, 0xA0, 0xB8),
                    rgb(0x20, 0x2C, 0x40),
                    rgb(0x0E, 0x14, 0x1F),
                    rgb(0x1B, 0x26, 0x39),
                ),
                // Cool muted nordic blue-gray
                ThemeName::Nord => (
                    rgb(0x1E, 0x24, 0x30),
                    rgb(0x1A, 0x1F, 0x29),
                    rgb(0x25, 0x2C, 0x3A),
                    rgb(0x21, 0x27, 0x34),
                    rgb(0x37, 0x41, 0x54),
                    rgb(0x2E, 0x36, 0x47),
                    rgb(0xE5, 0xE9, 0xF0),
                    rgb(0x96, 0xA2, 0xB4),
                    rgb(0x2F, 0x38, 0x49),
                    rgb(0x1B, 0x20, 0x2B),
                    rgb(0x29, 0x31, 0x41),
                ),
                // Subtle desaturated aubergine-slate
                ThemeName::Plum => (
                    rgb(0x1B, 0x15, 0x20),
                    rgb(0x13, 0x0F, 0x17),
                    rgb(0x23, 0x1C, 0x2A),
                    rgb(0x1E, 0x18, 0x24),
                    rgb(0x37, 0x2C, 0x42),
                    rgb(0x2D, 0x24, 0x36),
                    rgb(0xEE, 0xE8, 0xF4),
                    rgb(0xA4, 0x96, 0xB2),
                    rgb(0x2E, 0x25, 0x38),
                    rgb(0x16, 0x11, 0x1B),
                    rgb(0x27, 0x1F, 0x2F),
                ),
                // Warm muted espresso/taupe
                ThemeName::Sand => (
                    rgb(0x1E, 0x1A, 0x16),
                    rgb(0x15, 0x12, 0x0F),
                    rgb(0x27, 0x22, 0x1D),
                    rgb(0x21, 0x1D, 0x18),
                    rgb(0x3D, 0x35, 0x2D),
                    rgb(0x32, 0x2B, 0x24),
                    rgb(0xF0, 0xEA, 0xE1),
                    rgb(0xAD, 0xA0, 0x91),
                    rgb(0x33, 0x2C, 0x25),
                    rgb(0x18, 0x15, 0x11),
                    rgb(0x2B, 0x25, 0x20),
                ),
            };

        let chip_bg = mix_srgb(panel, accent.main, if dark { 0.14 } else { 0.12 });
        let chip_bd = mix_srgb(panel, accent.main, if dark { 0.30 } else { 0.28 });
        let toggle_off = if dark {
            mix_srgb(panel2, border, 0.78)
        } else {
            mix_srgb(panel2, border, 0.85)
        };
        let toggle_knob_off = if dark {
            mix_srgb(muted, text, 0.22)
        } else {
            rgb(0xFB, 0xFC, 0xFD)
        };

        Self {
            is_dark: dark,
            bg_top,
            bg_bottom,
            panel,
            panel2,
            border,
            border2,
            text,
            muted,
            tborder,
            nav,
            chip_bg,
            chip_bd,
            chip_tx: accent.text,
            menu_bg,
            accent: accent.main,
            accent_end: accent.end,
            on_accent: accent.on_accent,
            blue: if dark {
                rgb(0x6E, 0xA8, 0xE8)
            } else {
                rgb(0x25, 0x63, 0xA6)
            },
            orange: if dark {
                rgb(0xE5, 0xA9, 0x60)
            } else {
                rgb(0xB8, 0x6B, 0x1A)
            },
            red: if dark {
                rgb(0xE5, 0x6B, 0x6F)
            } else {
                rgb(0xC4, 0x3E, 0x44)
            },
            toggle_off,
            toggle_knob_off,
        }
    }

    pub fn window_background(&self) -> Background {
        // Use a clean blended solid color instead of iced's dithered linear-gradient
        // shader, which introduces visible grainy noise on dark themes.
        let r = self.bg_top.r * 0.55 + self.bg_bottom.r * 0.45;
        let g = self.bg_top.g * 0.55 + self.bg_bottom.g * 0.45;
        let b = self.bg_top.b * 0.55 + self.bg_bottom.b * 0.45;
        Background::Color(Color::from_rgb(r, g, b))
    }

    pub fn accent_gradient(&self) -> Background {
        Background::Color(self.accent)
    }
}

pub fn mix_srgb(base: Color, fg: Color, alpha: f32) -> Color {
    Color {
        r: base.r * (1.0 - alpha) + fg.r * alpha,
        g: base.g * (1.0 - alpha) + fg.g * alpha,
        b: base.b * (1.0 - alpha) + fg.b * alpha,
        a: 1.0,
    }
}

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

pub fn with_alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}
