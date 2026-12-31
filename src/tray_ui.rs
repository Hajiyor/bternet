//! Custom graphical System Tray popup UI rendered with Iced.
//! Matches BterNet's active theme, accent color, Vazirmatn RTL typography, and SVG iconography.

use iced::alignment::{Horizontal, Vertical};
use iced::font::Weight;
use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, text_input, Column,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};

use crate::icons;
use crate::state::{
    format_rate, proxy_mode_label_fa, App, Message, PowerState, TrayPage, DNS_PRESETS,
};
use crate::sys::proxy::ProxyMode;
use crate::theme::{
    divider, fa, input_style, mono, rgb, s, scroll_style, txt, ui_font, vscroll_dir, with_alpha,
    Palette,
};

pub fn view(app: &App) -> Element<'_, Message> {
    let p = Palette::of(app.theme, app.accent);

    let inner: Element<'_, Message> = match app.tray_page {
        TrayPage::Main => view_main(app, p),
        TrayPage::Proxy => view_proxy(app, p),
        TrayPage::Configs => view_configs(app, p),
        TrayPage::Dns => view_dns(app, p),
    };

    container(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding::from([s(10.0), s(10.0)]))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.menu_bg)),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: s(14.0).into(),
            },
            ..Default::default()
        })
        .into()
}

fn view_main(app: &App, p: Palette) -> Element<'_, Message> {
    let selected = app.selected_config();
    let (status_label, status_color) = match app.power {
        PowerState::On => ("متصل", p.accent),
        PowerState::Connecting => ("در حال اتصال...", p.orange),
        PowerState::Off => ("متصل نیست", p.muted),
    };

    // 1. Brand header (opens main BterNet window)
    let status_dot = container(horizontal_space())
        .width(Length::Fixed(s(7.0)))
        .height(Length::Fixed(s(7.0)))
        .style(move |_| container::Style {
            background: Some(Background::Color(status_color)),
            border: Border {
                radius: s(4.0).into(),
                ..Default::default()
            },
            ..Default::default()
        });

    let status_badge = container(
        row![txt(status_label, 9.5, Weight::Semibold, status_color), status_dot]
            .spacing(s(5.0))
            .align_y(Vertical::Center),
    )
    .padding(Padding::from([s(3.0), s(8.0)]))
    .style(move |_| container::Style {
        background: Some(Background::Color(with_alpha(status_color, 0.13))),
        border: Border {
            color: with_alpha(status_color, 0.30),
            width: 1.0,
            radius: s(99.0).into(),
        },
        ..Default::default()
    });

    let logo_box = container(
        image(app.logo.clone())
            .width(Length::Fixed(s(26.0)))
            .height(Length::Fixed(s(26.0))),
    )
    .width(Length::Fixed(s(28.0)))
    .height(Length::Fixed(s(28.0)))
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .style(|_| container::Style {
        background: Some(Background::Color(rgb(0x0C, 0x1E, 0x15))),
        border: Border {
            radius: s(8.0).into(),
            ..Default::default()
        },
        ..Default::default()
    });

    let header = button(
        row![
            icons::icon(icons::CHEVRON_LEFT, 14.0, p.muted),
            status_badge,
            horizontal_space(),
            column![
                txt("BterNet", 12.5, Weight::Bold, p.text),
                txt("باز کردن پنجره اصلی", 9.0, Weight::Normal, p.muted),
            ]
            .align_x(Horizontal::Right)
            .spacing(s(1.0)),
            logo_box,
        ]
        .spacing(s(8.0))
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(9.0)]))
    .style(menu_row_style(p, false))
    .on_press(Message::TrayOpenMainWindow);

    // 2. Prominent Connect / Disconnect card button
    let selected_subtitle = match selected {
        Some(cfg) => truncate_chars(&cfg.name, 26),
        None => "کانفیگی انتخاب نشده".into(),
    };
    let (power_title, power_sub) = match app.power {
        PowerState::On => {
            let (dv, du) = format_rate(app.down_bps);
            let sub = if app.down_bps > 1.0 {
                format!("{selected_subtitle}  •  ↓ {dv} {du}")
            } else {
                selected_subtitle
            };
            ("قطع اتصال", sub)
        }
        PowerState::Connecting => ("لغو اتصال...", selected_subtitle),
        PowerState::Off => ("اتصال سریع", selected_subtitle),
    };

    let power_btn_content = row![
        container(icons::icon(
            icons::POWER,
            16.0,
            match app.power {
                PowerState::Off => p.on_accent,
                PowerState::Connecting => p.orange,
                PowerState::On => p.red,
            }
        ))
        .padding(s(6.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(match app.power {
                PowerState::Off => with_alpha(p.on_accent, 0.16),
                PowerState::Connecting => with_alpha(p.orange, 0.16),
                PowerState::On => with_alpha(p.red, 0.18),
            })),
            border: Border {
                radius: s(9.0).into(),
                ..Default::default()
            },
            ..Default::default()
        }),
        horizontal_space(),
        column![
            txt(
                power_title,
                12.0,
                Weight::Bold,
                match app.power {
                    PowerState::Off => p.on_accent,
                    PowerState::Connecting => p.orange,
                    PowerState::On => p.red,
                }
            ),
            txt(
                power_sub,
                9.5,
                Weight::Normal,
                match app.power {
                    PowerState::Off => with_alpha(p.on_accent, 0.80),
                    PowerState::Connecting => p.muted,
                    PowerState::On => with_alpha(p.text, 0.78),
                }
            ),
        ]
        .align_x(Horizontal::Right)
        .spacing(s(1.5)),
    ]
    .spacing(s(8.0))
    .align_y(Vertical::Center);

    let power_btn = button(power_btn_content)
        .width(Length::Fill)
        .padding(Padding::from([s(8.0), s(11.0)]))
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            match app.power {
                PowerState::Off => button::Style {
                    background: Some(Background::Color(if hovered {
                        p.accent_end
                    } else {
                        p.accent
                    })),
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: s(11.0).into(),
                    },
                    text_color: p.on_accent,
                    ..Default::default()
                },
                PowerState::Connecting => button::Style {
                    background: Some(Background::Color(with_alpha(
                        p.orange,
                        if hovered { 0.20 } else { 0.12 },
                    ))),
                    border: Border {
                        color: with_alpha(p.orange, 0.42),
                        width: 1.0,
                        radius: s(11.0).into(),
                    },
                    text_color: p.orange,
                    ..Default::default()
                },
                PowerState::On => button::Style {
                    background: Some(Background::Color(with_alpha(
                        p.red,
                        if hovered { 0.22 } else { 0.13 },
                    ))),
                    border: Border {
                        color: with_alpha(p.red, 0.42),
                        width: 1.0,
                        radius: s(11.0).into(),
                    },
                    text_color: p.red,
                    ..Default::default()
                },
            }
        })
        .on_press(Message::TogglePower);

    // 3. TUN toggle row
    let tun_pill = toggle_pill(app.tun, p);
    let tun_row = button(
        row![
            tun_pill,
            horizontal_space(),
            txt("حالت TUN", 11.5, Weight::Semibold, p.text),
            icons::icon(
                icons::SHIELD,
                15.0,
                if app.tun { p.accent } else { p.muted }
            ),
        ]
        .spacing(s(8.0))
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(9.0)]))
    .style(menu_row_style(p, false))
    .on_press(Message::ToggleTun);

    // 4. Proxy submenu row
    let proxy_badge = pill_badge(proxy_mode_label_fa(app.proxy_mode), p.chip_bg, p.chip_bd, p.chip_tx);
    let proxy_row = button(
        row![
            icons::icon(icons::CHEVRON_LEFT, 13.0, p.muted),
            proxy_badge,
            horizontal_space(),
            txt("پروکسی ویندوز", 11.5, Weight::Semibold, p.text),
            icons::icon(icons::BOLT, 15.0, p.muted),
        ]
        .spacing(s(7.0))
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(9.0)]))
    .style(menu_row_style(p, false))
    .on_press(Message::TraySetPage(TrayPage::Proxy));

    // 5. Configs submenu row
    let cfg_count = format!("{}", app.configs.len());
    let cfg_badge = pill_badge(&cfg_count, p.panel2, p.border2, p.muted);
    let configs_row = button(
        row![
            icons::icon(icons::CHEVRON_LEFT, 13.0, p.muted),
            cfg_badge,
            horizontal_space(),
            txt("انتخاب کانفیگ", 11.5, Weight::Semibold, p.text),
            icons::icon(icons::NAV_CONFIGS, 15.0, p.muted),
        ]
        .spacing(s(7.0))
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(9.0)]))
    .style(menu_row_style(p, false))
    .on_press(Message::TraySetPage(TrayPage::Configs));

    // 6. DNS submenu & quick Clear DNS
    let dns_set_row = button(
        row![
            icons::icon(icons::CHEVRON_LEFT, 13.0, p.muted),
            horizontal_space(),
            txt("تنظیم DNS سیستم", 11.5, Weight::Semibold, p.text),
            icons::icon(icons::DNS_LINES, 15.0, p.muted),
        ]
        .spacing(s(8.0))
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(9.0)]))
    .style(menu_row_style(p, false))
    .on_press(Message::TraySetPage(TrayPage::Dns));

    let dns_clear_row = button(
        row![
            horizontal_space(),
            txt(
                if app.dns_busy {
                    "در حال پاک‌سازی DNS..."
                } else {
                    "حذف DNS سیستم"
                },
                11.5,
                Weight::Semibold,
                p.text
            ),
            icons::icon(icons::TRASH, 14.5, p.muted),
        ]
        .spacing(s(8.0))
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(9.0)]))
    .style(menu_row_style(p, false))
    .on_press(Message::ClearDns);

    // 7. Quit button
    let quit_row = button(
        row![
            horizontal_space(),
            txt("خروج کامل", 11.5, Weight::Bold, p.red),
            icons::icon(icons::CLOSE, 12.0, p.red),
        ]
        .spacing(s(9.0))
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(9.0)]))
    .style(menu_row_style(p, true))
    .on_press(Message::QuitApp);

    column![
        header,
        power_btn,
        divider(p.border2),
        column![tun_row, proxy_row, configs_row].spacing(s(2.0)),
        divider(p.border2),
        column![dns_set_row, dns_clear_row].spacing(s(2.0)),
        divider(p.border2),
        quit_row,
    ]
    .spacing(s(6.0))
    .width(Length::Fill)
    .into()
}

fn view_sub_header<'a>(title: &'static str, p: Palette) -> Element<'a, Message> {
    let back_btn = button(icons::icon(icons::CHEVRON_RIGHT, 15.0, p.text))
        .padding(Padding::from([s(4.0), s(6.0)]))
        .style(menu_row_style(p, false))
        .on_press(Message::TraySetPage(TrayPage::Main));

    row![
        horizontal_space(),
        txt(title, 12.5, Weight::Bold, p.text),
        back_btn,
    ]
    .spacing(s(6.0))
    .align_y(Vertical::Center)
    .width(Length::Fill)
    .into()
}

fn view_proxy(app: &App, p: Palette) -> Element<'_, Message> {
    let options = [
        (
            ProxyMode::Set,
            "ست پروکسی",
            "تنظیم خودکار پروکسی ویندوز هنگام اتصال",
        ),
        (
            ProxyMode::Clear,
            "پاک‌سازی",
            "پاک کردن پروکسی سیستم ویندوز",
        ),
        (
            ProxyMode::Noset,
            "بدون ست",
            "بدون تغییر در تنظیمات پروکسی ویندوز",
        ),
    ];

    let mut list = Column::new().spacing(s(6.0)).width(Length::Fill);
    for (mode, label, desc) in options {
        let active = app.proxy_mode == mode;
        let check: Element<'_, Message> = if active {
            icons::icon(icons::CHECK, 15.0, p.accent).into()
        } else {
            horizontal_space().width(Length::Fixed(s(15.0))).into()
        };

        let item = button(
            row![
                check,
                horizontal_space(),
                column![
                    txt(
                        label,
                        11.5,
                        Weight::Bold,
                        if active { p.accent } else { p.text }
                    ),
                    txt(desc, 9.5, Weight::Normal, p.muted),
                ]
                .align_x(Horizontal::Right)
                .spacing(s(2.0)),
            ]
            .spacing(s(8.0))
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(9.0), s(10.0)]))
        .style(selectable_card_style(p, active))
        .on_press(Message::SetProxyMode(mode));

        list = list.push(item);
    }

    column![
        view_sub_header("پروکسی ویندوز", p),
        divider(p.border2),
        list,
    ]
    .spacing(s(8.0))
    .width(Length::Fill)
    .into()
}

fn view_configs(app: &App, p: Palette) -> Element<'_, Message> {
    let search = text_input(&fa("جستجوی کانفیگ..."), &app.tray_search)
        .on_input(Message::TraySearchChanged)
        .font(ui_font(Weight::Normal))
        .size(s(11.0))
        .padding(Padding::from([s(6.0), s(9.0)]))
        .style(input_style(p))
        .width(Length::Fill);

    let q = app.tray_search.trim().to_lowercase();
    let selected_id = app.selected_config().map(|c| c.id.as_str());

    let mut list = Column::new().spacing(s(4.0)).width(Length::Fill);
    let mut shown = 0usize;

    for cfg in &app.configs {
        if !q.is_empty() && !cfg.name.to_lowercase().contains(&q) {
            continue;
        }
        shown += 1;
        let active = selected_id == Some(cfg.id.as_str());

        let ping_el: Element<'_, Message> = match cfg.ping_ms {
            Some(ms) if ms > 0 => {
                let col = if ms < 250 {
                    p.accent
                } else if ms < 600 {
                    p.orange
                } else {
                    p.red
                };
                mono(format!("{ms}ms"), 9.0, col).into()
            }
            _ => horizontal_space().width(Length::Fixed(0.0)).into(),
        };

        let check_el: Element<'_, Message> = if active {
            icons::icon(icons::CHECK, 13.5, p.accent).into()
        } else {
            horizontal_space().width(Length::Fixed(0.0)).into()
        };

        let item = button(
            row![
                check_el,
                ping_el,
                horizontal_space(),
                txt(
                    truncate_chars(&cfg.name, 22),
                    11.0,
                    if active { Weight::Bold } else { Weight::Medium },
                    if active { p.accent } else { p.text }
                ),
                icons::flag(&cfg.cc, 16.0, 11.0),
            ]
            .spacing(s(6.0))
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(7.0), s(9.0)]))
        .style(selectable_card_style(p, active))
        .on_press(Message::SelectConfig(cfg.id.clone()));

        list = list.push(item);
    }

    if shown == 0 {
        list = list.push(
            container(txt("کانفیگی یافت نشد", 11.0, Weight::Normal, p.muted))
                .width(Length::Fill)
                .padding(s(18.0))
                .align_x(Horizontal::Center),
        );
    }

    let scroll = scrollable(list)
        .direction(vscroll_dir())
        .height(Length::Fill)
        .width(Length::Fill)
        .style(scroll_style(p));

    column![
        view_sub_header("انتخاب کانفیگ", p),
        divider(p.border2),
        search,
        scroll,
    ]
    .spacing(s(7.0))
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn view_dns(app: &App, p: Palette) -> Element<'_, Message> {
    let mut list = Column::new().spacing(s(4.0)).width(Length::Fill);

    for saved in &app.saved_dns {
        let active = app.dns_d1 == saved.d1;
        let item = button(
            row![
                mono(saved.d1.clone(), 9.0, p.muted),
                horizontal_space(),
                txt(
                    truncate_chars(&saved.name, 18),
                    11.0,
                    Weight::Semibold,
                    if active { p.accent } else { p.text }
                ),
                icons::icon(icons::DNS_LINES, 13.0, if active { p.accent } else { p.muted }),
            ]
            .spacing(s(6.0))
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(7.0), s(9.0)]))
        .style(selectable_card_style(p, active))
        .on_press(Message::TrayApplyDns(saved.d1.clone(), saved.d2.clone()));

        list = list.push(item);
    }

    for preset in DNS_PRESETS {
        let active = app.dns_d1 == preset.d1;
        let item = button(
            row![
                mono(preset.d1, 9.0, p.muted),
                horizontal_space(),
                txt(
                    preset.name,
                    11.0,
                    if active { Weight::Bold } else { Weight::Medium },
                    if active { p.accent } else { p.text }
                ),
                icons::flag(preset.cc, 15.0, 10.5),
            ]
            .spacing(s(6.0))
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(7.0), s(9.0)]))
        .style(selectable_card_style(p, active))
        .on_press(Message::TrayApplyDns(preset.d1.into(), preset.d2.into()));

        list = list.push(item);
    }

    let scroll = scrollable(list)
        .direction(vscroll_dir())
        .height(Length::Fill)
        .width(Length::Fill)
        .style(scroll_style(p));

    let clear_btn = button(
        row![
            horizontal_space(),
            txt("حذف DNS سیستم (بازگشت به خودکار)", 10.5, Weight::Semibold, p.red),
            icons::icon(icons::TRASH, 13.5, p.red),
            horizontal_space(),
        ]
        .spacing(s(6.0))
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(9.0)]))
    .style(menu_row_style(p, true))
    .on_press(Message::ClearDns);

    column![
        view_sub_header("تنظیم DNS سیستم", p),
        divider(p.border2),
        scroll,
        divider(p.border2),
        clear_btn,
    ]
    .spacing(s(7.0))
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn toggle_pill<'a>(on: bool, p: Palette) -> Element<'a, Message> {
    let knob = container(horizontal_space())
        .width(Length::Fixed(s(12.0)))
        .height(Length::Fixed(s(12.0)))
        .style(move |_| container::Style {
            background: Some(Background::Color(if on {
                p.on_accent
            } else {
                p.toggle_knob_off
            })),
            border: Border {
                radius: s(99.0).into(),
                ..Default::default()
            },
            ..Default::default()
        });

    let track_content: Element<'a, Message> = if on {
        row![horizontal_space(), knob].align_y(Alignment::Center).into()
    } else {
        row![knob, horizontal_space()].align_y(Alignment::Center).into()
    };

    container(track_content)
        .width(Length::Fixed(s(30.0)))
        .height(Length::Fixed(s(17.0)))
        .padding(s(2.5))
        .style(move |_| container::Style {
            background: Some(Background::Color(if on { p.accent } else { p.toggle_off })),
            border: Border {
                radius: s(99.0).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn pill_badge<'a>(label: &str, bg: Color, bd: Color, fg: Color) -> Element<'a, Message> {
    container(txt(label, 9.0, Weight::Semibold, fg))
        .padding(Padding::from([s(2.5), s(7.0)]))
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                color: bd,
                width: 1.0,
                radius: s(99.0).into(),
            },
            ..Default::default()
        })
        .into()
}

fn menu_row_style(
    p: Palette,
    danger: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if hovered {
            if danger {
                with_alpha(p.red, 0.14)
            } else {
                p.panel
            }
        } else {
            Color::TRANSPARENT
        };
        let bd = if hovered {
            if danger {
                with_alpha(p.red, 0.32)
            } else {
                p.border2
            }
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                color: bd,
                width: 1.0,
                radius: s(9.0).into(),
            },
            text_color: if danger { p.red } else { p.text },
            ..Default::default()
        }
    }
}

fn selectable_card_style(
    p: Palette,
    active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if active {
            p.chip_bg
        } else if hovered {
            p.panel
        } else {
            p.panel2
        };
        let bd = if active {
            p.chip_bd
        } else if hovered {
            p.border
        } else {
            p.border2
        };
        button::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                color: bd,
                width: 1.0,
                radius: s(9.0).into(),
            },
            text_color: p.text,
            ..Default::default()
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}
