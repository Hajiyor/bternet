//! Home screen wired to live `CoreRuntime`, real Public IP, traffic, logs & animated sidebar.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use iced::alignment::{Horizontal, Vertical};
use iced::font::Weight;
use iced::widget::text::{Shaping, Wrapping};
use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, stack, vertical_space,
    Column,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Vector};

use crate::engine::logbus::LogLevel;
use crate::i18n;
use crate::icons;
use crate::state::{format_bytes, format_rate, App, LangChoice, Message, PowerState, Tab};
use crate::sys::proxy::ProxyMode;
use crate::theme::{
    bidi_for, card_style, divider, ghost_btn_style, mono, primary_btn_style, s, scroll_style,
    txt_for, vscroll_dir, with_alpha, Palette,
};

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

fn power_orb_texture(
    connected: bool,
    connecting: bool,
    tone: Color,
    is_dark: bool,
) -> image::Handle {
    type Key = (bool, bool, [u8; 3], bool);
    static CACHE: OnceLock<Mutex<HashMap<Key, image::Handle>>> = OnceLock::new();
    let tr = (tone.r * 255.0).round() as u8;
    let tg = (tone.g * 255.0).round() as u8;
    let tb = (tone.b * 255.0).round() as u8;
    let key = (connected, connecting, [tr, tg, tb], is_dark);

    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(h) = map.get(&key) {
            return h.clone();
        }
    }

    // High-res 420x420 RGBA orb with true smooth radial gradient + Gaussian glow + AA ring
    const N: u32 = 420;
    let mut pixels = vec![0u8; (N * N * 4) as usize];
    let c = N as f32 * 0.5;
    let outer_r = N as f32 * 0.405; // crisp outer ring radius
    let inner_r = N as f32 * 0.340; // inner knob radius
    let ring_w = if connected { 3.2 } else { 2.4 };

    let smoothstep = |e0: f32, e1: f32, x: f32| -> f32 {
        let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };

    for y in 0..N {
        for x in 0..N {
            let dx = x as f32 + 0.5 - c;
            let dy = y as f32 + 0.5 - c;
            let dist = (dx * dx + dy * dy).sqrt();

            // Accumulate premultiplied RGBA
            let mut r = 0.0_f32;
            let mut g = 0.0_f32;
            let mut b = 0.0_f32;
            let mut a = 0.0_f32;

            let blend = |r: &mut f32, g: &mut f32, b: &mut f32, a: &mut f32, sr: f32, sg: f32, sb: f32, sa: f32| {
                let sa = sa.clamp(0.0, 1.0);
                let inv = 1.0 - sa;
                *r = sr * sa + *r * inv;
                *g = sg * sa + *g * inv;
                *b = sb * sa + *b * inv;
                *a = sa + *a * inv;
            };

            // 1. Soft Gaussian outer glow when connected — smoothly faded to 0 before texture edges
            if connected && dist >= inner_r - 2.0 && dist < c - 2.0 {
                let d_out = (dist - inner_r).max(0.0);
                let sigma = N as f32 * 0.058;
                let edge_fade = 1.0 - smoothstep(outer_r + 6.0, c - 4.0, dist);
                let glow = (-0.5 * (d_out / sigma).powi(2)).exp() * 0.36 * edge_fade;
                if glow > 0.002 {
                    blend(&mut r, &mut g, &mut b, &mut a, tone.r, tone.g, tone.b, glow);
                }
            }

            // 2. Crisp anti-aliased thin outer ring
            let ring_dist = (dist - outer_r).abs();
            let ring_cov = 1.0 - smoothstep(ring_w * 0.5 - 0.9, ring_w * 0.5 + 0.9, ring_dist);
            if ring_cov > 0.001 {
                let ring_alpha = if connected {
                    0.48
                } else if connecting {
                    0.36
                } else if is_dark {
                    0.26
                } else {
                    0.32
                };
                blend(
                    &mut r,
                    &mut g,
                    &mut b,
                    &mut a,
                    tone.r,
                    tone.g,
                    tone.b,
                    ring_cov * ring_alpha,
                );
            }

            // 3. Inner knob disc with smooth radial gradient (matching Betrnet.dc.html)
            let disc_cov = 1.0 - smoothstep(inner_r - 1.1, inner_r + 1.1, dist);
            if disc_cov > 0.001 {
                // Radial gradient center offset slightly upward (50%, 32%) like CSS
                let gx = dx;
                let gy = dy + inner_r * 0.34;
                let gdist = ((gx * gx + gy * gy).sqrt() / (inner_r * 1.45)).clamp(0.0, 1.0);
                let gt = gdist * gdist * (3.0 - 2.0 * gdist);

                let (kr, kg, kb) = if connected {
                    // Bright gradient #2BF07A -> #14C96A (or tone -> darker tone)
                    let t_lin = ((dx * 0.4 + dy * 0.9) / (inner_r * 2.0) + 0.5).clamp(0.0, 1.0);
                    (
                        tone.r * (1.0 - 0.18 * t_lin),
                        tone.g * (1.0 - 0.14 * t_lin),
                        tone.b * (1.0 - 0.14 * t_lin),
                    )
                } else if is_dark {
                    // CSS: radial-gradient(circle at 50% 32%, #183625, #0B1912)
                    let top_r = 0.08 + tone.r * 0.11;
                    let top_g = 0.14 + tone.g * 0.14;
                    let top_b = 0.10 + tone.b * 0.10;
                    let bot_r = 0.045;
                    let bot_g = 0.092;
                    let bot_b = 0.068;
                    (
                        top_r + (bot_r - top_r) * gt,
                        top_g + (bot_g - top_g) * gt,
                        top_b + (bot_b - top_b) * gt,
                    )
                } else {
                    // Light themes: soft low-glare off-white disc (#F5F7FA -> #E4E8EE)
                    (
                        0.96 - 0.07 * gt,
                        0.97 - 0.06 * gt,
                        0.98 - 0.05 * gt,
                    )
                };
                blend(&mut r, &mut g, &mut b, &mut a, kr, kg, kb, disc_cov);

                // Subtle 1.5px inner rim border when disconnected
                if !connected {
                    let rim_dist = (dist - (inner_r - 1.2)).abs();
                    let rim_cov = 1.0 - smoothstep(0.5, 2.0, rim_dist);
                    if rim_cov > 0.001 {
                        blend(
                            &mut r,
                            &mut g,
                            &mut b,
                            &mut a,
                            tone.r,
                            tone.g,
                            tone.b,
                            rim_cov * if is_dark { 0.28 } else { 0.22 },
                        );
                    }
                }
            }

            let idx = ((y * N + x) * 4) as usize;
            if a > 0.001 {
                pixels[idx] = ((r / a).clamp(0.0, 1.0) * 255.0).round() as u8;
                pixels[idx + 1] = ((g / a).clamp(0.0, 1.0) * 255.0).round() as u8;
                pixels[idx + 2] = ((b / a).clamp(0.0, 1.0) * 255.0).round() as u8;
                pixels[idx + 3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }

    let handle = image::Handle::from_rgba(N, N, pixels);
    if let Ok(mut map) = cache.lock() {
        if map.len() > 24 {
            map.clear();
        }
        map.insert(key, handle.clone());
    }
    handle
}

fn mask_ip(ip: &str) -> String {
    if ip.contains(':') {
        let first = ip.split(':').next().unwrap_or("");
        format!("{first}:****:****")
    } else {
        let parts: Vec<&str> = ip.split('.').collect();
        if parts.is_empty() {
            ip.to_owned()
        } else {
            format!("{}.***.***.***", parts[0])
        }
    }
}

fn format_revealed_ip(ip: &str) -> String {
    if !ip.contains(':') || ip.len() <= 16 {
        return ip.to_owned();
    }
    let groups: Vec<&str> = ip.split(':').filter(|part| !part.is_empty()).collect();
    if groups.len() >= 3 {
        format!("{}:{}:…:{}", groups[0], groups[1], groups[groups.len() - 1])
    } else {
        ip.chars().take(16).collect()
    }
}

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let lang = app.lang;
    let tr = i18n::strings(lang);
    let connected = app.power == PowerState::On;
    let connecting = app.power == PowerState::Connecting;
    let selected = app.selected_config();

    // --- Top row: [Logs] [TUN] [ProxyMode] <space> [IP Chip] ---
    let ip_text = match &app.public_ip {
        Some(info) => {
            if app.ip_masked {
                mask_ip(&info.ip)
            } else {
                format_revealed_ip(&info.ip)
            }
        }
        None => "···".into(),
    };
    let ip_cc = app
        .public_ip
        .as_ref()
        .and_then(|i| i.country.as_deref())
        .unwrap_or("");

    let ip_chip = button(
        row![
            mono(ip_text, 10.5, p.chip_tx)
                .shaping(Shaping::Advanced)
                .wrapping(Wrapping::None),
            icons::flag(ip_cc, 18.0, 12.0),
        ]
        .spacing(s(6.0))
        .align_y(Alignment::Center),
    )
    .width(Length::Shrink)
    .padding(Padding::from([s(5.5), s(10.0)]))
    .on_press(Message::ToggleIpMask)
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(p.chip_bg)),
            border: Border {
                color: if hovered { p.accent } else { p.chip_bd },
                width: 1.0,
                radius: s(20.0).into(),
            },
            ..Default::default()
        }
    });

    let pm_dot = match app.proxy_mode {
        ProxyMode::Set => p.accent,
        ProxyMode::Clear => p.red,
        ProxyMode::Noset => p.orange,
    };

    let proxy_btn = button(
        row![
            icons::icon(icons::CHEVRON_DOWN, 11.0, p.muted),
            txt_for(lang, i18n::proxy_mode_label(lang, app.proxy_mode), 11.0, Weight::Semibold, p.text),
            container(horizontal_space())
                .width(Length::Fixed(s(6.0)))
                .height(Length::Fixed(s(6.0)))
                .style(move |_| container::Style {
                    background: Some(Background::Color(pm_dot)),
                    border: Border {
                        radius: s(3.0).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        ]
        .spacing(s(6.0))
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([s(5.5), s(8.0)]))
    .on_press(Message::ToggleProxyMenu)
    .style(ghost_btn_style(p, 10.0));

    let tun_active = app.endpoints.as_ref().is_some_and(|e| e.tun_active) || app.tun;
    let tun_btn = button(
        row![
            mono("TUN", 10.5, if tun_active { p.accent } else { p.muted }),
            icons::icon(
                icons::SHIELD,
                13.0,
                if tun_active { p.accent } else { p.muted },
            ),
        ]
        .spacing(s(5.0))
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([s(5.5), s(8.0)]))
    .on_press(Message::ToggleTun)
    .style(move |_, _| button::Style {
        background: Some(Background::Color(if tun_active {
            with_alpha(p.accent, 0.14)
        } else {
            p.panel2
        })),
        border: Border {
            color: if tun_active {
                with_alpha(p.accent, 0.32)
            } else {
                p.border2
            },
            width: 1.0,
            radius: s(10.0).into(),
        },
        ..Default::default()
    });

    let logs_btn = button(
        container(icons::icon(icons::LOGS, 15.0, p.muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(s(29.0)))
    .height(Length::Fixed(s(29.0)))
    .padding(0)
    .on_press(Message::ToggleLogs(true))
    .style(ghost_btn_style(p, 10.0));

    let game_actions = row![logs_btn, tun_btn, proxy_btn]
        .spacing(s(6.0))
        .align_y(Alignment::Center);

    let proxy_dropdown: Option<Element<'a, Message>> = if app.proxy_menu_open {
        let mut menu_col = Column::new().spacing(s(2.0)).width(Length::Fill);
        for mode in [ProxyMode::Set, ProxyMode::Clear, ProxyMode::Noset] {
            let active = app.proxy_mode == mode;
            let dot = match mode {
                ProxyMode::Set => p.accent,
                ProxyMode::Clear => p.red,
                ProxyMode::Noset => p.orange,
            };
            menu_col = menu_col.push(
                button(
                    row![
                        horizontal_space(),
                        txt_for(
                            lang,
                            i18n::proxy_mode_label(lang, mode),
                            11.5,
                            if active { Weight::Bold } else { Weight::Semibold },
                            if active { p.chip_tx } else { p.text },
                        ),
                        container(horizontal_space())
                            .width(Length::Fixed(s(7.0)))
                            .height(Length::Fixed(s(7.0)))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(dot)),
                                border: Border {
                                    radius: s(3.5).into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                    ]
                    .spacing(s(8.0))
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(8.0), s(10.0)]))
                .on_press(Message::SetProxyMode(mode))
                .style(move |_, status| button::Style {
                    background: if active {
                        Some(Background::Color(with_alpha(p.accent, 0.14)))
                    } else {
                        match status {
                            button::Status::Hovered => Some(Background::Color(p.panel)),
                            _ => None,
                        }
                    },
                    border: Border {
                        radius: s(8.0).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            );
        }
        let menu_card = container(menu_col)
            .width(Length::Fixed(s(146.0)))
            .padding(s(5.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(p.menu_bg)),
                border: Border {
                    color: p.border,
                    width: 1.0,
                    radius: s(11.0).into(),
                },
                shadow: Shadow {
                    color: with_alpha(Color::BLACK, 0.48),
                    offset: Vector::new(0.0, s(8.0)),
                    blur_radius: s(22.0),
                },
                ..Default::default()
            });
        Some(menu_card.into())
    } else {
        None
    };

    // --- Power button ---
    let tone = if tun_active {
        p.blue
    } else {
        match app.proxy_mode {
            ProxyMode::Clear => p.red,
            ProxyMode::Noset => p.orange,
            ProxyMode::Set => p.accent,
        }
    };
    let inner_icon: Element<'a, Message> = if connecting {
        let dots = match app.connect_ticks % 4 {
            0 => "●○○",
            1 => "○●○",
            2 => "○○●",
            _ => "●●●",
        };
        mono(dots, 20.0, tone).into()
    } else {
        icons::icon(
            icons::POWER,
            46.0,
            if connected { p.on_accent } else { p.muted },
        )
        .into()
    };

    let btn_size = s(212.0).round();
    let orb_handle = power_orb_texture(connected, connecting, tone, app.theme.is_dark());
    let power_orb = image(orb_handle)
        .width(Length::Fixed(btn_size))
        .height(Length::Fixed(btn_size));

    let icon_overlay = container(inner_icon)
        .width(Length::Fixed(btn_size))
        .height(Length::Fixed(btn_size))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    let power_btn = button(stack![power_orb, icon_overlay])
        .width(Length::Fixed(btn_size))
        .height(Length::Fixed(btn_size))
        .padding(0)
        .on_press(Message::TogglePower)
        .style(|_, _| button::Style {
            background: None,
            ..Default::default()
        });

    let status_label = match app.power {
        PowerState::On => tr.status_connected,
        PowerState::Connecting => tr.status_connecting,
        PowerState::Off => tr.status_disconnected,
    };
    let (sub_label, sub_color): (String, Color) = if let Some(err) = &app.conn_error {
        (err.clone(), p.red)
    } else {
        let s = match app.power {
            PowerState::On => {
                if tun_active {
                    tr.sub_tun_active.into()
                } else {
                    selected
                        .map(|c| c.display_name())
                        .unwrap_or_else(|| tr.sub_connected.into())
                }
            }
            PowerState::Connecting => tr.sub_starting_core.into(),
            PowerState::Off => {
                if selected.is_some() {
                    tr.sub_tap_to_connect.into()
                } else {
                    tr.sub_add_config_first.into()
                }
            }
        };
        (s, p.muted)
    };

    let server_card = view_server_card(app, p, connected);

    let (down_val, down_unit) = format_bytes(app.traffic.down_bytes);
    let (up_val, up_unit) = format_bytes(app.traffic.up_bytes);
    let (tot_val, tot_unit) = format_bytes(app.traffic.down_bytes + app.traffic.up_bytes);

    let data_box = stat_box(
        lang,
        p,
        icons::CHART,
        tr.stat_data_usage,
        mono(format!("{tot_val} {tot_unit}"), 9.5, p.muted).into(),
        (down_val, down_unit),
        (up_val, up_unit),
    );

    let speed_btn = button(
        container(icons::icon(icons::BOLT, 13.0, p.muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(s(24.0)))
    .height(Length::Fixed(s(24.0)))
    .padding(0)
    .on_press(Message::SelectTab(Tab::Speed))
    .style(ghost_btn_style(p, 7.0));

    let speed_box = stat_box(
        lang,
        p,
        icons::SPEED,
        tr.stat_speed,
        speed_btn.into(),
        if connected {
            format_rate(app.down_bps)
        } else {
            ("-".into(), "")
        },
        if connected {
            format_rate(app.up_bps)
        } else {
            ("-".into(), "")
        },
    );

    let socks_addr = app
        .endpoints
        .as_ref()
        .and_then(|e| e.socks.as_ref())
        .map(|ep| format!("{}:{}", ep.host, ep.port))
        .unwrap_or_else(|| format!("127.0.0.1:{}", app.socks_port));

    let copy_btn = |key: String, val: String| {
        let copied = app.copied_key.as_deref() == Some(key.as_str());
        button(
            container(txt_for(
                lang,
                if copied { tr.copied } else { tr.copy },
                9.5,
                Weight::Semibold,
                if copied { p.chip_tx } else { p.muted },
            ))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(Padding::from([s(3.0), s(7.0)]))
        .on_press(Message::CopyText(key, val))
        .style(ghost_btn_style(p, 7.0))
    };

    let mut endpoints_col = column![
        row![
            copy_btn("socks".into(), socks_addr.clone()),
            horizontal_space(),
            mono(socks_addr.clone(), 11.5, p.text),
            container(mono("SOCKS", 9.0, p.blue))
                .padding(Padding::from([s(2.5), s(7.0)]))
                .style(move |_| container::Style {
                    background: Some(Background::Color(with_alpha(p.blue, 0.14))),
                    border: Border { radius: s(6.0).into(), ..Default::default() },
                    ..Default::default()
                }),
        ]
        .spacing(s(8.0))
        .align_y(Alignment::Center),
    ]
    .spacing(s(7.0));

    if connected && app.lan_sharing {
        if let Some(ep) = &app.endpoints {
            for (idx, lan_addr) in ep.lan_addresses.iter().enumerate() {
                endpoints_col = endpoints_col.push(
                    row![
                        copy_btn(format!("lan-{idx}"), lan_addr.clone()),
                        horizontal_space(),
                        mono(lan_addr.clone(), 11.5, p.text),
                        container(mono("LAN", 9.0, p.accent))
                            .padding(Padding::from([s(2.5), s(7.0)]))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(p.chip_bg)),
                                border: Border { radius: s(6.0).into(), ..Default::default() },
                                ..Default::default()
                            }),
                    ]
                    .spacing(s(8.0))
                    .align_y(Alignment::Center),
                );
            }
        }
    }

    let socks_bar = container(endpoints_col)
        .width(Length::Fill)
        .padding(Padding::from([s(4.0), s(2.0)]));

    // Dedicated minimal Game Mode Home (matching app/src/screens/HomeScreen.tsx)
    if app.game_mode {
        let game_action = if connected {
            tr.action_disconnect
        } else if connecting {
            tr.status_connecting
        } else {
            tr.action_connect
        };
        let game_btn = button(
            container(txt_for(lang, game_action, 14.0, Weight::Bold, p.on_accent))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(13.0), s(16.0)]))
        .on_press(Message::TogglePower)
        .style(primary_btn_style(p, 11.0));

        let game_server = button(
            row![
                icons::icon(icons::CHEVRON_LEFT, 14.0, p.muted),
                horizontal_space(),
                txt_for(
                    lang,
                    selected
                        .map(|c| c.display_name())
                        .unwrap_or_else(|| tr.select_server.into()),
                    12.5,
                    Weight::Semibold,
                    p.text,
                ),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(10.0), s(12.0)]))
        .on_press(Message::ToggleServerPicker(!app.server_picker_open))
        .style(ghost_btn_style(p, 10.0));

        let mut gcol = column![
            container(txt_for(lang, tr.game_mode_badge, 10.5, Weight::Semibold, p.chip_tx))
                .padding(Padding::from([s(4.0), s(10.0)]))
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.chip_bg)),
                    border: Border { color: p.chip_bd, width: 1.0, radius: s(8.0).into() },
                    ..Default::default()
                }),
            vertical_space().height(Length::Fixed(s(14.0))),
            txt_for(lang, status_label, 22.0, Weight::Bold, p.text),
            txt_for(lang, sub_label, 12.0, Weight::Normal, sub_color),
            vertical_space().height(Length::Fixed(s(18.0))),
            game_btn,
            game_server,
            game_actions,
        ]
        .spacing(s(10.0))
        .align_x(Alignment::Center)
        .width(Length::Fill);

        if let Some(menu) = proxy_dropdown {
            gcol = gcol.push(menu);
        }
        gcol = gcol
            .push(vertical_space().height(Length::Fill))
            .push(socks_bar);

        return container(gcol)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding::from([s(22.0), s(22.0)]))
            .into();
    }

    let top_row = row![game_actions, horizontal_space(), ip_chip]
        .align_y(Alignment::Center)
        .width(Length::Fill);

    let mut content: Column<'a, Message> = column![top_row]
        .align_x(Alignment::Center)
        .width(Length::Fill);

    let v_sep = container(iced::widget::vertical_space())
        .width(Length::Fixed(1.0))
        .height(Length::Fixed(s(64.0)))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.border2)),
            ..Default::default()
        });

    let unified_stats = container(
        column![
            row![data_box, v_sep, speed_box]
                .spacing(s(10.0))
                .align_y(Alignment::Center)
                .width(Length::Fill),
            divider(p.border2),
            socks_bar,
        ]
        .spacing(s(8.0)),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(11.0), s(12.0)]))
    .style(card_style(p, 13.0));

    content = content
        .push(vertical_space().height(Length::Fixed(s(14.0))))
        .push(power_btn)
        .push(vertical_space().height(Length::Fixed(s(6.0))))
        .push(txt_for(lang, status_label, 21.0, Weight::Bold, p.text))
        .push(txt_for(lang, sub_label, 12.5, Weight::Normal, sub_color))
        .push(vertical_space().height(Length::Fixed(s(14.0))))
        .push(server_card)
        .push(vertical_space().height(Length::Fixed(s(10.0))))
        .push(unified_stats);

    let base = container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding {
            top: s(18.0),
            right: s(22.0),
            bottom: s(12.0),
            left: s(22.0),
        });

    if let Some(menu) = proxy_dropdown {
        let backdrop = iced::widget::mouse_area(
            container(horizontal_space())
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::ToggleProxyMenu);

        let floating = container(menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Left)
            .align_y(Vertical::Top)
            .padding(Padding {
                top: s(52.0),
                right: 0.0,
                bottom: 0.0,
                left: s(112.0),
            });

        return stack![base, backdrop, floating]
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }

    base.into()
}

fn view_server_card<'a>(app: &'a App, p: Palette, connected: bool) -> Element<'a, Message> {
    let lang = app.lang;
    let tr = i18n::strings(lang);
    let selected = app.selected_config();

    let (cc, title, subtitle, tls_badge, ping_ms) = if let Some(cfg) = selected {
        let tls_label = if cfg.tls.eq_ignore_ascii_case("reality") {
            "TLS · Reality".into()
        } else {
            cfg.tls.to_uppercase()
        };
        (
            cfg.resolved_cc(),
            cfg.display_name(),
            format!("{}:{} · {}", cfg.addr, cfg.port, cfg.proto_label),
            Some(tls_label),
            cfg.ping_ms,
        )
    } else {
        (
            String::new(),
            tr.no_config_selected.into(),
            tr.click_to_add_or_select.into(),
            None,
            None,
        )
    };

    let flag_box = container(icons::flag(&cc, 26.0, 18.0))
        .width(Length::Fixed(s(38.0)))
        .height(Length::Fixed(s(38.0)))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.panel2)),
            border: Border {
                color: if connected { p.accent } else { p.border2 },
                width: 1.0,
                radius: s(10.0).into(),
            },
            ..Default::default()
        });

    let display_title = if tls_badge.is_some() {
        truncate_chars(&title, 15)
    } else {
        truncate_chars(&title, 24)
    };
    let display_subtitle = truncate_chars(&subtitle, 28);

    let mut title_row = row![txt_for(lang, display_title, 13.5, Weight::Semibold, p.text).wrapping(Wrapping::None)]
        .spacing(s(7.0))
        .align_y(Alignment::Center);

    if let Some(tls) = tls_badge {
        title_row = title_row.push(
            container(mono(tls, 9.0, p.chip_tx).wrapping(Wrapping::None))
                .padding(Padding::from([s(2.0), s(7.0)]))
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.chip_bg)),
                    border: Border {
                        color: p.chip_bd,
                        width: 1.0,
                        radius: s(8.0).into(),
                    },
                    ..Default::default()
                }),
        );
    }

    let info = column![
        title_row,
        if selected.is_some() {
            mono(display_subtitle, 10.5, p.muted).wrapping(Wrapping::None)
        } else {
            txt_for(lang, display_subtitle, 10.5, Weight::Normal, p.muted).wrapping(Wrapping::None)
        },
    ]
    .spacing(s(3.0))
    .width(Length::Fill);

    let main_btn = button(
        row![flag_box, info, icons::icon(icons::CHEVRON_LEFT, 16.0, p.muted)]
            .spacing(s(11.0))
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(0)
    .on_press(Message::ToggleServerPicker(!app.server_picker_open))
    .style(|_, _| button::Style {
        background: None,
        ..Default::default()
    });

    let lit = match ping_ms {
        None => 0,
        Some(ms) if ms < 0 => 0,
        Some(ms) if ms < 60 => 4,
        Some(ms) if ms < 120 => 3,
        Some(ms) if ms < 220 => 2,
        Some(_) => 1,
    };
    let ping_color = match ping_ms {
        None => p.muted,
        Some(ms) if ms < 0 => p.red,
        Some(ms) if ms <= 220 => p.accent,
        Some(ms) if ms <= 380 => p.orange,
        Some(_) => p.red,
    };

    let bars = row![
        signal_bar(6.0, if lit >= 1 { ping_color } else { p.border }),
        signal_bar(10.0, if lit >= 2 { ping_color } else { p.border }),
        signal_bar(14.0, if lit >= 3 { ping_color } else { p.border }),
        signal_bar(16.0, if lit >= 4 { ping_color } else { p.border }),
    ]
    .spacing(s(2.0))
    .align_y(Alignment::End);

    let is_pinging_sel = selected.is_some_and(|c| app.pinging_ids.contains(&c.id));
    let ping_label = if is_pinging_sel {
        match app.ping_ticks % 3 {
            0 => "●○○".into(),
            1 => "○●○".into(),
            _ => "○○●".into(),
        }
    } else {
        match ping_ms {
            Some(m) if m < 0 => "-1".into(),
            Some(m) => format!("{m} ms"),
            None => "-".into(),
        }
    };
    let ping_btn = button(
        column![
            bars,
            mono(
                ping_label,
                10.0,
                if is_pinging_sel { p.accent } else { ping_color },
            ),
        ]
        .spacing(s(4.0))
        .align_x(Alignment::Center),
    )
    .padding(Padding::from([s(2.0), s(4.0)]))
    .on_press(Message::PingSelected)
    .style(|_, _| button::Style {
        background: None,
        ..Default::default()
    });

    container(
        row![main_btn, ping_btn]
            .spacing(s(8.0))
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(11.0), s(13.0)]))
    .style(card_style(p, 12.0))
    .into()
}

fn stat_box<'a>(
    lang: LangChoice,
    p: Palette,
    header_icon: &'static [u8],
    title: &'static str,
    action: Element<'a, Message>,
    down: (String, &'static str),
    up: (String, &'static str),
) -> Element<'a, Message> {
    let tr = i18n::strings(lang);
    let rtl = i18n::is_rtl(lang);
    let header = if rtl {
        row![
            action,
            horizontal_space(),
            txt_for(lang, title, 11.0, Weight::Normal, p.muted),
            icons::icon(header_icon, 14.0, p.muted),
        ]
    } else {
        row![
            icons::icon(header_icon, 14.0, p.muted),
            txt_for(lang, title, 11.0, Weight::Normal, p.muted),
            horizontal_space(),
            action,
        ]
    }
    .spacing(s(6.0))
    .align_y(Alignment::Center);

    let down_val_row = row![
        mono(down.0, 12.5, p.text),
        mono(
            if down.1.is_empty() {
                String::new()
            } else {
                format!(" {}", down.1)
            },
            9.0,
            p.muted,
        ),
    ]
    .align_y(Alignment::End);

    let down_row = if rtl {
        row![
            down_val_row,
            horizontal_space(),
            txt_for(lang, tr.stat_download, 10.5, Weight::Normal, p.muted),
            icons::icon(icons::ARROW_DOWN, 12.0, p.accent),
        ]
    } else {
        row![
            icons::icon(icons::ARROW_DOWN, 12.0, p.accent),
            txt_for(lang, tr.stat_download, 10.5, Weight::Normal, p.muted),
            horizontal_space(),
            down_val_row,
        ]
    }
    .spacing(s(4.0))
    .align_y(Alignment::Center);

    let up_val_row = row![
        mono(up.0, 12.5, p.text),
        mono(
            if up.1.is_empty() {
                String::new()
            } else {
                format!(" {}", up.1)
            },
            9.0,
            p.muted,
        ),
    ]
    .align_y(Alignment::End);

    let up_row = if rtl {
        row![
            up_val_row,
            horizontal_space(),
            txt_for(lang, tr.stat_upload, 10.5, Weight::Normal, p.muted),
            icons::icon(icons::ARROW_UP, 12.0, p.blue),
        ]
    } else {
        row![
            icons::icon(icons::ARROW_UP, 12.0, p.blue),
            txt_for(lang, tr.stat_upload, 10.5, Weight::Normal, p.muted),
            horizontal_space(),
            up_val_row,
        ]
    }
    .spacing(s(4.0))
    .align_y(Alignment::Center);

    container(column![header, down_row, up_row].spacing(s(6.0)))
        .width(Length::Fill)
        .padding(Padding::from([s(2.0), s(4.0)]))
        .into()
}

fn signal_bar<'a>(height: f32, color: Color) -> Element<'a, Message> {
    container(horizontal_space())
        .width(Length::Fixed(s(3.0)))
        .height(Length::Fixed(s(height)))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                radius: s(2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

pub fn view_logs_modal<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let lang = app.lang;
    let tr = i18n::strings(lang);
    let copied = app.copied_key.as_deref() == Some("logs");
    let header = row![
        button(txt_for(lang, tr.logs_close, 11.0, Weight::Semibold, p.text))
            .padding(Padding::from([s(5.0), s(10.0)]))
            .on_press(Message::ToggleLogs(false))
            .style(ghost_btn_style(p, 8.0)),
        button(txt_for(lang, tr.logs_clear, 11.0, Weight::Semibold, p.red))
            .padding(Padding::from([s(5.0), s(10.0)]))
            .on_press(Message::ClearLogs)
            .style(ghost_btn_style(p, 8.0)),
        button(txt_for(
            lang,
            if copied { tr.logs_copied } else { tr.logs_copy },
            11.0,
            Weight::Semibold,
            if copied { p.chip_tx } else { p.text },
        ))
        .padding(Padding::from([s(5.0), s(10.0)]))
        .on_press(Message::CopyLogs)
        .style(ghost_btn_style(p, 8.0)),
        horizontal_space(),
        txt_for(lang, tr.logs_title, 14.0, Weight::Bold, p.text),
    ]
    .spacing(s(6.0))
    .align_y(Alignment::Center);

    let max_lines = if app.game_mode { 32 } else { 200 };
    let mut list = Column::new().spacing(s(6.0)).width(Length::Fill);
    if app.logs.is_empty() {
        list = list.push(
            container(txt_for(lang, tr.logs_empty, 12.0, Weight::Normal, p.muted))
                .width(Length::Fill)
                .padding(s(20.0))
                .align_x(Horizontal::Center),
        );
    } else {
        for entry in app.logs.iter().rev().take(max_lines) {
            let color = match entry.level {
                LogLevel::Info => p.accent,
                LogLevel::Warn => p.orange,
                LogLevel::Error => p.red,
                LogLevel::Debug => p.blue,
            };
            list = list.push(
                container(
                    row![
                        mono(format!("[{}]", entry.tag), 10.0, color),
                        txt_for(lang, &entry.text, 10.5, Weight::Normal, p.text),
                    ]
                    .spacing(s(8.0))
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(6.0), s(8.0)]))
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.panel2)),
                    border: Border {
                        color: p.border2,
                        width: 1.0,
                        radius: s(8.0).into(),
                    },
                    ..Default::default()
                }),
            );
        }
    }

    let card = container(
        column![
            header,
            divider(p.border2),
            scrollable(list)
                .direction(vscroll_dir())
                .style(scroll_style(p))
                .height(Length::Fill),
        ]
        .spacing(s(10.0)),
    )
    .width(Length::Fixed(s(416.0)))
    .height(Length::Fixed(s(500.0)))
    .padding(s(16.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(p.menu_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(14.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, 0.58),
            offset: Vector::new(0.0, s(12.0)),
            blur_radius: s(34.0),
        },
        ..Default::default()
    });

    let backdrop = iced::widget::mouse_area(
        container(horizontal_space())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(with_alpha(Color::BLACK, 0.56))),
                ..Default::default()
            }),
    )
    .on_press(Message::ToggleLogs(false));

    stack![
        backdrop,
        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

pub fn view_welcome_dialog<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let lang = app.lang;
    let (title, subtitle, start_label) = match lang {
        LangChoice::En => (
            "Welcome to BterNet",
            "Choose your preferred language to get started.",
            "Get Started",
        ),
        LangChoice::Fa => (
            "به BterNet خوش آمدید",
            "برای شروع، زبان مورد نظر خود را انتخاب کنید.",
            "شروع",
        ),
        LangChoice::Ru => (
            "Добро пожаловать в BterNet",
            "Выберите предпочитаемый язык для начала работы.",
            "Начать",
        ),
        LangChoice::Zh => (
            "欢迎使用 BterNet",
            "请选择您的首选语言以开始使用。",
            "开始使用",
        ),
    };

    let lang_btn = |choice: LangChoice| {
        let active = choice == lang;
        let tx_col = if active { p.on_accent } else { p.text };
        button(
            container(txt_for(choice, choice.label(), 12.5, Weight::Semibold, tx_col))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(10.0), s(12.0)]))
        .on_press(Message::SetLang(choice))
        .style(move |t, st| {
            if active {
                primary_btn_style(p, 10.0)(t, st)
            } else {
                ghost_btn_style(p, 10.0)(t, st)
            }
        })
    };

    let row1 = row![lang_btn(LangChoice::En), lang_btn(LangChoice::Fa)].spacing(s(8.0));
    let row2 = row![lang_btn(LangChoice::Ru), lang_btn(LangChoice::Zh)].spacing(s(8.0));

    let start_btn = button(
        container(txt_for(lang, start_label, 13.5, Weight::Bold, p.on_accent))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(12.0), s(16.0)]))
    .on_press(Message::CompleteWelcome)
    .style(primary_btn_style(p, 11.0));

    let card = container(
        column![
            container(
                iced::widget::image(app.logo.clone())
                    .width(Length::Fixed(s(52.0)))
                    .height(Length::Fixed(s(52.0)))
            )
            .width(Length::Fill)
            .align_x(Horizontal::Center),
            vertical_space().height(Length::Fixed(s(2.0))),
            container(txt_for(lang, title, 17.5, Weight::Bold, p.text))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            container(txt_for(lang, subtitle, 11.5, Weight::Normal, p.muted))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            vertical_space().height(Length::Fixed(s(6.0))),
            row1,
            row2,
            vertical_space().height(Length::Fixed(s(6.0))),
            start_btn,
        ]
        .spacing(s(8.0)),
    )
    .width(Length::Fixed(s(336.0)))
    .padding(s(22.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(p.menu_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(16.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, 0.62),
            offset: Vector::new(0.0, s(14.0)),
            blur_radius: s(36.0),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(with_alpha(Color::BLACK, 0.62))),
            ..Default::default()
        })
        .into()
}

pub fn view_close_dialog<'a>(lang: LangChoice, p: Palette) -> Element<'a, Message> {
    let tr = i18n::strings(lang);
    let rtl = i18n::is_rtl(lang);
    let align_x = if rtl { Alignment::End } else { Alignment::Start };
    let align_h = if rtl {
        Horizontal::Right
    } else {
        Horizontal::Left
    };

    let tray_btn = button(
        column![
            txt_for(lang, tr.close_to_tray, 13.0, Weight::Bold, p.on_accent),
            txt_for(lang, tr.close_to_tray_sub, 10.5, Weight::Normal, p.on_accent),
        ]
        .spacing(s(2.0))
        .align_x(align_x)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(11.0), s(14.0)]))
    .on_press(Message::HideToTray)
    .style(primary_btn_style(p, 11.0));

    let quit_btn = button(
        column![
            txt_for(lang, tr.close_quit, 13.0, Weight::Bold, p.red),
            txt_for(lang, tr.close_quit_sub, 10.5, Weight::Normal, p.muted),
        ]
        .spacing(s(2.0))
        .align_x(align_x)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(11.0), s(14.0)]))
    .on_press(Message::QuitApp)
    .style(ghost_btn_style(p, 11.0));

    let cancel_btn = button(
        container(txt_for(lang, tr.cancel, 12.0, Weight::Semibold, p.muted))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(9.0), s(12.0)]))
    .on_press(Message::CancelCloseDialog)
    .style(ghost_btn_style(p, 10.0));

    let card = container(
        column![
            container(txt_for(lang, tr.close_dialog_title, 16.0, Weight::Bold, p.text))
                .width(Length::Fill)
                .align_x(align_h),
            vertical_space().height(Length::Fixed(s(4.0))),
            tray_btn,
            quit_btn,
            cancel_btn,
        ]
        .spacing(s(10.0)),
    )
    .width(Length::Fixed(s(320.0)))
    .padding(s(18.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(p.menu_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(14.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, 0.55),
            offset: Vector::new(0.0, s(12.0)),
            blur_radius: s(32.0),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(with_alpha(Color::BLACK, 0.52))),
            ..Default::default()
        })
        .into()
}

pub fn view_server_picker<'a>(app: &'a App, p: Palette, width: f32) -> Element<'a, Message> {
    use iced::widget::canvas::{self, Canvas, Geometry, Path, Stroke};
    use iced::{Point, Rectangle, Renderer, Theme};

    struct RouteArc {
        blue: Color,
        accent: Color,
    }
    impl canvas::Program<Message> for RouteArc {
        type State = ();
        fn draw(
            &self,
            _state: &Self::State,
            renderer: &Renderer,
            _theme: &Theme,
            bounds: Rectangle,
            _cursor: iced::mouse::Cursor,
        ) -> Vec<Geometry> {
            let mut frame = canvas::Frame::new(renderer, bounds.size());
            let w = bounds.width;
            let h = bounds.height;
            let left = Point::new(w * 0.16, h * 0.54);
            let mid = Point::new(w * 0.50, h * 0.24);
            let right = Point::new(w * 0.84, h * 0.54);

            let left_curve = Path::new(|b| {
                b.move_to(left);
                b.bezier_curve_to(
                    Point::new(w * 0.30, h * 0.54),
                    Point::new(w * 0.36, h * 0.24),
                    mid,
                );
            });
            for (w_glow, a_glow) in [(13.0, 0.03), (9.0, 0.06), (6.0, 0.11), (3.8, 0.22)] {
                frame.stroke(
                    &left_curve,
                    Stroke::default()
                        .with_color(with_alpha(self.blue, a_glow))
                        .with_width(w_glow),
                );
            }
            frame.stroke(
                &left_curve,
                Stroke::default().with_color(self.blue).with_width(2.0),
            );

            let right_curve = Path::new(|b| {
                b.move_to(mid);
                b.bezier_curve_to(
                    Point::new(w * 0.64, h * 0.24),
                    Point::new(w * 0.70, h * 0.54),
                    right,
                );
            });
            for (w_glow, a_glow) in [(13.0, 0.03), (9.0, 0.06), (6.0, 0.11), (3.8, 0.22)] {
                frame.stroke(
                    &right_curve,
                    Stroke::default()
                        .with_color(with_alpha(self.accent, a_glow))
                        .with_width(w_glow),
                );
            }
            frame.stroke(
                &right_curve,
                Stroke::default().with_color(self.accent).with_width(2.0),
            );
            vec![frame.into_geometry()]
        }
    }

    let lang = app.lang;
    let tr = i18n::strings(lang);
    let selected = app.selected_config();

    // Header
    let header = row![
        button(
            container(icons::icon(icons::CLOSE, 11.0, p.muted))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .width(Length::Fixed(s(28.0)))
        .height(Length::Fixed(s(28.0)))
        .padding(0)
        .on_press(Message::ToggleServerPicker(false))
        .style(ghost_btn_style(p, 8.0)),
        horizontal_space(),
        txt_for(lang, tr.picker_title, 14.5, Weight::Bold, p.text),
        container(icons::icon(icons::DNS_LINES, 15.0, p.chip_tx))
            .width(Length::Fixed(s(30.0)))
            .height(Length::Fixed(s(30.0)))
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
            }),
    ]
    .spacing(s(8.0))
    .align_y(Alignment::Center);

    // Route illustration card
    let route_ping = selected
        .and_then(|c| c.ping_ms)
        .map(|m| if m < 0 { "-1".into() } else { format!("{m} ms") })
        .unwrap_or_else(|| "—".into());
    let route_name = selected
        .map(|c| c.display_name())
        .unwrap_or_else(|| tr.picker_no_server.into());
    let route_proto = selected.map(|c| c.proto_label.as_str()).unwrap_or("—");
    let route_cc = selected.map(|c| c.resolved_cc()).unwrap_or_default();

    let route_card = container(
        column![
            row![
                container(mono(route_ping, 10.0, p.chip_tx))
                    .padding(Padding::from([s(3.0), s(8.0)]))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(p.chip_bg)),
                        border: Border {
                            color: p.chip_bd,
                            width: 1.0,
                            radius: s(8.0).into(),
                        },
                        ..Default::default()
                    }),
                horizontal_space(),
                txt_for(lang, tr.picker_route, 10.5, Weight::Semibold, p.muted),
            ]
            .align_y(Alignment::Center),
            stack![
                Canvas::new(RouteArc {
                    blue: p.blue,
                    accent: p.accent,
                })
                .width(Length::Fill)
                .height(Length::Fixed(s(112.0))),
                row![
                    column![
                        vertical_space().height(Length::Fixed(s(40.0))),
                        container(icons::icon(icons::NAV_HOME, 16.0, p.blue))
                            .width(Length::Fixed(s(38.0)))
                            .height(Length::Fixed(s(38.0)))
                            .align_x(Horizontal::Center)
                            .align_y(Vertical::Center)
                            .style(move |_| {
                                let bg = Color {
                                    r: p.panel.r * 0.82 + p.blue.r * 0.18,
                                    g: p.panel.g * 0.82 + p.blue.g * 0.18,
                                    b: p.panel.b * 0.82 + p.blue.b * 0.18,
                                    a: 1.0,
                                };
                                container::Style {
                                    background: Some(Background::Color(bg)),
                                    border: Border {
                                        color: with_alpha(p.blue, 0.50),
                                        width: 1.2,
                                        radius: s(19.0).into(),
                                    },
                                    ..Default::default()
                                }
                            }),
                        txt_for(lang, tr.picker_your_device, 10.0, Weight::Semibold, p.text),
                    ]
                    .spacing(s(4.0))
                    .align_x(Alignment::Center)
                    .width(Length::Fill),
                    column![
                        vertical_space().height(Length::Fixed(s(6.0))),
                        container(icons::flag(&route_cc, 26.0, 18.0))
                            .width(Length::Fixed(s(42.0)))
                            .height(Length::Fixed(s(42.0)))
                            .align_x(Horizontal::Center)
                            .align_y(Vertical::Center)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(p.panel2)),
                                border: Border {
                                    color: p.accent,
                                    width: 1.5,
                                    radius: s(21.0).into(),
                                },
                                ..Default::default()
                            }),
                        txt_for(lang, truncate_chars(&route_name, 14), 10.5, Weight::Bold, p.text)
                            .wrapping(Wrapping::None),
                        mono(route_proto, 9.5, p.muted),
                    ]
                    .spacing(s(3.0))
                    .align_x(Alignment::Center)
                    .width(Length::Fill),
                    column![
                        vertical_space().height(Length::Fixed(s(40.0))),
                        container(icons::icon(icons::NAV_PROTOCOLS, 16.0, p.chip_tx))
                            .width(Length::Fixed(s(38.0)))
                            .height(Length::Fixed(s(38.0)))
                            .align_x(Horizontal::Center)
                            .align_y(Vertical::Center)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(p.chip_bg)),
                                border: Border {
                                    color: p.chip_bd,
                                    width: 1.0,
                                    radius: s(19.0).into(),
                                },
                                ..Default::default()
                            }),
                        txt_for(lang, tr.picker_destination, 10.0, Weight::Semibold, p.text),
                        mono("google.com", 9.0, p.muted),
                    ]
                    .spacing(s(3.0))
                    .align_x(Alignment::Center)
                    .width(Length::Fill),
                ]
                .align_y(Alignment::Start),
            ],
        ]
        .spacing(s(4.0)),
    )
    .width(Length::Fill)
    .padding(s(12.0))
    .style(card_style(p, 14.0));

    // Full-width Connect to Best Route + test-all button + speed button
    let best_row = row![
        button(
            container(icons::icon(icons::SPEED, 15.0, p.muted))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .width(Length::Fixed(s(36.0)))
        .height(Length::Fixed(s(38.0)))
        .padding(0)
        .on_press(Message::SelectTab(Tab::Speed))
        .style(ghost_btn_style(p, 10.0)),
        button(
            container(txt_for(
                lang,
                if app.testing_all { "…" } else { tr.picker_test_all },
                10.5,
                Weight::Semibold,
                p.chip_tx,
            ))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .width(Length::Fixed(s(68.0)))
        .height(Length::Fixed(s(38.0)))
        .padding(0)
        .on_press(Message::TestAllConfigs)
        .style(ghost_btn_style(p, 10.0)),
        button(
            container(
                row![
                    txt_for(
                        lang,
                        if app.testing_all {
                            tr.picker_finding_best
                        } else {
                            tr.picker_connect_best
                        },
                        12.0,
                        Weight::Bold,
                        p.on_accent,
                    ),
                    icons::icon(icons::BOLT, 14.0, p.on_accent),
                ]
                .spacing(s(5.0))
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(s(38.0)))
        .padding(0)
        .on_press(Message::ConnectBestRoute)
        .style(primary_btn_style(p, 10.0)),
    ]
    .spacing(s(6.0))
    .align_y(Alignment::Center);

    // Group filter chips (All / Manual / each Subscription)
    let mut group_chips = row![].spacing(s(5.0)).align_y(Alignment::Center);
    let push_chip = |label: String, target: Option<String>| {
        let active = app.picker_group == target;
        button(txt_for(
            lang,
            label,
            9.8,
            Weight::Semibold,
            if active { p.chip_tx } else { p.muted },
        ))
        .padding(Padding::from([s(4.0), s(8.0)]))
        .on_press(Message::SetPickerGroup(target))
        .style(move |_, _| button::Style {
            background: Some(Background::Color(if active { p.chip_bg } else { p.panel2 })),
            border: Border {
                color: if active { p.chip_bd } else { p.border2 },
                width: 1.0,
                radius: s(8.0).into(),
            },
            ..Default::default()
        })
    };
    group_chips = group_chips.push(push_chip(
        format!("{} ({})", tr.picker_all, app.configs.len()),
        None,
    ));
    let manual_cnt = app.configs.iter().filter(|c| c.sub_url.is_none()).count();
    if manual_cnt > 0 {
        group_chips = group_chips.push(push_chip(
            format!("{} ({manual_cnt})", tr.picker_manual),
            Some(String::new()),
        ));
    }
    for sub in &app.subscriptions {
        let cnt = app.configs.iter().filter(|c| c.sub_url.as_deref() == Some(sub.url.as_str())).count();
        group_chips = group_chips.push(push_chip(
            format!("{} ({cnt})", truncate_chars(&sub.title, 10)),
            Some(sub.url.clone()),
        ));
    }

    // Search + Configs heading
    let search_bar = row![
        button(
            container(icons::icon(icons::SEARCH, 15.0, p.muted))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .width(Length::Fixed(s(34.0)))
        .height(Length::Fixed(s(34.0)))
        .padding(0)
        .on_press(Message::ToggleServerSearch)
        .style(ghost_btn_style(p, 9.0)),
        if app.server_search_open {
            Element::from(
                iced::widget::text_input(&bidi_for(lang, tr.picker_search_placeholder), &app.server_search)
                    .font(crate::theme::ui_font(Weight::Normal))
                    .on_input(Message::ServerSearchChanged)
                    .size(s(11.5))
                    .padding(Padding::from([s(7.0), s(10.0)]))
                    .style(crate::theme::input_style(p)),
            )
        } else {
            Element::from(
                container(
                    row![
                        mono(format!("{}", app.configs.len()), 10.5, p.muted),
                        horizontal_space(),
                        txt_for(lang, tr.picker_server_list, 12.0, Weight::Bold, p.text),
                    ]
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(7.0), s(10.0)]))
                .style(crate::theme::card2_style(p, 9.0)),
            )
        },
    ]
    .spacing(s(8.0))
    .align_y(Alignment::Center);

    let q = app.server_search.trim().to_lowercase();
    let fastest_id = app
        .configs
        .iter()
        .filter_map(|c| c.ping_ms.filter(|&m| m >= 0).map(|m| (m, c.id.as_str())))
        .min_by_key(|(m, _)| *m)
        .map(|(_, id)| id);

    let mut list = Column::new().spacing(s(8.0)).width(Length::Fill);
    if app.configs.is_empty() {
        list = list.push(
            container(
                column![
                    txt_for(lang, tr.picker_empty_title, 13.0, Weight::Bold, p.text),
                    txt_for(
                        lang,
                        tr.picker_empty_desc,
                        11.0,
                        Weight::Normal,
                        p.muted,
                    ),
                    vertical_space().height(Length::Fixed(s(6.0))),
                    button(txt_for(lang, tr.picker_add_config, 11.5, Weight::Bold, p.on_accent))
                        .padding(Padding::from([s(8.0), s(16.0)]))
                        .on_press(Message::SelectTab(Tab::Configs))
                        .style(primary_btn_style(p, 9.0)),
                ]
                .spacing(s(6.0))
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(s(22.0))
            .align_x(Horizontal::Center)
            .style(card_style(p, 12.0)),
        );
    } else {
        let mut filtered: Vec<_> = app
            .configs
            .iter()
            .filter(|cfg| {
                if let Some(ref g) = app.picker_group {
                    if g.is_empty() {
                        if cfg.sub_url.is_some() {
                            return false;
                        }
                    } else if cfg.sub_url.as_deref() != Some(g.as_str()) {
                        return false;
                    }
                }
                if !q.is_empty()
                    && !cfg.name.to_lowercase().contains(&q)
                    && !cfg.addr.to_lowercase().contains(&q)
                {
                    return false;
                }
                true
            })
            .collect();
        if !app.testing_all {
            filtered.sort_by_key(|c| match c.ping_ms {
                Some(m) if m >= 0 => (0, m),
                None => (1, i32::MAX),
                Some(_) => (2, i32::MAX),
            });
        }

        for cfg in filtered {
            let active = app.selected_config_id.as_deref() == Some(cfg.id.as_str());
            let is_connected = active && app.power == PowerState::On;
            let is_fastest = fastest_id == Some(cfg.id.as_str());
            let is_pinging = app.pinging_ids.contains(&cfg.id);
            let summary = format!(
                "{} | {} | {}",
                cfg.proto_label,
                cfg.network.to_uppercase(),
                cfg.tls.to_uppercase()
            );

            let ping_text = if is_pinging {
                match app.ping_ticks % 3 {
                    0 => "●○○".into(),
                    1 => "○●○".into(),
                    _ => "○○●".into(),
                }
            } else {
                match cfg.ping_ms {
                    Some(m) if m < 0 => "-1".into(),
                    Some(m) => format!("{m} ms"),
                    None => "—".into(),
                }
            };
            let ping_text_color = if is_pinging || is_fastest || active {
                p.accent
            } else if cfg.ping_ms.is_some_and(|m| m < 0) {
                p.red
            } else {
                p.muted
            };

            let ping_btn = button(
                column![
                    mono(ping_text, 11.0, ping_text_color).wrapping(Wrapping::None),
                    if is_connected {
                        Element::from(txt_for(lang, tr.status_connected, 9.0, Weight::Bold, p.chip_tx))
                    } else if is_fastest {
                        Element::from(txt_for(lang, tr.picker_fastest, 9.0, Weight::Semibold, p.chip_tx))
                    } else {
                        Element::from(horizontal_space().height(0))
                    },
                ]
                .spacing(s(2.0))
                .align_x(Alignment::Start),
            )
            .padding(Padding::from([s(2.0), s(4.0)]))
            .on_press(Message::PingConfig(cfg.id.clone()))
            .style(|_, _| button::Style {
                background: None,
                ..Default::default()
            });

            let clean_name = cfg.display_name();
            let resolved_cc = cfg.resolved_cc();
            let row_btn = button(
                row![
                    ping_btn,
                    horizontal_space(),
                    column![
                        txt_for(
                            lang,
                            truncate_chars(&clean_name, 20),
                            12.0,
                            Weight::Bold,
                            if active { p.chip_tx } else { p.text },
                        )
                        .wrapping(Wrapping::None),
                        mono(truncate_chars(&summary, 24), 9.5, p.muted).wrapping(Wrapping::None),
                    ]
                    .spacing(s(2.0))
                    .align_x(Alignment::End),
                    container(icons::flag(&resolved_cc, 26.0, 18.0))
                        .width(Length::Fixed(s(30.0)))
                        .height(Length::Fixed(s(20.0)))
                        .align_x(Horizontal::Center)
                        .align_y(Vertical::Center),
                ]
                .spacing(s(10.0))
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(10.0), s(12.0)]))
            .on_press(Message::SelectConfig(cfg.id.clone()))
            .style(move |_, _| button::Style {
                background: Some(Background::Color(if active {
                    p.chip_bg
                } else {
                    p.panel
                })),
                border: Border {
                    color: if active { p.accent } else { p.border },
                    width: 1.0,
                    radius: s(11.0).into(),
                },
                ..Default::default()
            });
            list = list.push(row_btn);
        }
    }

    container(
        column![
            header,
            route_card,
            best_row,
            scrollable(group_chips)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(0).scroller_width(0),
                ))
                .width(Length::Fill),
            search_bar,
            scrollable(container(list).padding(Padding {
                top: 0.0,
                right: s(8.0),
                bottom: s(4.0),
                left: 0.0,
            }))
            .direction(vscroll_dir())
            .style(scroll_style(p))
            .height(Length::Fill),
        ]
        .spacing(s(8.0)),
    )
    .width(Length::Fixed(width))
    .height(Length::Fill)
    .padding(Padding::from([s(14.0), s(14.0)]))
    .into()
}

pub fn view_reset_dialog<'a>(lang: LangChoice, p: Palette) -> Element<'a, Message> {
    let tr = i18n::strings(lang);
    let confirm_btn = button(
        container(txt_for(lang, tr.reset_confirm, 12.5, Weight::Bold, p.red))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(10.0), s(14.0)]))
    .on_press(Message::ResetSettings)
    .style(move |_, _| button::Style {
        background: Some(Background::Color(with_alpha(p.red, 0.14))),
        border: Border {
            color: with_alpha(p.red, 0.35),
            width: 1.0,
            radius: s(10.0).into(),
        },
        ..Default::default()
    });

    let cancel_btn = button(
        container(txt_for(lang, tr.cancel, 12.0, Weight::Semibold, p.text))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(9.0), s(14.0)]))
    .on_press(Message::CancelResetSettings)
    .style(ghost_btn_style(p, 10.0));

    let dialog = container(
        column![
            txt_for(lang, tr.reset_dialog_title, 15.0, Weight::Bold, p.text),
            txt_for(
                lang,
                tr.reset_dialog_desc,
                11.0,
                Weight::Normal,
                p.muted,
            ),
            vertical_space().height(Length::Fixed(s(6.0))),
            confirm_btn,
            cancel_btn,
        ]
        .spacing(s(8.0))
        .align_x(Alignment::Center),
    )
    .width(Length::Fixed(s(300.0)))
    .padding(s(18.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(p.menu_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(14.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, 0.55),
            offset: Vector::new(0.0, s(12.0)),
            blur_radius: s(32.0),
        },
        ..Default::default()
    });

    container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(|_| container::Style {
            background: Some(Background::Color(with_alpha(Color::BLACK, 0.62))),
            ..Default::default()
        })
        .into()
}

/// Sleek, native-themed App Update Modal with confirmation, live download progress bar,
/// and automatic install + relaunch status.
pub fn view_update_dialog<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    use crate::net::updater;
    use crate::state::UpdateState;

    let lang = app.lang;
    let mut body = column![].spacing(s(10.0)).align_x(Alignment::Center).width(Length::Fill);

    let badge = container(icons::icon(icons::REFRESH, 20.0, p.accent))
        .width(Length::Fixed(s(42.0)))
        .height(Length::Fixed(s(42.0)))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.chip_bg)),
            border: Border {
                color: p.chip_bd,
                width: 1.0,
                radius: s(12.0).into(),
            },
            ..Default::default()
        });
    body = body.push(badge);

    match &app.update_state {
        UpdateState::Available(info) => {
            let size_label = info
                .asset
                .as_ref()
                .filter(|a| a.size > 0)
                .map(|a| format!(" ({:.1} MB)", a.size as f64 / (1024.0 * 1024.0)))
                .unwrap_or_default();

            body = body.push(txt_for(lang, "بروزرسانی جدید آماده است", 14.5, Weight::Bold, p.text));
            body = body.push(
                container(mono(
                    format!("v{}  →  v{}{}", updater::CURRENT_VERSION, info.version, size_label),
                    10.5,
                    p.accent,
                ))
                .padding(Padding::from([s(4.0), s(10.0)]))
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.chip_bg)),
                    border: Border {
                        color: p.chip_bd,
                        width: 1.0,
                        radius: s(99.0).into(),
                    },
                    ..Default::default()
                }),
            );

            if !info.notes.is_empty() {
                body = body.push(
                    container(txt_for(lang, info.notes.clone(), 10.0, Weight::Normal, p.muted))
                        .width(Length::Fill)
                        .padding(Padding::from([s(8.0), s(10.0)]))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(p.panel2)),
                            border: Border {
                                color: p.border2,
                                width: 1.0,
                                radius: s(9.0).into(),
                            },
                            ..Default::default()
                        }),
                );
            }

            body = body.push(txt_for(
                lang,
                "پس از دانلود، کلاینت بسته شده، نسخه جدید نصب و به‌صورت خودکار اجرا می‌شود.",
                9.8,
                Weight::Normal,
                p.muted,
            ));

            let mut actions = row![].spacing(s(8.0)).width(Length::Fill);
            actions = actions.push(
                button(
                    container(txt_for(lang, "بعداً", 11.0, Weight::Semibold, p.muted))
                        .width(Length::Fill)
                        .align_x(Horizontal::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(9.0), s(12.0)]))
                .on_press(Message::CloseUpdateModal)
                .style(ghost_btn_style(p, 10.0)),
            );
            if info.asset.is_some() {
                actions = actions.push(
                    button(
                        container(txt_for(lang, "شروع بروزرسانی", 11.5, Weight::Bold, p.on_accent))
                            .width(Length::Fill)
                            .align_x(Horizontal::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([s(9.0), s(12.0)]))
                    .on_press(Message::DownloadAndInstallUpdate)
                    .style(primary_btn_style(p, 10.0)),
                );
            }
            body = body.push(actions);
        }
        UpdateState::Downloading {
            info,
            downloaded,
            total,
        } => {
            let pct = if *total > 0 {
                ((*downloaded as f64 / *total as f64) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let fill_pct = (pct.round() as u16).clamp(2, 100);
            let rem_pct = 100u16.saturating_sub(fill_pct);

            body = body.push(txt_for(
                lang,
                format!("در حال دانلود نسخه v{}…", info.version),
                13.5,
                Weight::Bold,
                p.text,
            ));

            let dl_mb = *downloaded as f64 / (1024.0 * 1024.0);
            let stats_line = if *total > 0 {
                let tot_mb = *total as f64 / (1024.0 * 1024.0);
                format!("{pct:.0}%  ·  {dl_mb:.1} / {tot_mb:.1} MB")
            } else {
                format!("{dl_mb:.1} MB")
            };
            body = body.push(mono(stats_line, 10.5, p.accent));

            let progress_track = container(
                row![
                    container(horizontal_space())
                        .width(Length::FillPortion(fill_pct))
                        .height(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(Background::Color(p.accent)),
                            border: Border {
                                radius: s(99.0).into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    container(horizontal_space())
                        .width(Length::FillPortion(rem_pct.max(1)))
                        .height(Length::Fill),
                ]
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fixed(s(8.0)))
            .style(move |_| container::Style {
                background: Some(Background::Color(p.panel2)),
                border: Border {
                    color: p.border2,
                    width: 1.0,
                    radius: s(99.0).into(),
                },
                ..Default::default()
            });
            body = body.push(progress_track);

            body = body.push(txt_for(
                lang,
                "لطفاً تا پایان دانلود صبر کنید…",
                9.8,
                Weight::Normal,
                p.muted,
            ));
        }
        UpdateState::Applying => {
            body = body.push(txt_for(lang, "در حال نصب بروزرسانی…", 13.5, Weight::Bold, p.accent));
            body = body.push(txt_for(
                lang,
                "کلاینت بسته می‌شود و نسخه جدید به‌صورت خودکار اجرا خواهد شد.",
                10.2,
                Weight::Normal,
                p.muted,
            ));
        }
        UpdateState::Error(err) => {
            body = body.push(txt_for(lang, "خطا در بروزرسانی", 13.5, Weight::Bold, p.red));
            body = body.push(txt_for(lang, err.clone(), 10.0, Weight::Normal, p.muted));
            body = body.push(
                row![
                    button(
                        container(txt_for(lang, "بستن", 11.0, Weight::Semibold, p.muted))
                            .width(Length::Fill)
                            .align_x(Horizontal::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([s(8.5), s(12.0)]))
                    .on_press(Message::CloseUpdateModal)
                    .style(ghost_btn_style(p, 10.0)),
                    button(
                        container(txt_for(lang, "تلاش مجدد", 11.0, Weight::Bold, p.on_accent))
                            .width(Length::Fill)
                            .align_x(Horizontal::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([s(8.5), s(12.0)]))
                    .on_press(Message::CheckForUpdates)
                    .style(primary_btn_style(p, 10.0)),
                ]
                .spacing(s(8.0))
                .width(Length::Fill),
            );
        }
        _ => {
            body = body.push(txt_for(lang, "در حال بررسی نسخه جدید…", 12.5, Weight::Bold, p.text));
        }
    }

    let dialog = container(body)
        .width(Length::Fixed(s(348.0)))
        .padding(s(18.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.menu_bg)),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: s(14.0).into(),
            },
            shadow: Shadow {
                color: with_alpha(Color::BLACK, 0.55),
                offset: Vector::new(0.0, s(12.0)),
                blur_radius: s(32.0),
            },
            ..Default::default()
        });

    container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(|_| container::Style {
            background: Some(Background::Color(with_alpha(Color::BLACK, 0.62))),
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revealed_ip_keeps_ipv4_full_and_compacts_long_ipv6() {
        assert_eq!(format_revealed_ip("185.120.44.19"), "185.120.44.19");
        assert_eq!(format_revealed_ip("255.255.255.255"), "255.255.255.255");
        assert_eq!(format_revealed_ip("2606:4700::1111"), "2606:4700::1111");
        assert_eq!(
            format_revealed_ip("2a05:1a00:1e01:cc00:c4b2:b5eb:8008:770a"),
            "2a05:1a00:…:770a"
        );
    }

    #[test]
    fn masked_ip_handles_ipv4_and_ipv6() {
        assert_eq!(mask_ip("185.120.44.19"), "185.***.***.***");
        assert_eq!(
            mask_ip("2a05:1a00:1e01:cc00:c4b2:b5eb:8008:770a"),
            "2a05:****:****"
        );
    }
}
