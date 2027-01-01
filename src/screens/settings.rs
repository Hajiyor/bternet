//! Settings screen with inline expandable accordion sections, search, curated themes/accents, and real i18n.

use iced::alignment::{Horizontal, Vertical};
use iced::font::Weight;
use iced::widget::{
    button, column, container, horizontal_space, row, scrollable, text_input, Column,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};

use crate::engine::{core_packages, EngineId};
use crate::i18n;
use crate::icons;
use crate::net::updater;
use crate::state::{
    App, CloseBehavior, LangChoice, Message, SettingsSection, Tab, UpdateState, VpnSubTab,
};
use crate::sys::proxy::ProxyMode;
use crate::theme::{
    bidi_for, card2_style, card_style, divider, ghost_btn_style, input_style, mix_srgb, mono,
    primary_btn_style, s, scroll_style, txt_for, ui_font, vscroll_dir, with_alpha, AccentName,
    Palette, ThemeName,
};

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let lang = app.lang;
    let tr = i18n::strings(lang);
    let rtl = i18n::is_rtl(lang);
    let align_h = if rtl {
        Horizontal::Right
    } else {
        Horizontal::Left
    };

    let title = container(txt_for(lang, tr.settings_title, 16.0, Weight::Bold, p.text))
        .width(Length::Fill)
        .align_x(align_h);

    let search_input = text_input(
        &bidi_for(lang, tr.settings_search_placeholder),
        &app.settings_query,
    )
    .font(ui_font(Weight::Normal))
    .on_input(Message::SettingsQueryChanged)
    .size(s(11.5))
    .padding(Padding::from([s(7.0), s(6.0)]))
    .style(move |_, _| iced::widget::text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border::default(),
        icon: p.muted,
        placeholder: p.muted,
        value: p.text,
        selection: with_alpha(p.accent, 0.28),
    });

    let search_row = if rtl {
        row![search_input, icons::icon(icons::SEARCH, 15.0, p.muted)]
    } else {
        row![icons::icon(icons::SEARCH, 15.0, p.muted), search_input]
    }
    .spacing(s(6.0))
    .align_y(Alignment::Center);

    let search_bar = container(search_row)
        .width(Length::Fill)
        .padding(Padding::from([s(2.0), s(10.0)]))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.panel2)),
            border: Border {
                color: p.border2,
                width: 1.0,
                radius: s(10.0).into(),
            },
            ..Default::default()
        });

    let sections: &[(
        SettingsSection,
        &'static str,
        &'static str,
        &'static [u8],
        &'static str,
    )] = &[
        (
            SettingsSection::Appearance,
            tr.sec_appearance,
            tr.sec_appearance_desc,
            icons::THEME,
            "theme accent color language ظاهر پوسته رنگ زبان",
        ),
        (
            SettingsSection::Window,
            tr.sec_window,
            tr.sec_window_desc,
            icons::NAV_HOME,
            "startup windows tray minimize close auto connect راه‌اندازی پنجره سینی",
        ),
        (
            SettingsSection::Connection,
            tr.sec_connection,
            tr.sec_connection_desc,
            icons::SHIELD,
            "tun game mode reconnect sniffing mtu log dns speed اتصال تونل بازی",
        ),
        (
            SettingsSection::Methods,
            tr.sec_methods,
            tr.sec_methods_desc,
            icons::BOLT,
            "core xray sing-box zurvan wireguard ssh sni fragment هسته روش",
        ),
        (
            SettingsSection::Proxy,
            tr.sec_proxy,
            tr.sec_proxy_desc,
            icons::DNS_LINES,
            "proxy socks http port lan پروکسی پورت",
        ),
        (
            SettingsSection::Subscriptions,
            tr.sec_subscriptions,
            tr.sec_subscriptions_desc,
            icons::REFRESH,
            "subscription sub auto update hours اشتراک بروزرسانی",
        ),
        (
            SettingsSection::Extension,
            tr.sec_extension,
            tr.sec_extension_desc,
            icons::BROWSER_EXT,
            "extension browser chrome edge brave firefox proxy switcher افزونه مرورگر کروم فایرفاکس",
        ),
        (
            SettingsSection::About,
            tr.sec_about,
            tr.sec_about_desc,
            icons::LOGS,
            "about version reset telegram github درباره نسخه بازنشانی",
        ),
    ];

    let q = app.settings_query.trim().to_lowercase();
    let searching = !q.is_empty();
    let mut cards = Column::new().spacing(s(8.0)).width(Length::Fill);
    let mut count = 0usize;

    for &(sec, label, desc, icon_data, keywords) in sections {
        if searching
            && !label.to_lowercase().contains(&q)
            && !desc.to_lowercase().contains(&q)
            && !keywords.contains(&q)
        {
            continue;
        }
        count += 1;

        let expanded = searching || app.settings_section == Some(sec);
        let summary = section_summary(app, sec);

        let icon_badge = container(icons::icon(icon_data, 15.0, p.chip_tx))
            .width(Length::Fixed(s(32.0)))
            .height(Length::Fixed(s(32.0)))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.chip_bg)),
                border: Border {
                    color: p.chip_bd,
                    width: 1.0,
                    radius: s(9.0).into(),
                },
                ..Default::default()
            });

        let text_col = column![
            txt_for(lang, label, 12.2, Weight::Bold, p.text),
            txt_for(lang, desc, 9.8, Weight::Normal, p.muted),
        ]
        .spacing(s(1.5))
        .align_x(if rtl { Alignment::End } else { Alignment::Start });

        let summary_chip = container(txt_for(
            lang,
            summary,
            9.2,
            Weight::Semibold,
            if expanded { p.chip_tx } else { p.muted },
        ))
        .padding(Padding::from([s(2.5), s(7.0)]))
        .style(move |_| container::Style {
            background: Some(Background::Color(if expanded {
                p.chip_bg
            } else {
                p.panel2
            })),
            border: Border {
                color: if expanded { p.chip_bd } else { p.border2 },
                width: 1.0,
                radius: s(7.0).into(),
            },
            ..Default::default()
        });

        let chevron = icons::icon(
            if expanded {
                icons::CHEVRON_UP
            } else {
                icons::CHEVRON_DOWN
            },
            14.0,
            if expanded { p.chip_tx } else { p.muted },
        );

        let header_row = if rtl {
            row![
                chevron,
                summary_chip,
                horizontal_space(),
                text_col,
                icon_badge,
            ]
        } else {
            row![
                icon_badge,
                text_col,
                horizontal_space(),
                summary_chip,
                chevron,
            ]
        }
        .spacing(s(9.0))
        .align_y(Alignment::Center);

        let hover_bg = mix_srgb(p.panel, p.text, if p.is_dark { 0.04 } else { 0.03 });
        let header_btn = button(header_row)
            .width(Length::Fill)
            .padding(Padding::from([s(11.0), s(12.0)]))
            .on_press(Message::ToggleSettingsSection(sec))
            .style(move |_, status| button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered | button::Status::Pressed => hover_bg,
                    _ => Color::TRANSPARENT,
                })),
                border: Border {
                    radius: s(13.0).into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let card_content: Element<'a, Message> = if expanded {
            let body = view_section_body(app, p, sec);
            column![
                header_btn,
                divider(with_alpha(p.border2, 0.75)),
                container(body)
                    .width(Length::Fill)
                    .padding(Padding::from([s(11.0), s(12.0)])),
            ]
            .width(Length::Fill)
            .into()
        } else {
            header_btn.into()
        };

        let active_bd = if expanded {
            mix_srgb(p.border, p.accent, if p.is_dark { 0.28 } else { 0.24 })
        } else {
            p.border
        };

        cards = cards.push(
            container(card_content)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.panel)),
                    border: Border {
                        color: active_bd,
                        width: 1.0,
                        radius: s(13.0).into(),
                    },
                    ..Default::default()
                }),
        );
    }

    let list: Element<'a, Message> = if count == 0 {
        container(txt_for(
            lang,
            tr.settings_no_results,
            11.5,
            Weight::Normal,
            p.muted,
        ))
        .width(Length::Fill)
        .padding(s(24.0))
        .align_x(Horizontal::Center)
        .style(card_style(p, 13.0))
        .into()
    } else {
        cards.into()
    };

    container(
        column![
            title,
            search_bar,
            scrollable(container(list).padding(Padding {
                top: 0.0,
                right: s(8.0),
                bottom: s(6.0),
                left: 0.0,
            }))
            .id(scrollable::Id::new("settings_scroll"))
            .direction(vscroll_dir())
            .style(scroll_style(p))
            .height(Length::Fill)
        ]
        .spacing(s(10.0))
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(Padding {
        top: s(14.0),
        right: s(16.0),
        bottom: s(8.0),
        left: s(16.0),
    })
    .into()
}

fn section_summary(app: &App, sec: SettingsSection) -> String {
    let lang = app.lang;
    let tr = i18n::strings(lang);
    match sec {
        SettingsSection::Appearance => {
            format!("{} · {}", i18n::theme_name(lang, app.theme), app.lang.label())
        }
        SettingsSection::Window => i18n::close_behavior_label(lang, app.close_behavior).into(),
        SettingsSection::Connection => {
            if app.tun {
                format!("TUN · {}", app.tun_stack)
            } else {
                app.tun_stack.clone()
            }
        }
        SettingsSection::Methods => match app.preferred_core {
            None => tr.methods_core_auto.into(),
            Some(EngineId::Xray) => "Xray".into(),
            Some(EngineId::SingBox) => "sing-box".into(),
            Some(EngineId::Zurvan) => "Zurvan".into(),
            Some(other) => format!("{other:?}"),
        },
        SettingsSection::Proxy => format!(":{}", app.socks_port),
        SettingsSection::Subscriptions => {
            if app.auto_sub {
                format!("{}h", app.sub_hours)
            } else {
                tr.sub_off.into()
            }
        }
        SettingsSection::Extension => {
            if app.detected_browsers.is_empty() {
                "GitHub".into()
            } else if i18n::is_rtl(app.lang) {
                format!("{} مرورگر", app.detected_browsers.len())
            } else {
                format!("{} browsers", app.detected_browsers.len())
            }
        }
        SettingsSection::About => match &app.update_state {
            UpdateState::Available(_) => {
                format!("v{} · {}", updater::CURRENT_VERSION, tr.about_update_badge_new)
            }
            _ => format!("v{}", updater::CURRENT_VERSION),
        },
    }
}

fn view_section_body<'a>(
    app: &'a App,
    p: Palette,
    section: SettingsSection,
) -> Element<'a, Message> {
    let lang = app.lang;
    let tr = i18n::strings(lang);
    let rtl = i18n::is_rtl(lang);
    let align_h = if rtl {
        Horizontal::Right
    } else {
        Horizontal::Left
    };

    match section {
        SettingsSection::Appearance => {
            // Language selector (4 pills)
            let mut lang_row = row![].spacing(s(6.0)).width(Length::Fill);
            for l in LangChoice::ALL {
                let active = app.lang == l;
                lang_row = lang_row.push(
                    button(
                        container(txt_for(
                            l,
                            l.label(),
                            10.8,
                            if active { Weight::Bold } else { Weight::Semibold },
                            if active { p.chip_tx } else { p.text },
                        ))
                        .width(Length::Fill)
                        .align_x(Horizontal::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([s(7.5), s(4.0)]))
                    .on_press(Message::SetLang(l))
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(if active {
                            p.chip_bg
                        } else {
                            p.panel2
                        })),
                        border: Border {
                            color: if active { p.accent } else { p.border2 },
                            width: if active { 1.2 } else { 1.0 },
                            radius: s(9.0).into(),
                        },
                        ..Default::default()
                    }),
                );
            }

            // Theme selector (3x3 grid for 9 curated low-eye-strain themes)
            let mut theme_grid = Column::new().spacing(s(7.0)).width(Length::Fill);
            for chunk in ThemeName::ALL.chunks(3) {
                let mut r = row![].spacing(s(7.0)).width(Length::Fill);
                for &t in chunk {
                    let active = app.theme == t;
                    let preview = Palette::of(t, app.accent);
                    let swatch = container(
                        row![
                            container(horizontal_space())
                                .width(Length::Fixed(s(8.0)))
                                .height(Length::Fixed(s(8.0)))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(preview.accent)),
                                    border: Border {
                                        radius: s(4.0).into(),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                }),
                            container(horizontal_space())
                                .width(Length::Fixed(s(12.0)))
                                .height(Length::Fixed(s(12.0)))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(preview.panel)),
                                    border: Border {
                                        color: preview.border,
                                        width: 1.0,
                                        radius: s(4.0).into(),
                                    },
                                    ..Default::default()
                                }),
                        ]
                        .spacing(s(4.0))
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fixed(s(38.0)))
                    .height(Length::Fixed(s(22.0)))
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .style(move |_| container::Style {
                        background: Some(preview.window_background()),
                        border: Border {
                            color: if active { preview.accent } else { preview.border },
                            width: 1.2,
                            radius: s(7.0).into(),
                        },
                        ..Default::default()
                    });

                    r = r.push(
                        button(
                            container(
                                column![
                                    swatch,
                                    txt_for(
                                        lang,
                                        i18n::theme_name(lang, t),
                                        10.4,
                                        if active { Weight::Bold } else { Weight::Semibold },
                                        if active { p.chip_tx } else { p.text },
                                    ),
                                ]
                                .spacing(s(5.0))
                                .align_x(Alignment::Center),
                            )
                            .width(Length::Fill)
                            .align_x(Horizontal::Center),
                        )
                        .width(Length::Fill)
                        .padding(Padding::from([s(8.0), s(5.0)]))
                        .on_press(Message::SetTheme(t))
                        .style(move |_, _| button::Style {
                            background: Some(Background::Color(if active {
                                p.chip_bg
                            } else {
                                p.panel2
                            })),
                            border: Border {
                                color: if active { p.accent } else { p.border2 },
                                width: if active { 1.2 } else { 1.0 },
                                radius: s(10.0).into(),
                            },
                            ..Default::default()
                        }),
                    );
                }
                theme_grid = theme_grid.push(r);
            }

            // Accent selector (3x2 grid for 6 refined accents)
            let mut accent_grid = Column::new().spacing(s(7.0)).width(Length::Fill);
            for chunk in AccentName::ALL.chunks(3) {
                let mut r = row![].spacing(s(7.0)).width(Length::Fill);
                for &acc in chunk {
                    let active = app.accent == acc;
                    let ap = acc.colors(p.is_dark);
                    let dot = container(horizontal_space())
                        .width(Length::Fixed(s(10.0)))
                        .height(Length::Fixed(s(10.0)))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(ap.main)),
                            border: Border {
                                radius: s(5.0).into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        });
                    let lbl = txt_for(
                        lang,
                        i18n::accent_name(lang, acc),
                        10.6,
                        if active { Weight::Bold } else { Weight::Semibold },
                        if active { ap.text } else { p.text },
                    );
                    let inner = if rtl {
                        row![lbl, dot]
                    } else {
                        row![dot, lbl]
                    }
                    .spacing(s(6.0))
                    .align_y(Alignment::Center);

                    let active_bg = mix_srgb(p.panel2, ap.main, if p.is_dark { 0.16 } else { 0.13 });
                    r = r.push(
                        button(
                            container(inner)
                                .width(Length::Fill)
                                .align_x(Horizontal::Center),
                        )
                        .width(Length::Fill)
                        .padding(Padding::from([s(8.0), s(6.0)]))
                        .on_press(Message::SetAccent(acc))
                        .style(move |_, _| button::Style {
                            background: Some(Background::Color(if active {
                                active_bg
                            } else {
                                p.panel2
                            })),
                            border: Border {
                                color: if active { ap.main } else { p.border2 },
                                width: if active { 1.2 } else { 1.0 },
                                radius: s(9.0).into(),
                            },
                            ..Default::default()
                        }),
                    );
                }
                accent_grid = accent_grid.push(r);
            }

            column![
                container(txt_for(lang, tr.app_language, 11.2, Weight::Bold, p.muted))
                    .width(Length::Fill)
                    .align_x(align_h),
                lang_row,
                container(txt_for(lang, tr.app_theme, 11.2, Weight::Bold, p.muted))
                    .width(Length::Fill)
                    .align_x(align_h),
                theme_grid,
                container(txt_for(lang, tr.app_accent, 11.2, Weight::Bold, p.muted))
                    .width(Length::Fill)
                    .align_x(align_h),
                accent_grid,
            ]
            .spacing(s(8.0))
            .into()
        }
        SettingsSection::Window => {
            let mut close_row = row![].spacing(s(6.0)).width(Length::Fill);
            for beh in [CloseBehavior::Quit, CloseBehavior::Tray, CloseBehavior::Ask] {
                let active = app.close_behavior == beh;
                close_row = close_row.push(
                    button(
                        container(txt_for(
                            lang,
                            i18n::close_behavior_label(lang, beh),
                            10.2,
                            Weight::Semibold,
                            if active { p.chip_tx } else { p.muted },
                        ))
                        .width(Length::Fill)
                        .align_x(Horizontal::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([s(7.0), s(4.0)]))
                    .on_press(Message::SetCloseBehavior(beh))
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(if active {
                            p.chip_bg
                        } else {
                            p.panel
                        })),
                        border: Border {
                            color: if active { p.chip_bd } else { p.border2 },
                            width: 1.0,
                            radius: s(8.0).into(),
                        },
                        ..Default::default()
                    }),
                );
            }
            let close_card = container(
                column![
                    container(txt_for(
                        lang,
                        tr.win_close_behavior,
                        11.5,
                        Weight::Bold,
                        p.text
                    ))
                    .width(Length::Fill)
                    .align_x(align_h),
                    close_row,
                ]
                .spacing(s(7.0)),
            )
            .width(Length::Fill)
            .padding(s(10.0))
            .style(card2_style(p, 10.0));

            column![
                toggle_row(
                    lang,
                    p,
                    tr.win_start_with_windows,
                    tr.win_start_with_windows_sub,
                    app.start_with_windows,
                    Message::ToggleStartWithWindows,
                ),
                toggle_row(
                    lang,
                    p,
                    tr.win_start_hidden,
                    tr.win_start_hidden_sub,
                    app.start_hidden,
                    Message::ToggleStartHidden,
                ),
                toggle_row(
                    lang,
                    p,
                    tr.win_auto_connect,
                    tr.win_auto_connect_sub,
                    app.auto_connect,
                    Message::ToggleAutoConnect,
                ),
                toggle_row(
                    lang,
                    p,
                    tr.win_minimize_to_tray,
                    tr.win_minimize_to_tray_sub,
                    app.minimize_to_tray,
                    Message::ToggleMinimizeToTray,
                ),
                close_card,
            ]
            .spacing(s(7.0))
            .into()
        }
        SettingsSection::Connection => {
            let mut stack_row = row![].spacing(s(6.0)).width(Length::Fill);
            for st in ["gvisor", "system", "mixed"] {
                let active = app.tun_stack == st;
                stack_row = stack_row.push(
                    button(
                        container(mono(
                            st,
                            10.2,
                            if active { p.chip_tx } else { p.muted },
                        ))
                        .width(Length::Fill)
                        .align_x(Horizontal::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([s(6.0), s(4.0)]))
                    .on_press(Message::SetTunStack(st.into()))
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(if active {
                            p.chip_bg
                        } else {
                            p.panel
                        })),
                        border: Border {
                            color: if active { p.chip_bd } else { p.border2 },
                            width: 1.0,
                            radius: s(8.0).into(),
                        },
                        ..Default::default()
                    }),
                );
            }

            let mut log_row = row![].spacing(s(5.0)).width(Length::Fill);
            for lvl in ["debug", "info", "warning", "error", "none"] {
                let active = app.core_log_level == lvl;
                log_row = log_row.push(
                    button(
                        container(mono(
                            lvl,
                            9.2,
                            if active { p.chip_tx } else { p.muted },
                        ))
                        .width(Length::Fill)
                        .align_x(Horizontal::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([s(5.5), s(3.0)]))
                    .on_press(Message::SetCoreLogLevel(lvl.into()))
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(if active {
                            p.chip_bg
                        } else {
                            p.panel
                        })),
                        border: Border {
                            color: if active { p.chip_bd } else { p.border2 },
                            width: 1.0,
                            radius: s(8.0).into(),
                        },
                        ..Default::default()
                    }),
                );
            }

            let adv_card = container(
                column![
                    container(txt_for(
                        lang,
                        tr.conn_advanced_title,
                        11.2,
                        Weight::Bold,
                        p.muted
                    ))
                    .width(Length::Fill)
                    .align_x(align_h),
                    container(txt_for(
                        lang,
                        tr.conn_tun_stack,
                        10.6,
                        Weight::Semibold,
                        p.text
                    ))
                    .width(Length::Fill)
                    .align_x(align_h),
                    stack_row,
                    port_row(
                        lang,
                        p,
                        tr.conn_tun_mtu,
                        &app.tun_mtu,
                        Message::TunMtuChanged,
                        None,
                    ),
                    container(txt_for(
                        lang,
                        tr.conn_log_level,
                        10.6,
                        Weight::Semibold,
                        p.text
                    ))
                    .width(Length::Fill)
                    .align_x(align_h),
                    log_row,
                ]
                .spacing(s(7.0)),
            )
            .width(Length::Fill)
            .padding(s(10.0))
            .style(card2_style(p, 10.0));

            column![
                toggle_row(lang, p, tr.conn_tun, tr.conn_tun_sub, app.tun, Message::ToggleTun),
                toggle_row(
                    lang,
                    p,
                    tr.conn_game_mode,
                    tr.conn_game_mode_sub,
                    app.game_mode,
                    Message::ToggleGameMode,
                ),
                toggle_row(
                    lang,
                    p,
                    tr.conn_auto_reconnect,
                    tr.conn_auto_reconnect_sub,
                    app.auto_reconnect,
                    Message::ToggleAutoReconnect,
                ),
                toggle_row(
                    lang,
                    p,
                    tr.conn_sniffing,
                    tr.conn_sniffing_sub,
                    app.sniffing,
                    Message::ToggleSniffing,
                ),
                adv_card,
                action_row(
                    lang,
                    p,
                    tr.conn_flush_dns,
                    tr.conn_flush_dns_sub,
                    tr.conn_flush_dns_btn,
                    Message::FlushDns,
                ),
                action_row(
                    lang,
                    p,
                    tr.conn_dns_settings,
                    tr.conn_dns_settings_sub,
                    tr.conn_open_btn,
                    Message::SelectVpnTab(VpnSubTab::Dns),
                ),
                action_row(
                    lang,
                    p,
                    tr.conn_logs,
                    tr.conn_logs_sub,
                    tr.conn_open_btn,
                    Message::ToggleLogs(true),
                ),
                action_row(
                    lang,
                    p,
                    tr.conn_speedtest,
                    tr.conn_speedtest_sub,
                    tr.conn_open_btn,
                    Message::SelectTab(Tab::Speed),
                ),
            ]
            .spacing(s(7.0))
            .into()
        }
        SettingsSection::Methods => view_methods_section(app, p),
        SettingsSection::Proxy => {
            let mut pm_row = row![].spacing(s(6.0)).width(Length::Fill);
            for mode in [ProxyMode::Noset, ProxyMode::Clear, ProxyMode::Set] {
                let active = app.proxy_mode == mode;
                pm_row = pm_row.push(
                    button(
                        container(txt_for(
                            lang,
                            i18n::proxy_mode_label(lang, mode),
                            10.4,
                            Weight::Semibold,
                            if active { p.chip_tx } else { p.muted },
                        ))
                        .width(Length::Fill)
                        .align_x(Horizontal::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([s(7.0), s(5.0)]))
                    .on_press(Message::SetProxyMode(mode))
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(if active {
                            p.chip_bg
                        } else {
                            p.panel
                        })),
                        border: Border {
                            color: if active { p.accent } else { p.border2 },
                            width: 1.0,
                            radius: s(8.0).into(),
                        },
                        ..Default::default()
                    }),
                );
            }

            let ports_dirty =
                app.draft_socks_port != app.socks_port || app.draft_http_port != app.http_port;
            let save_btn: Element<'a, Message> = if ports_dirty {
                button(txt_for(
                    lang,
                    tr.proxy_save_ports_btn,
                    10.5,
                    Weight::Bold,
                    p.on_accent,
                ))
                .padding(Padding::from([s(6.0), s(13.0)]))
                .on_press(Message::SavePorts)
                .style(primary_btn_style(p, 8.0))
                .into()
            } else {
                container(txt_for(
                    lang,
                    tr.proxy_ports_saved_btn,
                    10.2,
                    Weight::Semibold,
                    p.chip_tx,
                ))
                .padding(Padding::from([s(5.5), s(11.0)]))
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.chip_bg)),
                    border: Border {
                        color: p.chip_bd,
                        width: 1.0,
                        radius: s(8.0).into(),
                    },
                    ..Default::default()
                })
                .into()
            };
            let save_status_txt = txt_for(
                lang,
                if ports_dirty {
                    tr.proxy_ports_unsaved
                } else {
                    tr.proxy_ports_saved_sub
                },
                10.2,
                if ports_dirty {
                    Weight::Semibold
                } else {
                    Weight::Normal
                },
                if ports_dirty { p.orange } else { p.muted },
            );
            let save_row_inner = if rtl {
                row![save_btn, horizontal_space(), save_status_txt]
            } else {
                row![save_status_txt, horizontal_space(), save_btn]
            }
            .spacing(s(10.0))
            .align_y(Alignment::Center);
            let save_ports_card = container(save_row_inner)
                .width(Length::Fill)
                .padding(Padding::from([s(8.0), s(11.0)]))
                .style(card2_style(p, 10.0));

            column![
                container(
                    column![
                        container(txt_for(
                            lang,
                            tr.proxy_windows_mode,
                            11.5,
                            Weight::Bold,
                            p.text
                        ))
                        .width(Length::Fill)
                        .align_x(align_h),
                        pm_row,
                    ]
                    .spacing(s(7.0)),
                )
                .width(Length::Fill)
                .padding(s(10.0))
                .style(card2_style(p, 10.0)),
                port_row(
                    lang,
                    p,
                    tr.proxy_socks_port,
                    &app.draft_socks_port,
                    Message::SocksPortChanged,
                    Some(Message::SavePorts),
                ),
                toggle_row(
                    lang,
                    p,
                    tr.proxy_http_toggle,
                    tr.proxy_http_toggle_sub,
                    app.http_proxy_enabled,
                    Message::ToggleHttpProxy,
                ),
                port_row(
                    lang,
                    p,
                    tr.proxy_http_port,
                    &app.draft_http_port,
                    Message::HttpPortChanged,
                    Some(Message::SavePorts),
                ),
                save_ports_card,
                action_row(
                    lang,
                    p,
                    tr.proxy_reset_ports,
                    tr.proxy_reset_ports_sub,
                    tr.proxy_default_btn,
                    Message::ResetPortsDefault,
                ),
                toggle_row(
                    lang,
                    p,
                    tr.proxy_lan_sharing,
                    tr.proxy_lan_sharing_sub,
                    app.lan_sharing,
                    Message::ToggleLanSharing,
                ),
            ]
            .spacing(s(7.0))
            .into()
        }
        SettingsSection::Subscriptions => column![
            toggle_row(
                lang,
                p,
                tr.sub_auto_update,
                tr.sub_auto_update_sub,
                app.auto_sub,
                Message::ToggleAutoSub,
            ),
            port_row(
                lang,
                p,
                tr.sub_interval_hours,
                &app.sub_hours,
                Message::SubHoursChanged,
                None,
            ),
            action_row(
                lang,
                p,
                tr.sub_refresh_all,
                tr.sub_refresh_all_sub,
                tr.sub_refresh_btn,
                Message::RefreshAllSubscriptions,
            ),
        ]
        .spacing(s(7.0))
        .into(),
        SettingsSection::Extension => {
            let align_x = if rtl { Alignment::End } else { Alignment::Start };
            let text_align = if rtl {
                Horizontal::Right
            } else {
                Horizontal::Left
            };
            let mut ext_col = column![
                container(
                    txt_for(lang, tr.ext_desc, 10.0, Weight::Normal, p.muted)
                        .width(Length::Fill)
                        .align_x(text_align)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                )
                .width(Length::Fill)
                .padding(Padding::from([0.0, s(4.0)])),
                container(
                    txt_for(lang, tr.ext_step_hint, 9.5, Weight::Normal, p.muted)
                        .width(Length::Fill)
                        .align_x(text_align)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                )
                .width(Length::Fill)
                .padding(Padding::from([0.0, s(4.0)])),
            ]
            .spacing(s(6.0))
            .align_x(align_x)
            .width(Length::Fill);

            if app.detected_browsers.is_empty() {
                ext_col = ext_col.push(
                    container(txt_for(lang, tr.ext_no_browsers, 10.2, Weight::Normal, p.muted))
                        .width(Length::Fill)
                        .padding(s(10.0))
                        .style(card2_style(p, 9.0)),
                );
            } else {
                let mut list = column![].spacing(s(6.0)).width(Length::Fill);
                for (idx, br) in app.detected_browsers.iter().enumerate() {
                    let is_busy = app.ext_installing.as_deref() == Some(br.name);
                    let any_busy = app.ext_installing.is_some();
                    let downloaded =
                        crate::net::extension_installer::is_extension_downloaded(br.is_firefox);

                    let btn_label = if is_busy {
                        tr.ext_installing
                    } else {
                        tr.ext_install_btn
                    };
                    let install_btn: Element<'_, Message> = if is_busy {
                        button(txt_for(lang, btn_label, 10.2, Weight::Bold, p.muted))
                            .padding(Padding::from([s(5.5), s(11.0)]))
                            .style(ghost_btn_style(p, 8.0))
                            .into()
                    } else {
                        let mut b =
                            button(txt_for(lang, btn_label, 10.2, Weight::Bold, p.on_accent))
                                .padding(Padding::from([s(5.5), s(11.0)]))
                                .style(primary_btn_style(p, 8.0));
                        if !any_busy {
                            b = b.on_press(Message::InstallBrowserExtension(idx));
                        }
                        b.into()
                    };

                    let mut info_col = column![
                        txt_for(lang, br.name, 11.2, Weight::Bold, p.text),
                        mono(br.extensions_url, 9.2, p.muted),
                    ]
                    .spacing(s(1.5))
                    .align_x(align_x);
                    if downloaded {
                        info_col = info_col.push(txt_for(
                            lang,
                            tr.ext_ready_badge,
                            9.2,
                            Weight::Semibold,
                            p.chip_tx,
                        ));
                    }

                    let r = if rtl {
                        row![install_btn, horizontal_space(), info_col]
                    } else {
                        row![info_col, horizontal_space(), install_btn]
                    }
                    .spacing(s(8.0))
                    .align_y(Alignment::Center)
                    .width(Length::Fill);

                    list = list.push(
                        container(r)
                            .width(Length::Fill)
                            .padding(Padding::from([s(8.0), s(10.0)]))
                            .style(card2_style(p, 9.0)),
                    );
                }
                ext_col = ext_col.push(list);
            }

            if let Some((is_err, ref msg)) = app.ext_status {
                ext_col = ext_col.push(
                    container(txt_for(
                        lang,
                        msg.clone(),
                        9.8,
                        Weight::Semibold,
                        if is_err { p.red } else { p.chip_tx },
                    ))
                    .width(Length::Fill)
                    .padding(Padding::from([s(6.0), s(10.0)]))
                    .style(card2_style(p, 8.0)),
                );
            }

            let mut footer = row![
                button(mono("GitHub · bternet-proxy-extension", 9.8, p.accent))
                    .padding(Padding::from([s(5.0), s(10.0)]))
                    .on_press(Message::OpenUrl(
                        crate::net::extension_installer::EXT_REPO_URL,
                    ))
                    .style(ghost_btn_style(p, 8.0)),
            ]
            .spacing(s(8.0))
            .align_y(Alignment::Center);

            if crate::net::extension_installer::is_extension_downloaded(false) {
                footer = footer.push(
                    button(txt_for(
                        lang,
                        tr.ext_open_folder,
                        9.8,
                        Weight::Semibold,
                        p.text,
                    ))
                    .padding(Padding::from([s(5.0), s(10.0)]))
                    .on_press(Message::OpenExtensionFolder(false))
                    .style(ghost_btn_style(p, 8.0)),
                );
            }

            ext_col = ext_col.push(footer);
            ext_col.into()
        }
        SettingsSection::About => {
            let align_x = if rtl { Alignment::End } else { Alignment::Start };
            let reset_btn = button(txt_for(lang, tr.about_reset_btn, 11.0, Weight::Bold, p.red))
                .padding(Padding::from([s(6.5), s(13.0)]))
                .on_press(Message::RequestResetSettings)
                .style(ghost_btn_style(p, 8.0));
            let reset_info = column![
                txt_for(lang, tr.about_reset_title, 11.8, Weight::Bold, p.text),
                txt_for(lang, tr.about_reset_sub, 9.8, Weight::Normal, p.muted),
            ]
            .spacing(s(1.5))
            .align_x(align_x);
            let reset_row = if rtl {
                row![reset_btn, horizontal_space(), reset_info]
            } else {
                row![reset_info, horizontal_space(), reset_btn]
            }
            .spacing(s(10.0))
            .align_y(Alignment::Center);

            let update_card: Element<'a, Message> = {
                let mut ucol = Column::new()
                    .spacing(s(7.0))
                    .align_x(align_x)
                    .width(Length::Fill);

                let header_info = column![
                    txt_for(lang, tr.about_update_title, 11.8, Weight::Bold, p.text),
                    txt_for(lang, tr.about_update_sub, 9.8, Weight::Normal, p.muted),
                ]
                .spacing(s(1.5))
                .align_x(align_x);

                let check_action: Element<'a, Message> = match &app.update_state {
                    UpdateState::Checking => container(txt_for(
                        lang,
                        tr.about_update_checking,
                        10.2,
                        Weight::Semibold,
                        p.chip_tx,
                    ))
                    .padding(Padding::from([s(5.5), s(10.0)]))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(p.chip_bg)),
                        border: Border {
                            color: p.chip_bd,
                            width: 1.0,
                            radius: s(8.0).into(),
                        },
                        ..Default::default()
                    })
                    .into(),
                    UpdateState::Downloading { .. } => container(txt_for(
                        lang,
                        tr.about_update_downloading,
                        10.0,
                        Weight::Semibold,
                        p.chip_tx,
                    ))
                    .padding(Padding::from([s(5.5), s(10.0)]))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(p.chip_bg)),
                        border: Border {
                            color: p.chip_bd,
                            width: 1.0,
                            radius: s(8.0).into(),
                        },
                        ..Default::default()
                    })
                    .into(),
                    UpdateState::Applying => container(txt_for(
                        lang,
                        tr.about_update_applying,
                        10.0,
                        Weight::Semibold,
                        p.chip_tx,
                    ))
                    .padding(Padding::from([s(5.5), s(10.0)]))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(p.chip_bg)),
                        border: Border {
                            color: p.chip_bd,
                            width: 1.0,
                            radius: s(8.0).into(),
                        },
                        ..Default::default()
                    })
                    .into(),
                    _ => button(txt_for(
                        lang,
                        tr.about_update_check_btn,
                        10.2,
                        Weight::Semibold,
                        p.chip_tx,
                    ))
                    .padding(Padding::from([s(5.5), s(11.0)]))
                    .on_press(Message::CheckForUpdates)
                    .style(ghost_btn_style(p, 8.0))
                    .into(),
                };

                let top = if rtl {
                    row![check_action, horizontal_space(), header_info]
                } else {
                    row![header_info, horizontal_space(), check_action]
                }
                .spacing(s(10.0))
                .align_y(Alignment::Center);

                ucol = ucol.push(top);

                match &app.update_state {
                    UpdateState::UpToDate => {
                        ucol = ucol.push(
                            container(txt_for(
                                lang,
                                tr.about_update_uptodate,
                                10.2,
                                Weight::Semibold,
                                p.chip_tx,
                            ))
                            .padding(Padding::from([s(4.0), s(9.0)]))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(p.chip_bg)),
                                border: Border {
                                    color: p.chip_bd,
                                    width: 1.0,
                                    radius: s(7.0).into(),
                                },
                                ..Default::default()
                            }),
                        );
                    }
                    UpdateState::Available(info) => {
                        let size_suffix = info
                            .asset
                            .as_ref()
                            .filter(|a| a.size > 0)
                            .map(|a| format!(" · {:.1} MB", a.size as f64 / (1024.0 * 1024.0)))
                            .unwrap_or_default();
                        let ver_line =
                            format!("{} — v{}{}", tr.about_update_available, info.version, size_suffix);
                        ucol = ucol.push(txt_for(lang, ver_line, 10.6, Weight::Bold, p.chip_tx));

                        if !info.notes.is_empty() {
                            ucol = ucol.push(txt_for(
                                lang,
                                info.notes.clone(),
                                9.6,
                                Weight::Normal,
                                p.muted,
                            ));
                        }

                        let mut btns = row![].spacing(s(8.0)).align_y(Alignment::Center);
                        if info.asset.is_some() {
                            btns = btns.push(
                                button(txt_for(
                                    lang,
                                    tr.about_update_install_btn,
                                    10.4,
                                    Weight::Bold,
                                    p.on_accent,
                                ))
                                .padding(Padding::from([s(6.0), s(13.0)]))
                                .on_press(Message::OpenUpdateModal)
                                .style(primary_btn_style(p, 8.0)),
                            );
                        }
                        btns = btns.push(
                            button(txt_for(
                                lang,
                                tr.about_update_release_page,
                                10.0,
                                Weight::Semibold,
                                p.text,
                            ))
                            .padding(Padding::from([s(5.5), s(10.0)]))
                            .on_press(Message::OpenUrlString(info.html_url.clone()))
                            .style(ghost_btn_style(p, 8.0)),
                        );
                        ucol = ucol.push(btns);
                    }
                    UpdateState::Error(err) => {
                        ucol = ucol.push(txt_for(lang, err.clone(), 9.8, Weight::Normal, p.red));
                    }
                    _ => {}
                }

                container(ucol)
                    .width(Length::Fill)
                    .padding(s(10.0))
                    .style(card2_style(p, 10.0))
                    .into()
            };

            column![
                container(
                    column![
                        mono(format!("BterNet v{}", updater::CURRENT_VERSION), 13.5, p.chip_tx),
                        txt_for(lang, tr.about_tagline, 11.0, Weight::Normal, p.text),
                        txt_for(lang, tr.about_license, 10.0, Weight::Normal, p.muted),
                        row![
                            button(mono("GitHub · Hajiyor/bternet", 10.0, p.accent))
                                .padding(Padding::from([s(5.0), s(10.0)]))
                                .on_press(Message::OpenUrl("https://github.com/Hajiyor/bternet"))
                                .style(ghost_btn_style(p, 8.0)),
                            button(txt_for(
                                lang,
                                tr.about_report_issue,
                                10.2,
                                Weight::Semibold,
                                p.text
                            ))
                            .padding(Padding::from([s(5.0), s(10.0)]))
                            .on_press(Message::OpenUrl("https://github.com/Hajiyor/bternet/issues"))
                            .style(ghost_btn_style(p, 8.0)),
                            button(txt_for(
                                lang,
                                tr.about_telegram,
                                10.2,
                                Weight::Semibold,
                                p.blue
                            ))
                            .padding(Padding::from([s(5.0), s(10.0)]))
                            .on_press(Message::OpenUrl("https://t.me/bternet"))
                            .style(ghost_btn_style(p, 8.0)),
                        ]
                        .spacing(s(8.0)),
                    ]
                    .spacing(s(6.0))
                    .align_x(align_x)
                    .width(Length::Fill),
                )
                .width(Length::Fill)
                .padding(s(12.0))
                .style(card2_style(p, 10.0)),
                update_card,
                container(reset_row)
                    .width(Length::Fill)
                    .padding(s(10.0))
                    .style(card2_style(p, 10.0)),
            ]
            .spacing(s(8.0))
            .into()
        }
    }
}

fn view_methods_section<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let lang = app.lang;
    let tr = i18n::strings(lang);
    let rtl = i18n::is_rtl(lang);
    let align_h = if rtl {
        Horizontal::Right
    } else {
        Horizontal::Left
    };
    let align_x = if rtl { Alignment::End } else { Alignment::Start };

    let active_prof = app.active_sni_profile();
    let listener_running = app.sni_runtime.as_ref().is_some_and(|r| r.is_running());
    let sni_card = container(
        column![
            toggle_row(
                lang,
                p,
                "SNI Spoof (WinDivert)",
                "مدیریت پروفایل‌ها و لیسنر در بخش وی‌پی‌ان ← تب SNI Spoof",
                app.sni_spoof_on,
                Message::ToggleSniSpoof,
            ),
            row![
                button(txt_for(lang, "مدیریت پروفایل‌های SNI Spoof ←", 9.8, Weight::Bold, p.on_accent))
                    .padding(Padding::from([s(6.0), s(12.0)]))
                    .on_press(Message::OpenSniSpoofTab)
                    .style(primary_btn_style(p, 8.0)),
                horizontal_space(),
                mono(
                    format!(
                        "{} · {} ({})",
                        active_prof.name,
                        active_prof.fake_sni,
                        if listener_running { "فعال" } else { "متوقف" }
                    ),
                    9.2,
                    if listener_running { p.accent } else { p.muted },
                ),
            ]
            .spacing(s(8.0))
            .align_y(Alignment::Center),
        ]
        .spacing(s(8.0)),
    )
    .width(Length::Fill)
    .padding(s(10.0))
    .style(card2_style(p, 10.0));

    let frag_card = container(
        column![
            toggle_row(
                lang,
                p,
                "TLS Fragment",
                tr.methods_frag_sub,
                app.tls_fragment_on,
                Message::ToggleTlsFragment,
            ),
            row![
                text_input("10-20", &app.frag_interval)
                    .font(ui_font(Weight::Normal))
                    .on_input(Message::FragIntervalChanged)
                    .size(s(10.8))
                    .padding(Padding::from([s(7.0), s(8.0)]))
                    .style(input_style(p)),
                text_input("100-200", &app.frag_length)
                    .font(ui_font(Weight::Normal))
                    .on_input(Message::FragLengthChanged)
                    .size(s(10.8))
                    .padding(Padding::from([s(7.0), s(8.0)]))
                    .style(input_style(p)),
                text_input("tlshello", &app.frag_packets)
                    .font(ui_font(Weight::Normal))
                    .on_input(Message::FragPacketsChanged)
                    .size(s(10.8))
                    .padding(Padding::from([s(7.0), s(8.0)]))
                    .style(input_style(p)),
            ]
            .spacing(s(6.0)),
        ]
        .spacing(s(7.0)),
    )
    .width(Length::Fill)
    .padding(s(9.0))
    .style(card2_style(p, 10.0));

    let core_choices: [(Option<EngineId>, &str); 4] = [
        (None, tr.methods_core_auto),
        (Some(EngineId::Xray), "Xray"),
        (Some(EngineId::SingBox), "sing-box"),
        (Some(EngineId::Zurvan), "Zurvan"),
    ];
    let mut core_picker_row = row![].spacing(s(6.0)).width(Length::Fill);
    for (choice, label) in core_choices {
        let active = app.preferred_core == choice;
        core_picker_row = core_picker_row.push(
            button(
                container(txt_for(
                    lang,
                    label,
                    10.5,
                    if active { Weight::Bold } else { Weight::Semibold },
                    if active { p.chip_tx } else { p.text },
                ))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(6.5), s(4.0)]))
            .on_press(Message::SetPreferredCore(choice))
            .style(move |_, _| button::Style {
                background: Some(Background::Color(if active {
                    p.chip_bg
                } else {
                    p.panel
                })),
                border: Border {
                    color: if active { p.chip_bd } else { p.border2 },
                    width: 1.0,
                    radius: s(8.0).into(),
                },
                ..Default::default()
            }),
        );
    }

    let core_picker_card = container(
        column![
            container(txt_for(
                lang,
                tr.methods_preferred_core,
                11.8,
                Weight::Bold,
                p.text
            ))
            .width(Length::Fill)
            .align_x(align_h),
            container(txt_for(
                lang,
                tr.methods_preferred_core_desc,
                10.0,
                Weight::Normal,
                p.muted,
            ))
            .width(Length::Fill)
            .align_x(align_h),
            core_picker_row,
        ]
        .spacing(s(7.0)),
    )
    .width(Length::Fill)
    .padding(s(10.0))
    .style(card2_style(p, 10.0));

    let cores = [
        (EngineId::Xray, "Xray-core", "VLESS · VMess · Trojan · SS · Reality"),
        (EngineId::SingBox, "sing-box", "Hysteria2 · TUIC · ShadowTLS · AnyTLS"),
        (EngineId::Zurvan, "Zurvan Core", "VLESS · VMess · Trojan · SS · Hysteria2 · TUIC · DNS Tunnel"),
        (EngineId::WireGuard, "WireGuard", "WireGuard Full Tunnel"),
        (EngineId::OpenVpn, "OpenVPN", "OpenVPN Full Tunnel"),
        (EngineId::Ssh, "SSH", "OpenSSH SOCKS Tunnel"),
        (EngineId::Dnstt, "DNSTT", "DNSTT DNS Tunnel"),
        (EngineId::MasterDns, "MasterDNS", "MasterDNS Tunnel"),
        (EngineId::VayDns, "VayDNS", "VayDNS Tunnel"),
        (EngineId::Slipstream, "Slipstream", "Slipstream DNS Tunnel"),
        (EngineId::Mhrv, "MasterHttpRelayVPN", "HTTP / CDN Relay"),
    ];

    let mut cores_col = Column::new().spacing(s(6.0)).width(Length::Fill);
    let check_updates_btn = button(txt_for(
        lang,
        if app.core_checking_updates {
            tr.methods_core_checking
        } else {
            tr.methods_core_check_updates
        },
        9.6,
        Weight::Bold,
        if app.core_checking_updates {
            p.muted
        } else {
            p.chip_tx
        },
    ))
    .padding(Padding::from([s(4.5), s(9.0)]))
    .on_press_maybe((!app.core_checking_updates).then_some(Message::CheckCoreUpdates))
    .style(ghost_btn_style(p, 7.5));

    let cores_title_lbl = txt_for(lang, tr.methods_cores_title, 11.2, Weight::Bold, p.muted);
    let cores_header = if rtl {
        row![check_updates_btn, horizontal_space(), cores_title_lbl]
    } else {
        row![cores_title_lbl, horizontal_space(), check_updates_btn]
    }
    .align_y(Alignment::Center)
    .width(Length::Fill);
    cores_col = cores_col.push(cores_header);

    if let Some(notice) = &app.core_notice {
        cores_col = cores_col.push(
            container(txt_for(lang, notice, 10.2, Weight::Semibold, p.chip_tx))
                .width(Length::Fill)
                .align_x(align_h),
        );
    }
    for (id, name, desc) in cores {
        let cached = app.core_statuses.get(&id);
        let ready = cached.map(|st| st.installed).unwrap_or(false);
        let can_manage = cached
            .map(|st| st.can_manage)
            .unwrap_or_else(|| core_packages::releases::supported(id));
        let installed_ver = cached.and_then(|st| st.version.as_deref());
        let busy = app.core_busy == Some(id);
        let badge_color = if ready { p.chip_tx } else { p.muted };
        let ver_text = if cached.is_none() {
            tr.methods_core_loading.to_owned()
        } else if let Some(v) = installed_ver {
            let clean = v.trim_start_matches('v');
            format!("v{clean}")
        } else if ready {
            tr.methods_core_ready.into()
        } else {
            tr.methods_core_not_installed.into()
        };

        let latest_info = app.core_latest.get(&id);
        let mut has_update = false;
        let mut update_pill: Option<(String, Color)> = None;
        if let Some(Ok(latest_raw)) = latest_info {
            let latest_clean = latest_raw.trim_start_matches('v');
            if let Some(cur) = installed_ver {
                let cur_clean = cur.trim_start_matches('v');
                if !latest_clean.is_empty() && latest_clean != cur_clean {
                    has_update = true;
                    update_pill = Some((
                        format!("{} · v{latest_clean}", tr.methods_core_update_avail),
                        p.orange,
                    ));
                } else {
                    update_pill = Some((format!("✓ {}", tr.methods_core_up_to_date), p.accent));
                }
            } else if ready {
                has_update = true;
                update_pill = Some((format!("v{latest_clean}"), p.orange));
            } else {
                update_pill = Some((format!("v{latest_clean}"), p.muted));
            }
        }

        let mut actions = row![].spacing(s(5.0)).align_y(Alignment::Center);
        if busy {
            actions = actions.push(txt_for(
                lang,
                tr.methods_core_working,
                9.5,
                Weight::Semibold,
                p.chip_tx,
            ));
        } else {
            if can_manage {
                let upd_btn = button(txt_for(
                    lang,
                    if ready {
                        tr.methods_core_update
                    } else {
                        tr.methods_core_install
                    },
                    9.5,
                    Weight::Bold,
                    if has_update {
                        p.on_accent
                    } else if ready {
                        p.text
                    } else {
                        p.chip_tx
                    },
                ))
                .padding(Padding::from([s(4.0), s(8.0)]))
                .on_press(Message::InstallCore(id, ready));
                let upd_btn = if has_update {
                    upd_btn.style(primary_btn_style(p, 7.0))
                } else {
                    upd_btn.style(ghost_btn_style(p, 7.0))
                };
                actions = actions.push(upd_btn);
            }
            if ready {
                actions = actions.push(
                    button(txt_for(
                        lang,
                        tr.methods_core_verify,
                        9.5,
                        Weight::Semibold,
                        p.muted,
                    ))
                    .padding(Padding::from([s(4.0), s(7.0)]))
                    .on_press(Message::VerifyCore(id))
                    .style(ghost_btn_style(p, 7.0)),
                );
            }
        }

        let badge = container(txt_for(lang, ver_text, 9.2, Weight::Semibold, badge_color))
            .padding(Padding::from([s(2.5), s(7.0)]))
            .style(move |_| container::Style {
                background: Some(Background::Color(if ready {
                    p.chip_bg
                } else {
                    p.panel
                })),
                border: Border {
                    color: if ready { p.chip_bd } else { p.border2 },
                    width: 1.0,
                    radius: s(7.0).into(),
                },
                ..Default::default()
            });

        let mut badges_row = row![badge].spacing(s(5.0)).align_y(Alignment::Center);
        if let Some((pill_txt, pill_col)) = update_pill {
            badges_row = badges_row.push(
                container(txt_for(lang, pill_txt, 8.8, Weight::Semibold, pill_col))
                    .padding(Padding::from([s(2.0), s(6.5)]))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(with_alpha(pill_col, 0.12))),
                        border: Border {
                            color: with_alpha(pill_col, 0.30),
                            width: 1.0,
                            radius: s(7.0).into(),
                        },
                        ..Default::default()
                    }),
            );
        }

        let info_col = column![
            txt_for(lang, name, 11.4, Weight::Bold, p.text),
            txt_for(lang, desc, 9.6, Weight::Normal, p.muted),
        ]
        .spacing(s(1.5))
        .align_x(align_x);

        let top_row = if rtl {
            row![badges_row, horizontal_space(), info_col]
        } else {
            row![info_col, horizontal_space(), badges_row]
        }
        .align_y(Alignment::Center);

        let act_row = if rtl {
            row![actions, horizontal_space()]
        } else {
            row![horizontal_space(), actions]
        }
        .align_y(Alignment::Center);

        cores_col = cores_col.push(
            container(column![top_row, act_row].spacing(s(5.0)))
                .width(Length::Fill)
                .padding(Padding::from([s(8.0), s(10.0)]))
                .style(card2_style(p, 10.0)),
        );
    }

    column![core_picker_card, sni_card, frag_card, cores_col]
        .spacing(s(8.0))
        .width(Length::Fill)
        .into()
}

fn toggle_row<'a>(
    lang: LangChoice,
    p: Palette,
    label: &'static str,
    sub: &'static str,
    on: bool,
    msg: Message,
) -> Element<'a, Message> {
    let rtl = i18n::is_rtl(lang);
    let pill = button(
        container(
            container(horizontal_space())
                .width(Length::Fixed(s(15.0)))
                .height(Length::Fixed(s(15.0)))
                .style(move |_| container::Style {
                    background: Some(Background::Color(if on {
                        p.on_accent
                    } else {
                        p.toggle_knob_off
                    })),
                    border: Border {
                        radius: s(7.5).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        )
        .width(Length::Fixed(s(35.0)))
        .height(Length::Fixed(s(20.0)))
        .padding(s(2.5))
        .align_x(if on {
            Horizontal::Right
        } else {
            Horizontal::Left
        })
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(if on {
                p.accent
            } else {
                p.toggle_off
            })),
            border: Border {
                radius: s(10.0).into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    )
    .padding(0)
    .on_press(msg)
    .style(|_, _| button::Style {
        background: None,
        ..Default::default()
    });

    let info = column![
        txt_for(lang, label, 11.8, Weight::Semibold, p.text),
        txt_for(lang, sub, 9.6, Weight::Normal, p.muted),
    ]
    .spacing(s(1.5))
    .align_x(if rtl { Alignment::End } else { Alignment::Start });

    let content = if rtl {
        row![pill, horizontal_space(), info]
    } else {
        row![info, horizontal_space(), pill]
    }
    .spacing(s(10.0))
    .align_y(Alignment::Center);

    container(content)
        .width(Length::Fill)
        .padding(Padding::from([s(9.0), s(11.0)]))
        .style(card2_style(p, 10.0))
        .into()
}

fn action_row<'a>(
    lang: LangChoice,
    p: Palette,
    label: &'static str,
    sub: &'static str,
    btn_text: &'static str,
    msg: Message,
) -> Element<'a, Message> {
    let rtl = i18n::is_rtl(lang);
    let btn = button(txt_for(lang, btn_text, 10.5, Weight::Semibold, p.chip_tx))
        .padding(Padding::from([s(5.5), s(11.0)]))
        .on_press(msg)
        .style(ghost_btn_style(p, 8.0));

    let info = column![
        txt_for(lang, label, 11.8, Weight::Semibold, p.text),
        txt_for(lang, sub, 9.6, Weight::Normal, p.muted),
    ]
    .spacing(s(1.5))
    .align_x(if rtl { Alignment::End } else { Alignment::Start });

    let content = if rtl {
        row![btn, horizontal_space(), info]
    } else {
        row![info, horizontal_space(), btn]
    }
    .spacing(s(10.0))
    .align_y(Alignment::Center);

    container(content)
        .width(Length::Fill)
        .padding(Padding::from([s(9.0), s(11.0)]))
        .style(card2_style(p, 10.0))
        .into()
}

fn port_row<'a>(
    lang: LangChoice,
    p: Palette,
    label: &'static str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
    on_submit: Option<Message>,
) -> Element<'a, Message> {
    let rtl = i18n::is_rtl(lang);
    let mut input = text_input("", value)
        .on_input(on_input)
        .width(Length::Fixed(s(92.0)))
        .size(s(11.5))
        .padding(Padding::from([s(5.5), s(9.0)]))
        .style(input_style(p));
    if let Some(msg) = on_submit {
        input = input.on_submit(msg);
    }
    let lbl = txt_for(lang, label, 11.8, Weight::Semibold, p.text);

    let content = if rtl {
        row![input, horizontal_space(), lbl]
    } else {
        row![lbl, horizontal_space(), input]
    }
    .align_y(Alignment::Center);

    container(content)
        .width(Length::Fill)
        .padding(Padding::from([s(8.0), s(11.0)]))
        .style(card2_style(p, 10.0))
        .into()
}
