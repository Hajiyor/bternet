//! VPN tab matching the exact screenshots: 2-tab header (`اتصال‌ها` + horizontal landscape `DNS`),
//! `+` dropdown (`افزودن از کلیپ‌بورد` / `افزودن ساب‌لینک` / `افزودن دستی`), collapsible `لیست سرورها`,
//! and Subscription cards with quota, expiry & blue refresh button.

use iced::alignment::{Horizontal, Vertical};
use iced::font::Weight;
use iced::widget::canvas::{self, Canvas, Geometry, Path, Stroke};
use iced::widget::text::Wrapping;
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, row, scrollable, stack, text_input,
    vertical_space, Column, Stack,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Rectangle, Renderer,
    Shadow, Theme, Vector,
};

use crate::engine::Protocol;
use crate::icons;
use crate::share_links::{StoredConfig, ALL_PROTOCOLS};
use crate::state::{
    format_bytes, App, DnsTunnelPreset, Message, PowerState, SubUpdateMenuTarget, SubUpdateMode,
    SubscriptionItem, Tab, VpnSubTab, DNS_PRESETS,
};
use crate::theme::{
    card2_style, card_style, divider, fa, ghost_btn_style, input_style, mono, primary_btn_style, s,
    scroll_style, txt, ui_font, vscroll_dir, with_alpha, Palette,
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

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let dns = app.vpn_tab == VpnSubTab::Dns;
    let scanner = app.vpn_tab == VpnSubTab::Scanner;
    let sni_spoof = app.vpn_tab == VpnSubTab::SniSpoof;
    let conns = app.vpn_tab == VpnSubTab::Connections;

    let seg = container(
        row![
            seg_item(p, "DNS", icons::DNS_LINES, dns, VpnSubTab::Dns),
            seg_item(p, "SNI Spoof", icons::SHIELD, sni_spoof, VpnSubTab::SniSpoof),
            seg_item(p, "اسکنر", icons::PING, scanner, VpnSubTab::Scanner),
            seg_item(
                p,
                "کانفیگ‌ها",
                icons::NAV_CONFIGS,
                conns,
                VpnSubTab::Connections,
            ),
        ]
        .spacing(s(4.0))
        .width(Length::Fill),
    )
    .width(Length::Fixed(s(470.0)))
    .padding(s(3.5))
    .style(card2_style(p, 11.0));

    let header: Element<'a, Message> = row![
        seg,
        horizontal_space(),
        txt("وی پی ان", 15.0, Weight::Bold, p.text).wrapping(Wrapping::None),
    ]
    .spacing(s(8.0))
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into();

    let body: Element<'a, Message> = if dns {
        view_dns_horizontal(app, p)
    } else if sni_spoof {
        view_sni_spoof_tab(app, p)
    } else if scanner {
        let sni_active = app.scanner_tab == crate::state::ScannerTab::Sni;
        let sub_tab_btn = |label: &'static str, active: bool, target: crate::state::ScannerTab| {
            button(
                container(txt(
                    label,
                    10.5,
                    if active { Weight::Bold } else { Weight::Semibold },
                    if active { p.accent } else { p.muted },
                ))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(6.5), s(8.0)]))
            .on_press(Message::SelectScannerTab(target))
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if active {
                        p.chip_bg
                    } else if hovered {
                        p.panel2
                    } else {
                        Color::TRANSPARENT
                    })),
                    border: Border {
                        color: if active { p.chip_bd } else { Color::TRANSPARENT },
                        width: 1.0,
                        radius: s(8.0).into(),
                    },
                    ..Default::default()
                }
            })
        };
        let switcher = container(
            row![
                sub_tab_btn("اسکنر ریزالور DNS", !sni_active, crate::state::ScannerTab::DnsResolver),
                sub_tab_btn("اسکنر SNI (کلودفلر)", sni_active, crate::state::ScannerTab::Sni),
            ]
            .spacing(s(4.0))
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .padding(s(3.0))
        .style(card2_style(p, 10.0));

        let inner: Element<'a, Message> = if sni_active {
            view_sni_scanner_card(app, p)
        } else {
            view_tunnel_resolver_card(app, p)
        };

        scrollable(
            container(column![switcher, inner].spacing(s(10.0)).width(Length::Fill)).padding(Padding {
                top: 0.0,
                right: s(10.0),
                bottom: s(8.0),
                left: 0.0,
            }),
        )
        .id(scrollable::Id::new("vpn_scanner_scroll"))
        .direction(vscroll_dir())
        .style(scroll_style(p))
        .height(Length::Fill)
        .into()
    } else {
        view_connections_horizontal(app, p)
    };

    let base = container(
        column![header, body]
            .spacing(s(12.0))
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(Padding::from([s(14.0), s(16.0)]));

    // Keep a stable Stack root so opening/closing the `+ افزودن` menu never
    // swaps the widget tree tag above `base` (which would reset scroll state).
    let mut root = Stack::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(base);

    if conns && app.show_add_menu {
        let backdrop = mouse_area(
            container(horizontal_space())
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::CloseAddMenu);

        let menu = container(
            column![
                add_menu_item(p, "از کلیپ‌بورد", icons::LOGS, p.muted, Message::ImportFromClipboard),
                add_menu_item(p, "افزودن ساب‌لینک", icons::REFRESH, p.blue, Message::OpenSubPaste),
                add_menu_item(p, "ورود از فایل", icons::NAV_CONFIGS, p.orange, Message::ImportFromFile),
                add_menu_item(p, "افزودن دستی", icons::PLUS, p.accent, Message::ToggleProtocolPicker),
            ]
            .spacing(s(2.0)),
        )
        .width(Length::Fixed(s(186.0)))
        .padding(s(6.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.menu_bg)),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: s(12.0).into(),
            },
            shadow: Shadow {
                color: crate::theme::with_alpha(Color::BLACK, 0.45),
                offset: Vector::new(0.0, s(8.0)),
                blur_radius: s(22.0),
            },
            ..Default::default()
        });

        let floating = container(menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Right)
            .align_y(Vertical::Top)
            .padding(Padding {
                top: s(94.0),
                right: s(18.0),
                bottom: 0.0,
                left: 0.0,
            });

        root = root.push(backdrop).push(floating);
    }

    // Scrollable Manual Protocol Picker Popup Modal
    if conns && app.show_protocol_picker {
        root = root.push(view_protocol_picker_modal(p));
    }

    // Subscription 3-Dots Floating Popup Menu (Copy, QR, Update, Edit, Delete)
    if conns {
        if let Some(sub_url) = &app.open_sub_menu_url {
            let sub_title = app
                .subscriptions
                .iter()
                .find(|s| &s.url == sub_url)
                .map(|s| s.title.clone())
                .unwrap_or_else(|| "اشتراک".into());
            root = root.push(view_sub_context_popup(p, sub_title, sub_url.clone()));
        }
    }

    // Subscription Update Right-Click Popup Menu (Direct vs Proxy)
    if conns {
        if let Some(target) = &app.open_sub_update_menu {
            root = root.push(view_sub_update_popup(p, target.clone()));
        }
    }

    // Subscription QR Code Modal
    if let Some((title, url, matrix)) = &app.qr_modal {
        root = root.push(view_qr_modal(p, title, url, matrix));
    }

    root.into()
}

fn seg_item<'a>(
    p: Palette,
    label: &'static str,
    icon_data: &'static [u8],
    active: bool,
    tab: VpnSubTab,
) -> Element<'a, Message> {
    let color = if active { p.accent } else { p.muted };
    button(
        container(
            row![
                txt(
                    label,
                    10.8,
                    if active { Weight::Bold } else { Weight::Semibold },
                    color,
                )
                .wrapping(Wrapping::None),
                icons::icon(icon_data, 13.0, color),
            ]
            .spacing(s(4.5))
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(5.5), s(5.0)]))
    .on_press(Message::SelectVpnTab(tab))
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered);
        button::Style {
            background: Some(Background::Color(if active {
                p.chip_bg
            } else if hovered {
                p.panel
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                color: if active {
                    p.chip_bd
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: s(8.0).into(),
            },
            ..Default::default()
        }
    })
    .into()
}

/// Expanded horizontal 2-column layout for Configs (`کانفیگ‌ها`) matching DNS landscape width:
/// left column shows the live Route visualization + `تست مسیر` / `اتصال به بهترین مسیر`,
/// right column shows the pinned action toolbar and wider scrollable configs/subscriptions list.
fn view_connections_horizontal<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let left_rail = view_route_panel(app, p);

    let toolbar: Element<'a, Message> = if app.manual_proto.is_some() {
        horizontal_space().height(0).into()
    } else {
        view_connections_toolbar(app, p)
    };

    let list_scroll = scrollable(
        container(view_connections_list(app, p)).padding(Padding {
            top: 0.0,
            right: s(10.0),
            bottom: s(8.0),
            left: 0.0,
        }),
    )
    .id(scrollable::Id::new("vpn_configs_scroll"))
    .direction(vscroll_dir())
    .style(scroll_style(p))
    .width(Length::Fill)
    .height(Length::Fill);

    let right_main = if app.manual_proto.is_some() {
        column![list_scroll]
            .width(Length::Fill)
            .height(Length::Fill)
    } else {
        column![toolbar, list_scroll]
            .spacing(s(10.0))
            .width(Length::Fill)
            .height(Length::Fill)
    };

    row![left_rail, right_main]
        .spacing(s(14.0))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Route visualization (`مسیر عبور`) & `تست مسیر` panel matching the Home route card style & animation.
fn view_route_panel<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    struct RouteArc {
        blue: Color,
        accent: Color,
        pulse_t: Option<f32>,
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

            let c1_l = Point::new(w * 0.30, h * 0.54);
            let c2_l = Point::new(w * 0.36, h * 0.24);
            let c1_r = Point::new(w * 0.64, h * 0.24);
            let c2_r = Point::new(w * 0.70, h * 0.54);

            let left_curve = Path::new(|b| {
                b.move_to(left);
                b.bezier_curve_to(c1_l, c2_l, mid);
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
                b.bezier_curve_to(c1_r, c2_r, right);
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

            if let Some(t_total) = self.pulse_t {
                let cubic = |p0: Point, p1: Point, p2: Point, p3: Point, t: f32| -> Point {
                    let u = 1.0 - t;
                    let uu = u * u;
                    let tt = t * t;
                    Point::new(
                        uu * u * p0.x + 3.0 * uu * t * p1.x + 3.0 * u * tt * p2.x + tt * t * p3.x,
                        uu * u * p0.y + 3.0 * uu * t * p1.y + 3.0 * u * tt * p2.y + tt * t * p3.y,
                    )
                };
                let (pt, color) = if t_total < 0.5 {
                    (cubic(left, c1_l, c2_l, mid, t_total * 2.0), self.blue)
                } else {
                    (
                        cubic(mid, c1_r, c2_r, right, (t_total - 0.5) * 2.0),
                        self.accent,
                    )
                };
                frame.fill(&Path::circle(pt, 7.5), with_alpha(color, 0.22));
                frame.fill(&Path::circle(pt, 3.8), color);
            }

            vec![frame.into_geometry()]
        }
    }

    let selected = app.selected_config();
    let route_ping = if app.testing_all {
        match app.ping_ticks % 3 {
            0 => "●○○".into(),
            1 => "○●○".into(),
            _ => "○○●".into(),
        }
    } else {
        selected
            .and_then(|c| c.ping_ms)
            .map(|m| if m < 0 { "-1".into() } else { format!("{m} ms") })
            .unwrap_or_else(|| "—".into())
    };
    let route_name = selected
        .map(|c| c.display_name())
        .unwrap_or_else(|| "سرور انتخاب‌نشده".into());
    let route_proto = selected.map(|c| c.proto_label.as_str()).unwrap_or("—");
    let route_cc = selected.map(|c| c.resolved_cc()).unwrap_or_default();

    let pulse_t = if app.testing_all || !app.pinging_ids.is_empty() {
        Some((app.ping_ticks % 12) as f32 / 12.0)
    } else if app.power == PowerState::Connecting {
        Some((app.connect_ticks % 12) as f32 / 12.0)
    } else {
        None
    };

    let route_card = container(
        column![
            row![
                container(mono(route_ping, 9.8, p.accent).wrapping(Wrapping::None))
                    .padding(Padding::from([s(2.5), s(8.0)]))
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
                txt("مسیر عبور", 10.5, Weight::Semibold, p.muted).wrapping(Wrapping::None),
            ]
            .align_y(Alignment::Center),
            stack![
                Canvas::new(RouteArc {
                    blue: p.blue,
                    accent: p.accent,
                    pulse_t,
                })
                .width(Length::Fill)
                .height(Length::Fixed(s(112.0))),
                row![
                    column![
                        vertical_space().height(Length::Fixed(s(40.0))),
                        container(icons::icon(icons::NAV_HOME, 15.0, p.blue))
                            .width(Length::Fixed(s(36.0)))
                            .height(Length::Fixed(s(36.0)))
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
                                        radius: s(18.0).into(),
                                    },
                                    ..Default::default()
                                }
                            }),
                        txt("دستگاه شما", 9.6, Weight::Semibold, p.text).wrapping(Wrapping::None),
                    ]
                    .spacing(s(4.0))
                    .align_x(Alignment::Center)
                    .width(Length::Fill),
                    column![
                        vertical_space().height(Length::Fixed(s(6.0))),
                        container(icons::flag(&route_cc, 24.0, 16.0))
                            .width(Length::Fixed(s(40.0)))
                            .height(Length::Fixed(s(40.0)))
                            .align_x(Horizontal::Center)
                            .align_y(Vertical::Center)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(p.panel2)),
                                border: Border {
                                    color: p.accent,
                                    width: 1.5,
                                    radius: s(20.0).into(),
                                },
                                ..Default::default()
                            }),
                        txt(truncate_chars(&route_name, 13), 10.0, Weight::Bold, p.text)
                            .wrapping(Wrapping::None),
                        mono(route_proto, 9.0, p.muted).wrapping(Wrapping::None),
                    ]
                    .spacing(s(3.0))
                    .align_x(Alignment::Center)
                    .width(Length::Fill),
                    column![
                        vertical_space().height(Length::Fixed(s(40.0))),
                        container(icons::icon(icons::NAV_PROTOCOLS, 15.0, p.accent))
                            .width(Length::Fixed(s(36.0)))
                            .height(Length::Fixed(s(36.0)))
                            .align_x(Horizontal::Center)
                            .align_y(Vertical::Center)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(p.chip_bg)),
                                border: Border {
                                    color: p.chip_bd,
                                    width: 1.0,
                                    radius: s(18.0).into(),
                                },
                                ..Default::default()
                            }),
                        txt("مقصد", 9.6, Weight::Semibold, p.text).wrapping(Wrapping::None),
                        mono("google.com", 8.6, p.muted).wrapping(Wrapping::None),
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

    let best_route_btn = button(
        container(
            row![
                txt(
                    if app.testing_all {
                        "در حال یافتن بهترین مسیر…"
                    } else {
                        "اتصال به بهترین مسیر"
                    },
                    11.2,
                    Weight::Bold,
                    p.on_accent,
                )
                .wrapping(Wrapping::None),
                icons::icon(icons::BOLT, 13.5, p.on_accent),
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
    .height(Length::Fixed(s(36.0)))
    .padding(0)
    .on_press(Message::ConnectBestRoute)
    .style(primary_btn_style(p, 10.0));

    let route_test_btn = button(
        container(if app.testing_all {
            let dots = match app.ping_ticks % 3 {
                0 => "●○○",
                1 => "○●○",
                _ => "○○●",
            };
            Element::from(
                row![
                    mono(format!("{}/{}", app.ping_done, app.ping_total), 9.5, p.accent)
                        .wrapping(Wrapping::None),
                    mono(dots, 8.8, p.accent).wrapping(Wrapping::None),
                    txt("تست مسیر", 10.5, Weight::Semibold, p.accent).wrapping(Wrapping::None),
                ]
                .spacing(s(5.0))
                .align_y(Alignment::Center),
            )
        } else {
            Element::from(
                row![
                    txt("تست مسیر", 10.8, Weight::Semibold, p.accent).wrapping(Wrapping::None),
                    icons::icon(icons::PING, 13.0, p.accent),
                ]
                .spacing(s(5.0))
                .align_y(Alignment::Center),
            )
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(s(34.0)))
    .padding(0)
    .on_press(Message::TestAllConfigs)
    .style(ghost_btn_style(p, 10.0));

    let speed_btn = button(
        container(icons::icon(icons::SPEED, 14.5, p.muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(s(34.0)))
    .height(Length::Fixed(s(34.0)))
    .padding(0)
    .on_press(Message::SelectTab(Tab::Speed))
    .style(ghost_btn_style(p, 10.0));

    let secondary_row = row![speed_btn, route_test_btn]
        .spacing(s(6.0))
        .align_y(Alignment::Center)
        .width(Length::Fill);

    column![route_card, best_route_btn, secondary_row]
        .spacing(s(8.0))
        .width(Length::Fixed(s(264.0)))
        .into()
}

fn view_connections_toolbar<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let btn_h = Length::Fixed(s(30.0));

    // Compact, balanced [+ افزودن] button matching the exact height of sibling toolbar actions
    let add_btn = button(
        container(
            row![
                txt("افزودن", 10.2, Weight::Bold, p.on_accent).wrapping(Wrapping::None),
                icons::icon(icons::PLUS, 12.0, p.on_accent),
            ]
            .spacing(s(4.5))
            .align_y(Alignment::Center),
        )
        .height(Length::Fill)
        .align_y(Vertical::Center),
    )
    .height(btn_h)
    .padding(Padding::from([0.0, s(10.0)]))
    .on_press(Message::ToggleAddMenu)
    .style(primary_btn_style(p, 8.0));

    let mut left_actions = row![].spacing(s(6.0)).align_y(Alignment::Center);
    if !app.configs.is_empty() {
        let ping_all_btn = button(
            container(if app.testing_all {
                let dots = match app.ping_ticks % 3 {
                    0 => "●○○",
                    1 => "○●○",
                    _ => "○○●",
                };
                Element::from(
                    row![
                        mono(format!("{}/{}", app.ping_done, app.ping_total), 9.3, p.accent)
                            .wrapping(Wrapping::None),
                        mono(dots, 8.5, p.accent).wrapping(Wrapping::None),
                    ]
                    .spacing(s(4.0))
                    .align_y(Alignment::Center),
                )
            } else {
                Element::from(
                    row![
                        txt("پینگ همه", 10.2, Weight::Semibold, p.text).wrapping(Wrapping::None),
                        icons::icon(icons::PING, 12.5, p.accent),
                    ]
                    .spacing(s(4.5))
                    .align_y(Alignment::Center),
                )
            })
            .height(Length::Fill)
            .align_y(Vertical::Center),
        )
        .height(btn_h)
        .padding(Padding::from([0.0, s(10.0)]))
        .on_press(Message::TestAllConfigs)
        .style(ghost_btn_style(p, 8.0));
        left_actions = left_actions.push(ping_all_btn);
    }
    if !app.subscriptions.is_empty() {
        let refresh_all_btn = mouse_area(
            button(
                container(icons::icon(icons::REFRESH, 13.0, p.blue))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .width(btn_h)
            .height(btn_h)
            .padding(0)
            .on_press(Message::RefreshAllSubscriptions)
            .style(ghost_btn_style(p, 8.0)),
        )
        .on_right_press(Message::OpenSubUpdateMenu(Some(SubUpdateMenuTarget::All)));
        left_actions = left_actions.push(refresh_all_btn);
    }

    row![left_actions, horizontal_space(), add_btn]
        .spacing(s(8.0))
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
}

fn view_connections_list<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    if let Some((proto, label)) = app.manual_proto {
        return view_manual_editor(app, p, proto, label);
    }

    let mut col = Column::new().spacing(s(10.0)).width(Length::Fill);

    // Multi-select action bar (when Ctrl+A is active)
    if !app.selected_config_ids.is_empty() {
        let sel_count = app.selected_config_ids.len();
        let multi_bar = container(
            row![
                button(txt("لغو", 10.0, Weight::Semibold, p.muted))
                    .padding(Padding::from([s(4.5), s(9.0)]))
                    .on_press(Message::ClearMultiSelect)
                    .style(ghost_btn_style(p, 7.0)),
                button(
                    row![
                        txt("حذف", 10.0, Weight::Semibold, p.red),
                        icons::icon(icons::TRASH, 12.0, p.red),
                    ]
                    .spacing(s(4.0))
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([s(4.5), s(9.0)]))
                .on_press(Message::ShortcutDeleteSelectedConfigs)
                .style(ghost_btn_style(p, 7.0)),
                button(
                    row![
                        txt("پینگ", 10.0, Weight::Semibold, p.accent),
                        icons::icon(icons::PING, 12.0, p.accent),
                    ]
                    .spacing(s(4.0))
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([s(4.5), s(9.0)]))
                .on_press(Message::ShortcutPingConfigs)
                .style(ghost_btn_style(p, 7.0)),
                button(
                    row![
                        txt("کپی", 10.0, Weight::Semibold, p.blue),
                        icons::icon(icons::COPY, 12.0, p.blue),
                    ]
                    .spacing(s(4.0))
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([s(4.5), s(9.0)]))
                .on_press(Message::ShortcutCopyConfigs)
                .style(ghost_btn_style(p, 7.0)),
                horizontal_space(),
                txt(format!("{sel_count} مورد انتخاب شده"), 10.8, Weight::Bold, p.accent),
            ]
            .spacing(s(5.0))
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(7.0), s(10.0)]))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.chip_bg)),
            border: Border {
                color: p.chip_bd,
                width: 1.0,
                radius: s(10.0).into(),
            },
            ..Default::default()
        });
        col = col.push(multi_bar);
    }

    // Paste / Sub-link box when requested
    if app.show_add_panel {
        let paste_box = container(
            column![
                container(txt("لینک کانفیگ یا اشتراک را وارد کنید", 11.0, Weight::Semibold, p.muted))
                    .width(Length::Fill)
                    .align_x(Horizontal::Right),
                row![
                    button(txt(
                        if app.import_busy { "دریافت…" } else { "افزودن" },
                        11.0,
                        Weight::Bold,
                        p.on_accent,
                    ))
                    .padding(Padding::from([s(7.5), s(13.0)]))
                    .on_press(Message::ImportPaste)
                    .style(primary_btn_style(p, 9.0)),
                    text_input(&fa("https:// یا vless:// یا dnst://…"), &app.paste_input)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::PasteInputChanged)
                        .on_submit(Message::ImportPaste)
                        .size(s(11.0))
                        .padding(Padding::from([s(7.5), s(10.0)]))
                        .style(input_style(p)),
                ]
                .spacing(s(8.0))
                .align_y(Alignment::Center),
            ]
            .spacing(s(8.0)),
        )
        .width(Length::Fill)
        .padding(s(12.0))
        .style(card_style(p, 12.0));
        col = col.push(paste_box);
    }

    // Empty state
    let manual: Vec<&StoredConfig> = app.configs.iter().filter(|c| c.sub_url.is_none()).collect();
    if manual.is_empty() && app.subscriptions.is_empty() && !app.show_add_panel {
        col = col.push(
            container(
                column![
                    container(icons::icon(icons::NAV_CONFIGS, 26.0, p.accent))
                        .padding(s(10.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(p.chip_bg)),
                            border: Border {
                                color: p.chip_bd,
                                width: 1.0,
                                radius: s(12.0).into(),
                            },
                            ..Default::default()
                        }),
                    txt("هنوز کانفیگی اضافه نشده است", 12.5, Weight::Bold, p.text),
                    txt("لینک اشتراک یا کانفیگ را از کلیپ‌بورد وارد کنید.", 10.5, Weight::Normal, p.muted),
                    row![
                        button(txt("افزودن از کلیپ‌بورد", 11.0, Weight::Bold, p.on_accent))
                            .padding(Padding::from([s(8.0), s(14.0)]))
                            .on_press(Message::ImportFromClipboard)
                            .style(primary_btn_style(p, 9.0)),
                        button(txt("افزودن ساب‌لینک", 11.0, Weight::Semibold, p.text))
                            .padding(Padding::from([s(8.0), s(14.0)]))
                            .on_press(Message::OpenSubPaste)
                            .style(ghost_btn_style(p, 9.0)),
                    ]
                    .spacing(s(8.0)),
                ]
                .spacing(s(10.0))
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(26.0), s(18.0)]))
            .align_x(Horizontal::Center)
            .style(card_style(p, 13.0)),
        );
    }

    // 1) Manual configs — single clean card with flat hairline-separated rows (zero box-in-box)
    if !manual.is_empty() {
        let count_pill = container(txt(format!("{}", manual.len()), 9.5, Weight::Bold, p.accent))
            .padding(Padding::from([s(1.5), s(7.0)]))
            .style(move |_| container::Style {
                background: Some(Background::Color(p.chip_bg)),
                border: Border {
                    color: p.chip_bd,
                    width: 1.0,
                    radius: s(99.0).into(),
                },
                ..Default::default()
            });

        let group_header = row![
            icon_action_btn(p, icons::TRASH, 13.5, p.red, Message::RemoveManualConfigs),
            icon_action_btn(p, icons::PING, 14.0, p.accent, Message::TestGroupConfigs(None)),
            button(
                row![
                    horizontal_space(),
                    count_pill,
                    txt("کانفیگ‌های دستی", 12.5, Weight::Bold, p.text),
                    icons::icon(
                        if app.manual_collapsed {
                            icons::CHEVRON_LEFT
                        } else {
                            icons::CHEVRON_DOWN
                        },
                        14.0,
                        p.muted,
                    ),
                ]
                .spacing(s(7.0))
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(4.0), s(2.0)]))
            .on_press(Message::ToggleManualGroup)
            .style(|_, _| button::Style {
                background: None,
                ..Default::default()
            }),
        ]
        .spacing(s(4.0))
        .align_y(Alignment::Center);

        let mut group_col = column![
            container(group_header).padding(Padding::from([s(10.0), s(12.0)])),
        ]
        .width(Length::Fill);

        if !app.manual_collapsed {
            group_col = group_col.push(divider(p.border2));
            for (idx, cfg) in manual.iter().enumerate() {
                if idx > 0 {
                    group_col = group_col.push(divider(crate::theme::with_alpha(p.border2, 0.55)));
                }
                group_col = group_col.push(view_config_row(app, p, cfg));
            }
        }

        col = col.push(
            container(group_col)
                .width(Length::Fill)
                .style(card_style(p, 13.0)),
        );
    }

    // 2) Subscription cards — clean single-surface containers with hairline-separated flat rows
    for sub in &app.subscriptions {
        let sub_cfgs: Vec<&StoredConfig> = app
            .configs
            .iter()
            .filter(|c| c.sub_url.as_deref() == Some(sub.url.as_str()))
            .collect();
        col = col.push(view_subscription_card(app, p, sub, &sub_cfgs));
    }

    col.into()
}

fn icon_action_btn<'a>(
    p: Palette,
    icon_data: &'static [u8],
    size: f32,
    color: Color,
    msg: Message,
) -> Element<'a, Message> {
    button(
        container(icons::icon(icon_data, size, color))
            .width(Length::Fixed(s(26.0)))
            .height(Length::Fixed(s(26.0)))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .on_press(msg)
    .style(move |_, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(Background::Color(p.panel2)),
            _ => None,
        },
        border: Border {
            radius: s(7.0).into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

fn add_menu_item<'a>(
    p: Palette,
    label: &'static str,
    icon_data: &'static [u8],
    icon_color: Color,
    msg: Message,
) -> Element<'a, Message> {
    button(
        row![
            horizontal_space(),
            txt(label, 11.5, Weight::Semibold, p.text),
            icons::icon(icon_data, 15.0, icon_color),
        ]
        .spacing(s(10.0))
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(8.5), s(10.0)]))
    .on_press(msg)
    .style(move |_, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(Background::Color(p.panel)),
            _ => None,
        },
        border: Border {
            radius: s(8.0).into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

/// Flat, borderless config row designed to sit cleanly inside a group card without box-in-box nesting.
fn view_config_row<'a>(app: &'a App, p: Palette, cfg: &'a StoredConfig) -> Element<'a, Message> {
    let selected = app.selected_config_id.as_deref() == Some(cfg.id.as_str())
        || app.selected_config_ids.contains(&cfg.id);
    let is_connected =
        app.selected_config_id.as_deref() == Some(cfg.id.as_str()) && app.power == PowerState::On;
    let summary = format!(
        "{} · {} · {}",
        cfg.proto_label,
        cfg.network.to_uppercase(),
        cfg.tls.to_uppercase()
    );
    let clean_name = cfg.display_name();
    let resolved_cc = cfg.resolved_cc();
    let max_chars = if is_connected { 26 } else { 32 };

    let mut name_row = row![].spacing(s(6.0)).align_y(Alignment::Center);
    if is_connected {
        name_row = name_row.push(
            container(txt("متصل", 8.8, Weight::Bold, p.accent).wrapping(Wrapping::None))
                .padding(Padding::from([s(1.0), s(6.0)]))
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
    }
    name_row = name_row.push(
        txt(
            truncate_chars(&clean_name, max_chars),
            11.8,
            if selected { Weight::Bold } else { Weight::Semibold },
            if selected { p.accent } else { p.text },
        )
        .wrapping(Wrapping::None),
    );

    let detail_btn = button(
        container(icons::icon(icons::CHEVRON_LEFT, 14.0, p.muted))
            .width(Length::Fixed(s(22.0)))
            .height(Length::Fixed(s(24.0)))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .on_press(Message::EditConfig(cfg.id.clone()))
    .style(move |_, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(Background::Color(p.panel2)),
            _ => None,
        },
        border: Border {
            radius: s(6.0).into(),
            ..Default::default()
        },
        ..Default::default()
    });

    let is_pinging = app.pinging_ids.contains(&cfg.id);
    let ping_btn = button(if is_pinging {
        let dots = match app.ping_ticks % 3 {
            0 => "●○○",
            1 => "○●○",
            _ => "○○●",
        };
        Element::from(mono(dots, 9.0, p.accent).wrapping(Wrapping::None))
    } else if let Some(m) = cfg.ping_ms {
        if m < 0 {
            Element::from(mono("×", 10.5, p.red).wrapping(Wrapping::None))
        } else {
            let ping_color = if m <= 220 {
                p.accent
            } else if m <= 420 {
                p.orange
            } else {
                p.red
            };
            Element::from(
                container(mono(format!("{m}ms"), 9.3, ping_color).wrapping(Wrapping::None))
                    .padding(Padding::from([s(1.5), s(6.0)]))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(crate::theme::with_alpha(
                            ping_color, 0.11,
                        ))),
                        border: Border {
                            radius: s(6.0).into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            )
        }
    } else {
        Element::from(icons::icon(icons::PING, 13.5, p.muted))
    })
    .padding(Padding::from([s(2.0), s(4.0)]))
    .on_press(Message::PingConfig(cfg.id.clone()))
    .style(|_, _| button::Style {
        background: None,
        ..Default::default()
    });

    let flag_box = container(icons::flag(&resolved_cc, 22.0, 15.0))
        .width(Length::Fixed(s(24.0)))
        .height(Length::Fixed(s(18.0)))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    let accent_bar = container(horizontal_space())
        .width(Length::Fixed(s(3.0)))
        .height(Length::Fixed(s(24.0)))
        .style(move |_| container::Style {
            background: Some(Background::Color(if selected {
                p.accent
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                radius: s(2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        });

    button(
        row![
            detail_btn,
            ping_btn,
            column![
                name_row,
                mono(truncate_chars(&summary, 36), 9.2, p.muted).wrapping(Wrapping::None)
            ]
            .spacing(s(2.5))
            .align_x(Alignment::End)
            .width(Length::Fill),
            flag_box,
            accent_bar,
        ]
        .spacing(s(7.0))
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(9.0), s(10.0)]))
    .on_press(Message::SelectConfig(cfg.id.clone()))
    .style(move |_, status| button::Style {
        background: Some(Background::Color(if selected {
            crate::theme::with_alpha(p.accent, 0.08)
        } else {
            match status {
                button::Status::Hovered => p.panel2,
                _ => Color::TRANSPARENT,
            }
        })),
        border: Border::default(),
        ..Default::default()
    })
    .into()
}

fn view_subscription_card<'a>(
    app: &'a App,
    p: Palette,
    sub: &'a SubscriptionItem,
    cfgs: &[&'a StoredConfig],
) -> Element<'a, Message> {
    let used = sub.upload.unwrap_or(0) + sub.download.unwrap_or(0);
    let (quota_str, quota_ratio) = match sub.total {
        Some(total) if total > 0 => {
            let (uv, uu) = format_bytes(used);
            let (tv, tu) = format_bytes(total);
            let ratio = (used as f32 / total as f32).clamp(0.0, 1.0);
            (format!("{uv} {uu} / {tv} {tu}"), Some(ratio))
        }
        _ => {
            let (uv, uu) = format_bytes(used);
            (format!("{uv} {uu}"), None)
        }
    };
    let exp_str = match sub.expire {
        Some(ts) if ts > 0 => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let days = (ts - now) / 86_400;
            if days <= 0 {
                "منقضی شده".into()
            } else {
                format!("{days} روز مانده")
            }
        }
        _ => "بدون انقضا".into(),
    };

    let menu_open = app.open_sub_menu_url.as_deref() == Some(sub.url.as_str());

    let more_btn = button(
        container(icons::icon(
            icons::MORE_VERT,
            14.5,
            if menu_open { p.accent } else { p.muted },
        ))
        .width(Length::Fixed(s(26.0)))
        .height(Length::Fixed(s(26.0)))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .padding(0)
    .on_press(Message::ToggleSubMenu(if menu_open {
        None
    } else {
        Some(sub.url.clone())
    }))
    .style(move |_, status| button::Style {
        background: if menu_open {
            Some(Background::Color(p.chip_bg))
        } else {
            match status {
                button::Status::Hovered => Some(Background::Color(p.panel2)),
                _ => None,
            }
        },
        border: Border {
            radius: s(7.0).into(),
            ..Default::default()
        },
        ..Default::default()
    });

    let ping_sub_btn = icon_action_btn(
        p,
        icons::PING,
        14.0,
        p.accent,
        Message::TestGroupConfigs(Some(sub.url.clone())),
    );
    let refresh_btn: Element<'a, Message> = mouse_area(icon_action_btn(
        p,
        icons::REFRESH,
        14.0,
        p.blue,
        Message::RefreshSubscription(sub.url.clone()),
    ))
    .on_right_press(Message::OpenSubUpdateMenu(Some(
        SubUpdateMenuTarget::Single(sub.url.clone()),
    )))
    .into();

    let count_pill = container(txt(format!("{} کانفیگ", cfgs.len()), 9.2, Weight::Bold, p.accent))
        .padding(Padding::from([s(1.5), s(7.0)]))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.chip_bg)),
            border: Border {
                color: p.chip_bd,
                width: 1.0,
                radius: s(99.0).into(),
            },
            ..Default::default()
        });

    let mut header_col = column![
        row![
            more_btn,
            ping_sub_btn,
            refresh_btn,
            horizontal_space(),
            txt(truncate_chars(&sub.title, 28), 12.8, Weight::Bold, p.text)
                .wrapping(Wrapping::None),
            icons::icon(
                if sub.collapsed {
                    icons::CHEVRON_LEFT
                } else {
                    icons::CHEVRON_DOWN
                },
                14.0,
                p.muted,
            ),
        ]
        .spacing(s(4.0))
        .align_y(Alignment::Center),
        row![
            txt(exp_str, 9.8, Weight::Normal, p.muted),
            horizontal_space(),
            txt(quota_str, 9.8, Weight::Normal, p.muted),
            count_pill,
        ]
        .spacing(s(6.0))
        .align_y(Alignment::Center),
    ]
    .spacing(s(6.0));

    if let Some(ratio) = quota_ratio {
        let bar_color = if ratio > 0.85 {
            p.red
        } else if ratio > 0.65 {
            p.orange
        } else {
            p.accent
        };
        let fill_pct = (ratio * 100.0).round().clamp(2.0, 100.0) as u16;
        let rem_pct = 100u16.saturating_sub(fill_pct);
        let track = container(
            row![
                container(horizontal_space())
                    .width(Length::FillPortion(rem_pct.max(1)))
                    .height(Length::Fill),
                container(horizontal_space())
                    .width(Length::FillPortion(fill_pct))
                    .height(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bar_color)),
                        border: Border {
                            radius: s(99.0).into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(s(3.5)))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.panel2)),
            border: Border {
                radius: s(99.0).into(),
                ..Default::default()
            },
            ..Default::default()
        });
        header_col = header_col.push(track);
    }

    let header_btn = button(header_col)
        .width(Length::Fill)
        .padding(Padding::from([s(11.0), s(12.0)]))
        .on_press(Message::ToggleSubGroup(sub.url.clone()))
        .style(|_, _| button::Style {
            background: None,
            ..Default::default()
        });

    let mut card_col = column![header_btn].width(Length::Fill);

    if app.editing_sub_url.as_deref() == Some(sub.url.as_str()) {
        card_col = card_col.push(divider(p.border2)).push(
            container(
                column![
                    container(txt("نام اشتراک", 10.0, Weight::Semibold, p.muted))
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                    text_input(&fa("نام اشتراک"), &app.editing_sub_title)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::EditSubTitleChanged)
                        .size(s(11.0))
                        .padding(Padding::from([s(6.5), s(9.0)]))
                        .style(input_style(p)),
                    container(txt("لینک اشتراک", 10.0, Weight::Semibold, p.muted))
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                    text_input("https://...", &app.editing_sub_draft)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::EditSubDraftChanged)
                        .on_submit(Message::SaveSubUrl)
                        .size(s(11.0))
                        .padding(Padding::from([s(6.5), s(9.0)]))
                        .style(input_style(p)),
                    container(txt("زمان آپدیت خودکار (ساعت)", 10.0, Weight::Semibold, p.muted))
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                    text_input("6", &app.editing_sub_hours)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::EditSubHoursChanged)
                        .size(s(11.0))
                        .padding(Padding::from([s(6.5), s(9.0)]))
                        .style(input_style(p)),
                    row![
                        button(txt("انصراف", 10.5, Weight::Semibold, p.muted))
                            .padding(Padding::from([s(6.5), s(10.0)]))
                            .on_press(Message::CancelEditSubUrl)
                            .style(ghost_btn_style(p, 8.0)),
                        button(txt("ذخیره تغییرات", 10.5, Weight::Bold, p.on_accent))
                            .width(Length::Fill)
                            .padding(Padding::from([s(6.5), s(10.0)]))
                            .on_press(Message::SaveSubUrl)
                            .style(primary_btn_style(p, 8.0)),
                    ]
                    .spacing(s(6.0))
                    .align_y(Alignment::Center),
                ]
                .spacing(s(6.0)),
            )
            .padding(Padding::from([s(10.0), s(12.0)])),
        );
    }

    if !sub.collapsed && !cfgs.is_empty() {
        card_col = card_col.push(divider(p.border2));
        for (idx, cfg) in cfgs.iter().enumerate() {
            if idx > 0 {
                card_col = card_col.push(divider(crate::theme::with_alpha(p.border2, 0.55)));
            }
            card_col = card_col.push(view_config_row(app, p, cfg));
        }
    }

    container(card_col)
        .width(Length::Fill)
        .style(card_style(p, 13.0))
        .into()
}

/// Centered scrollable popup modal for picking one of the 20 protocols for manual creation.
fn view_protocol_picker_modal<'a>(p: Palette) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(horizontal_space())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(with_alpha(Color::BLACK, 0.56))),
                ..Default::default()
            }),
    )
    .on_press(Message::CloseProtocolPicker);

    let close_btn = button(
        container(icons::icon(icons::CLOSE, 11.5, p.muted))
            .width(Length::Fixed(s(26.0)))
            .height(Length::Fixed(s(26.0)))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .on_press(Message::CloseProtocolPicker)
    .style(ghost_btn_style(p, 8.0));

    let header = row![
        close_btn,
        horizontal_space(),
        column![
            txt("انتخاب پروتکل (افزودن دستی)", 13.0, Weight::Bold, p.text),
            txt("پروتکل مورد نظر را انتخاب کنید", 9.8, Weight::Normal, p.muted),
        ]
        .align_x(Alignment::End)
        .spacing(s(1.5)),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let mut grid = Column::new().spacing(s(6.0)).width(Length::Fill);
    for chunk in ALL_PROTOCOLS.chunks(2) {
        let mut r = row![].spacing(s(6.0)).width(Length::Fill);
        for &(proto, name, desc) in chunk {
            r = r.push(
                button(
                    column![
                        txt(name, 11.2, Weight::Bold, p.text),
                        txt(desc, 9.3, Weight::Normal, p.muted),
                    ]
                    .spacing(s(2.0))
                    .align_x(Alignment::End)
                    .width(Length::Fill),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(8.5), s(10.0)]))
                .on_press(Message::PickManualProtocol(proto, name))
                .style(ghost_btn_style(p, 10.0)),
            );
        }
        grid = grid.push(r);
    }

    let list_scroll = scrollable(container(grid).padding(Padding {
        top: s(2.0),
        right: s(8.0),
        bottom: s(2.0),
        left: 0.0,
    }))
    .direction(vscroll_dir())
    .style(scroll_style(p))
    .width(Length::Fill)
    .height(Length::Fixed(s(360.0)));

    let modal_card = container(
        column![header, divider(p.border2), list_scroll]
            .spacing(s(10.0))
            .width(Length::Fill),
    )
    .width(Length::Fixed(s(440.0)))
    .padding(s(14.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(p.menu_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(14.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, 0.55),
            offset: Vector::new(0.0, s(10.0)),
            blur_radius: s(28.0),
        },
        ..Default::default()
    });

    let centered = container(modal_card)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    Stack::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(backdrop)
        .push(centered)
        .into()
}

/// Floating popup menu for Subscription 3-dots button (Copy Link, QR Code, Update, Edit, Delete).
fn view_sub_context_popup<'a>(p: Palette, title: String, url: String) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(horizontal_space())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(with_alpha(Color::BLACK, 0.42))),
                ..Default::default()
            }),
    )
    .on_press(Message::ToggleSubMenu(None));

    let close_btn = button(
        container(icons::icon(icons::CLOSE, 10.5, p.muted))
            .width(Length::Fixed(s(22.0)))
            .height(Length::Fixed(s(22.0)))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .on_press(Message::ToggleSubMenu(None))
    .style(ghost_btn_style(p, 6.0));

    let menu = container(
        column![
            row![
                close_btn,
                horizontal_space(),
                txt(truncate_chars(&title, 22), 11.5, Weight::Bold, p.text),
            ]
            .align_y(Alignment::Center)
            .padding(Padding::from([s(4.0), s(6.0)])),
            divider(p.border2),
            add_menu_item(
                p,
                "کپی کردن لینک",
                icons::COPY,
                p.accent,
                Message::CopySubLink(url.clone()),
            ),
            add_menu_item(
                p,
                "نمایش QR کد",
                icons::QR_CODE,
                p.blue,
                Message::ShowSubQr(title, url.clone()),
            ),
            add_menu_item(
                p,
                "بروزرسانی اشتراک",
                icons::REFRESH,
                p.blue,
                Message::RefreshSubscription(url.clone()),
            ),
            add_menu_item(
                p,
                "ویرایش اشتراک",
                icons::NAV_SETTINGS,
                p.muted,
                Message::StartEditSubUrl(url.clone()),
            ),
            divider(p.border2),
            button(
                row![
                    horizontal_space(),
                    txt("حذف اشتراک", 11.5, Weight::Semibold, p.red),
                    icons::icon(icons::TRASH, 15.0, p.red),
                ]
                .spacing(s(10.0))
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(8.5), s(10.0)]))
            .on_press(Message::RemoveSubscription(url))
            .style(move |_, status| button::Style {
                background: match status {
                    button::Status::Hovered => Some(Background::Color(with_alpha(p.red, 0.14))),
                    _ => None,
                },
                border: Border {
                    radius: s(8.0).into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        ]
        .spacing(s(3.0)),
    )
    .width(Length::Fixed(s(226.0)))
    .padding(s(8.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(p.menu_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(13.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, 0.50),
            offset: Vector::new(0.0, s(8.0)),
            blur_radius: s(24.0),
        },
        ..Default::default()
    });

    let centered = container(menu)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    Stack::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(backdrop)
        .push(centered)
        .into()
}

/// Floating popup menu shown on right-clicking the subscription update button (Direct vs Proxy).
fn view_sub_update_popup<'a>(p: Palette, target: SubUpdateMenuTarget) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(horizontal_space())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(with_alpha(Color::BLACK, 0.35))),
                ..Default::default()
            }),
    )
    .on_press(Message::OpenSubUpdateMenu(None));

    let (direct_msg, proxy_msg, heading) = match target {
        SubUpdateMenuTarget::Single(url) => (
            Message::RefreshSubscriptionMode(url.clone(), SubUpdateMode::DirectOnly),
            Message::RefreshSubscriptionMode(url, SubUpdateMode::ProxyOnly),
            "روش بروزرسانی اشتراک",
        ),
        SubUpdateMenuTarget::All => (
            Message::RefreshAllSubscriptionsMode(SubUpdateMode::DirectOnly),
            Message::RefreshAllSubscriptionsMode(SubUpdateMode::ProxyOnly),
            "روش بروزرسانی همه‌ی اشتراک‌ها",
        ),
    };

    let menu = container(
        column![
            container(txt(heading, 10.8, Weight::Bold, p.muted))
                .width(Length::Fill)
                .align_x(Horizontal::Right)
                .padding(Padding::from([s(4.0), s(8.0)])),
            divider(p.border2),
            add_menu_item(p, "آپدیت بدون پروکسی", icons::REFRESH, p.accent, direct_msg),
            add_menu_item(p, "آپدیت با پروکسی", icons::SHIELD, p.blue, proxy_msg),
        ]
        .spacing(s(3.0)),
    )
    .width(Length::Fixed(s(220.0)))
    .padding(s(8.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(p.menu_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(13.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, 0.50),
            offset: Vector::new(0.0, s(8.0)),
            blur_radius: s(24.0),
        },
        ..Default::default()
    });

    let centered = container(menu)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    Stack::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(backdrop)
        .push(centered)
        .into()
}

/// Centered modal displaying a crisp, scannable QR code for a subscription link.
fn view_qr_modal<'a>(
    p: Palette,
    title: &'a str,
    url: &'a str,
    matrix: &'a crate::qr::QrMatrix,
) -> Element<'a, Message> {
    struct QrCanvas<'a> {
        matrix: &'a crate::qr::QrMatrix,
    }
    impl<'a> canvas::Program<Message> for QrCanvas<'a> {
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
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::WHITE);
            let quiet = 4usize;
            let total = (self.matrix.size + quiet * 2) as f32;
            let side = bounds.width.min(bounds.height);
            let cell = side / total;
            let ox = (bounds.width - side) * 0.5;
            let oy = (bounds.height - side) * 0.5;
            for y in 0..self.matrix.size {
                for x in 0..self.matrix.size {
                    if self.matrix.get(x, y) {
                        frame.fill_rectangle(
                            Point::new(
                                ox + (x + quiet) as f32 * cell,
                                oy + (y + quiet) as f32 * cell,
                            ),
                            iced::Size::new(cell.ceil(), cell.ceil()),
                            Color::BLACK,
                        );
                    }
                }
            }
            vec![frame.into_geometry()]
        }
    }

    let backdrop = mouse_area(
        container(horizontal_space())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(with_alpha(Color::BLACK, 0.58))),
                ..Default::default()
            }),
    )
    .on_press(Message::CloseSubQr);

    let close_btn = button(
        container(icons::icon(icons::CLOSE, 11.0, p.muted))
            .width(Length::Fixed(s(26.0)))
            .height(Length::Fixed(s(26.0)))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .padding(0)
    .on_press(Message::CloseSubQr)
    .style(ghost_btn_style(p, 8.0));

    let qr_box = container(
        Canvas::new(QrCanvas { matrix })
            .width(Length::Fixed(s(220.0)))
            .height(Length::Fixed(s(220.0))),
    )
    .padding(s(8.0))
    .style(|_| container::Style {
        background: Some(Background::Color(Color::WHITE)),
        border: Border {
            radius: s(12.0).into(),
            ..Default::default()
        },
        ..Default::default()
    });

    let modal_card = container(
        column![
            row![
                close_btn,
                horizontal_space(),
                txt(truncate_chars(title, 24), 12.5, Weight::Bold, p.text),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
            divider(p.border2),
            container(qr_box)
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            row![
                button(txt("بستن", 11.0, Weight::Semibold, p.muted))
                    .padding(Padding::from([s(7.5), s(14.0)]))
                    .on_press(Message::CloseSubQr)
                    .style(ghost_btn_style(p, 9.0)),
                button(
                    container(
                        row![
                            txt("کپی لینک", 11.0, Weight::Bold, p.on_accent),
                            icons::icon(icons::COPY, 13.0, p.on_accent),
                        ]
                        .spacing(s(5.0))
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .align_x(Horizontal::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(7.5), s(14.0)]))
                .on_press(Message::CopySubLink(url.to_owned()))
                .style(primary_btn_style(p, 9.0)),
            ]
            .spacing(s(8.0))
            .width(Length::Fill),
        ]
        .spacing(s(12.0))
        .align_x(Alignment::Center),
    )
    .width(Length::Fixed(s(290.0)))
    .padding(s(14.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(p.menu_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: s(14.0).into(),
        },
        shadow: Shadow {
            color: with_alpha(Color::BLACK, 0.55),
            offset: Vector::new(0.0, s(10.0)),
            blur_radius: s(28.0),
        },
        ..Default::default()
    });

    let centered = container(modal_card)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    Stack::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(backdrop)
        .push(centered)
        .into()
}

fn view_manual_editor<'a>(
    app: &'a App,
    p: Palette,
    proto: Protocol,
    proto_label: &'static str,
) -> Element<'a, Message> {
    let is_edit = app.editing_config_id.is_some();
    let header = row![
        button(txt("انصراف", 11.0, Weight::Semibold, p.text))
            .padding(Padding::from([s(5.0), s(10.0)]))
            .on_press(Message::CancelManualDraft)
            .style(ghost_btn_style(p, 8.0)),
        horizontal_space(),
        txt(
            if is_edit {
                format!("ویرایش کانفیگ ({proto_label})")
            } else {
                format!("افزودن دستی {proto_label}")
            },
            13.5,
            Weight::Bold,
            p.text,
        ),
    ]
    .align_y(Alignment::Center);

    let copy_field = |label: &'static str,
                      placeholder: &'static str,
                      val: &str,
                      copy_key: &'static str,
                      msg: fn(String) -> Message| {
        let copied = app.copied_key.as_deref() == Some(copy_key);
        let val_owned = val.to_owned();
        column![
            row![
                button(txt(
                    if copied { "کپی شد" } else { "کپی" },
                    9.2,
                    Weight::Semibold,
                    if copied { p.accent } else { p.muted },
                ))
                .padding(Padding::from([s(2.0), s(7.0)]))
                .on_press(Message::CopyText(copy_key.into(), val_owned))
                .style(ghost_btn_style(p, 6.0)),
                horizontal_space(),
                txt(label, 10.5, Weight::Semibold, p.muted),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
            text_input(&fa(placeholder), val)
                .font(ui_font(Weight::Normal))
                .on_input(msg)
                .size(s(11.5))
                .padding(Padding::from([s(7.5), s(10.0)]))
                .style(input_style(p)),
        ]
        .spacing(s(4.0))
    };

    let field = |label: &'static str, placeholder: &'static str, val: &str, msg: fn(String) -> Message| {
        column![
            container(txt(label, 10.5, Weight::Semibold, p.muted))
                .width(Length::Fill)
                .align_x(Horizontal::Right),
            text_input(&fa(placeholder), val)
                .font(ui_font(Weight::Normal))
                .on_input(msg)
                .size(s(11.5))
                .padding(Padding::from([s(7.5), s(10.0)]))
                .style(input_style(p)),
        ]
        .spacing(s(4.0))
    };

    let chips_row = |label: &'static str, opts: &[&'static str], current: &str, msg: fn(String) -> Message| {
        let mut r = row![].spacing(s(5.0)).width(Length::Fill);
        for &opt in opts {
            let active = current.eq_ignore_ascii_case(opt);
            r = r.push(
                button(
                    container(mono(opt, 10.0, if active { p.accent } else { p.muted }))
                        .width(Length::Fill)
                        .align_x(Horizontal::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(6.0), s(4.0)]))
                .on_press(msg(opt.to_string()))
                .style(move |_, _| button::Style {
                    background: Some(Background::Color(if active { p.chip_bg } else { p.panel2 })),
                    border: Border {
                        color: if active { p.chip_bd } else { p.border2 },
                        width: 1.0,
                        radius: s(8.0).into(),
                    },
                    ..Default::default()
                }),
            );
        }
        column![
            container(txt(label, 10.5, Weight::Semibold, p.muted))
                .width(Length::Fill)
                .align_x(Horizontal::Right),
            r,
        ]
        .spacing(s(4.0))
    };

    let has_transport = matches!(proto, Protocol::Vless | Protocol::VMess | Protocol::Trojan);
    let has_tls = matches!(
        proto,
        Protocol::Vless
            | Protocol::VMess
            | Protocol::Trojan
            | Protocol::ShadowTls
            | Protocol::Hysteria2
            | Protocol::Tuic
            | Protocol::Mhrv
            | Protocol::Slipstream
    );

    let mut form = column![
        header,
        divider(p.border2),
        copy_field("نام کانفیگ", "مثلاً آلمان ۱", &app.draft_name, "cfg-name", Message::DraftNameChanged),
        row![
            field("پورت", "443", &app.draft_port, Message::DraftPortChanged).width(Length::Fixed(s(95.0))),
            copy_field("آدرس سرور (IP / دامنه)", "example.com", &app.draft_addr, "cfg-addr", Message::DraftAddrChanged).width(Length::Fill),
        ]
        .spacing(s(8.0)),
        copy_field("UUID / رمز عبور / کلید", "uuid-or-password", &app.draft_pass, "cfg-pass", Message::DraftPassChanged),
    ]
    .spacing(s(9.0));

    if has_transport {
        form = form.push(chips_row(
            "شبکه (Transport)",
            &["raw", "ws", "grpc", "xhttp", "httpupgrade"],
            &app.draft_network,
            Message::DraftNetworkChanged,
        ));
        if !app.draft_network.eq_ignore_ascii_case("raw") {
            form = form.push(field("مسیر / ServiceName (Path)", "/ws", &app.draft_path, Message::DraftPathChanged));
        }
    }

    if proto == Protocol::Vless {
        form = form.push(chips_row(
            "Flow",
            &["none", "vision"],
            &app.draft_flow,
            Message::DraftFlowChanged,
        ));
    }

    if has_tls {
        form = form.push(chips_row(
            "امنیت (TLS)",
            &["none", "tls", "reality"],
            &app.draft_tls,
            Message::DraftTlsChanged,
        ));
        if !app.draft_tls.eq_ignore_ascii_case("none") {
            form = form.push(field("SNI", "www.cloudflare.com", &app.draft_sni, Message::DraftSniChanged));
            form = form.push(field("Fingerprint (uTLS)", "chrome", &app.draft_fp, Message::DraftFpChanged));
        }
        if app.draft_tls.eq_ignore_ascii_case("reality") {
            form = form.push(field("Reality Public Key (pbk)", "public-key", &app.draft_pbk, Message::DraftPbkChanged));
            form = form.push(field("Reality Short ID (sid)", "short-id", &app.draft_sid, Message::DraftSidChanged));
        }
        let insec_on = app.draft_allow_insecure;
        form = form.push(
            button(
                row![
                    txt(
                        if insec_on { "فعال" } else { "خاموش" },
                        10.5,
                        Weight::Bold,
                        if insec_on { p.orange } else { p.muted },
                    ),
                    horizontal_space(),
                    txt("نادیده‌گرفتن خطای گواهی (Allow Insecure)", 11.0, Weight::Semibold, p.text),
                ]
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(8.0), s(10.0)]))
            .on_press(Message::ToggleDraftAllowInsecure)
            .style(ghost_btn_style(p, 9.0)),
        );
    }

    if matches!(
        proto,
        Protocol::Dnstt | Protocol::VayDns | Protocol::Slipstream | Protocol::MasterDns
    ) {
        form = form
            .push(divider(p.border2))
            .push(copy_field(
                "ریزالورهای تونل (Resolvers)",
                "1.1.1.1:53, 8.8.8.8:53",
                &app.draft_resolvers,
                "cfg-resolvers",
                Message::DraftResolversChanged,
            ))
            .push(chips_row(
                "نوع رکورد (Record Type)",
                &["TXT", "NULL", "A", "AAAA", "CNAME", "MX"],
                &app.draft_record_type,
                Message::DraftRecordTypeChanged,
            ))
            .push(chips_row(
                "زمان‌بندی (Schedule)",
                &["round-robin", "latency", "random"],
                &app.draft_schedule,
                Message::DraftScheduleChanged,
            ))
            .push(field(
                "طول QNAME (اختیاری)",
                "240",
                &app.draft_qname_len,
                Message::DraftQnameLenChanged,
            ));
    }

    form = form.push(
        button(
            container(txt(
                if is_edit { "ذخیره تغییرات" } else { "ذخیره کانفیگ" },
                12.0,
                Weight::Bold,
                p.on_accent,
            ))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(10.0), s(12.0)]))
        .on_press(Message::SaveManualDraft)
        .style(primary_btn_style(p, 10.0)),
    );

    if let Some(eid) = app.editing_config_id.as_ref().filter(|_| !app.editing_config_is_sub) {
        form = form.push(
            button(
                container(txt("حذف کانفیگ", 11.5, Weight::Semibold, p.red))
                    .width(Length::Fill)
                    .align_x(Horizontal::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(9.0), s(12.0)]))
            .on_press(Message::RemoveConfig(eid.clone()))
            .style(ghost_btn_style(p, 10.0)),
        );
    }

    container(form)
        .width(Length::Fill)
        .padding(s(14.0))
        .style(card_style(p, 12.0))
        .into()
}

/// Exact horizontal 2-column landscape layout matching `DnsTab.tsx` & `global.css` (`.bt-dns`).
fn view_dns_horizontal<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let has_fastest = app.dns_preset_pings.values().any(|v| v.is_some());
    let mut rail_col = column![
        button(
            row![
                icons::icon(icons::CHECK, 15.0, p.on_accent),
                txt(
                    if app.dns_busy { "در حال اعمال…" } else { "اعمال DNS" },
                    12.0,
                    Weight::Bold,
                    p.on_accent,
                ),
            ]
            .spacing(s(6.0))
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(10.0), s(12.0)]))
        .on_press(Message::ApplyDns)
        .style(primary_btn_style(p, 10.0)),
        button(
            row![
                icons::icon(icons::TRASH, 14.0, p.red),
                txt("حذف DNS", 11.5, Weight::Semibold, p.red),
            ]
            .spacing(s(6.0))
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(9.0), s(12.0)]))
        .on_press(Message::ClearDns)
        .style(ghost_btn_style(p, 10.0)),
        divider(p.border2),
        button(
            row![
                icons::icon(icons::SPEED, 14.0, p.accent),
                txt(
                    if app.dns_testing { "در حال تست…" } else { "تست DNS دستی" },
                    11.0,
                    Weight::Semibold,
                    p.text,
                ),
            ]
            .spacing(s(6.0))
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(9.0), s(12.0)]))
        .on_press(Message::TestManualDns)
        .style(ghost_btn_style(p, 10.0)),
        button(
            row![
                icons::icon(icons::BOLT, 14.0, p.accent),
                txt(
                    if app.dns_testing { "در حال تست…" } else { "تست همه‌ی DNSها" },
                    11.0,
                    Weight::Semibold,
                    p.text,
                ),
            ]
            .spacing(s(6.0))
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(9.0), s(12.0)]))
        .on_press(Message::TestAllDnsPresets)
        .style(ghost_btn_style(p, 10.0)),
    ]
    .spacing(s(8.0));

    if has_fastest {
        rail_col = rail_col.push(
            button(
                row![
                    icons::icon(icons::BOLT, 14.0, p.accent),
                    txt("اعمال سریع‌ترین", 11.0, Weight::Bold, p.accent),
                ]
                .spacing(s(6.0))
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(9.0), s(12.0)]))
            .on_press(Message::ApplyFastestDns)
            .style(move |_, _| button::Style {
                background: Some(Background::Color(p.chip_bg)),
                border: Border {
                    color: p.chip_bd,
                    width: 1.0,
                    radius: s(10.0).into(),
                },
                ..Default::default()
            }),
        );
    }

    rail_col = rail_col
        .push(divider(p.border2))
        .push(
            button(
                row![
                    icons::icon(icons::REFRESH, 14.0, p.muted),
                    txt("پاک‌سازی کش DNS", 11.0, Weight::Semibold, p.text),
                ]
                .spacing(s(6.0))
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(9.0), s(12.0)]))
            .on_press(Message::FlushDns)
            .style(ghost_btn_style(p, 10.0)),
        )
        .push(
            button(
                row![
                    icons::icon(icons::REFRESH, 14.0, p.muted),
                    txt("بازگردانی DNS قبلی", 11.0, Weight::Semibold, p.text),
                ]
                .spacing(s(6.0))
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(9.0), s(12.0)]))
            .on_press(Message::RestoreDns)
            .style(ghost_btn_style(p, 10.0)),
        );

    let rail = container(rail_col)
        .width(Length::Fixed(s(175.0)))
        .padding(s(10.0))
        .style(card2_style(p, 13.0));

    let mut scope_row = row![].spacing(s(6.0)).width(Length::Fill);
    for scope in ["Ethernet", "Wi-Fi", "همه"] {
        let active = app.dns_scope == scope;
        scope_row = scope_row.push(
            button(
                container(txt(
                    scope,
                    11.0,
                    Weight::Semibold,
                    if active { p.accent } else { p.muted },
                ))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(7.0), s(8.0)]))
            .on_press(Message::SetDnsScope(scope))
            .style(move |_, _| button::Style {
                background: Some(Background::Color(if active {
                    p.chip_bg
                } else {
                    p.panel
                })),
                border: Border {
                    color: if active { p.chip_bd } else { p.border2 },
                    width: 1.0,
                    radius: s(9.0).into(),
                },
                ..Default::default()
            }),
        );
    }

    let status_badge = if !app.dns_active.is_empty() {
        format!("فعال: {}", app.dns_active.join(" · "))
    } else {
        "خودکار (پیش‌فرض ویندوز)".into()
    };

    let active_card = container(
        column![
            row![
                txt(
                    status_badge,
                    10.5,
                    Weight::Semibold,
                    if !app.dns_active.is_empty() { p.accent } else { p.muted },
                ),
                horizontal_space(),
                txt("DNS فعال روی سیستم", 13.5, Weight::Bold, p.text),
            ]
            .align_y(Alignment::Center),
            scope_row,
            row![
                column![
                    container(txt("DNS دوم (اختیاری)", 10.5, Weight::Normal, p.muted))
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                    text_input(&fa("مثلاً 1.0.0.1"), &app.dns_d2)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::DnsD2Changed)
                        .size(s(12.0))
                        .padding(Padding::from([s(8.0), s(10.0)]))
                        .style(input_style(p)),
                ]
                .spacing(s(4.0))
                .width(Length::Fill),
                column![
                    container(txt("DNS اول", 10.5, Weight::Normal, p.muted))
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                    text_input(&fa("مثلاً 1.1.1.1"), &app.dns_d1)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::DnsD1Changed)
                        .size(s(12.0))
                        .padding(Padding::from([s(8.0), s(10.0)]))
                        .style(input_style(p)),
                ]
                .spacing(s(4.0))
                .width(Length::Fill),
            ]
            .spacing(s(10.0)),
            if let Some((ms, loss)) = app.dns_manual_result {
                let res_text = match ms {
                    Some(m) => format!("زمان پاسخ: {m} ms · اتلاف بسته: {loss}%"),
                    None => format!("پاسخی دریافت نشد · اتلاف بسته: {loss}%"),
                };
                Element::from(
                    container(txt(
                        res_text,
                        10.5,
                        Weight::Semibold,
                        if ms.is_some() { p.accent } else { p.red },
                    ))
                    .width(Length::Fill)
                    .align_x(Horizontal::Right),
                )
            } else {
                Element::from(horizontal_space().height(0))
            },
            if let Some(notice) = &app.dns_notice {
                Element::from(
                    container(txt(notice, 11.0, Weight::Semibold, p.accent))
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                )
            } else {
                Element::from(horizontal_space().height(0))
            },
        ]
        .spacing(s(10.0)),
    )
    .width(Length::Fill)
    .padding(s(14.0))
    .style(card2_style(p, 13.0));

    let mut preset_grid = Column::new().spacing(s(7.0)).width(Length::Fill);
    preset_grid = preset_grid.push(
        container(txt(
            format!("سرورهای DNS آماده ({})", DNS_PRESETS.len()),
            13.0,
            Weight::Bold,
            p.text,
        ))
        .width(Length::Fill)
        .align_x(Horizontal::Right),
    );
    for chunk in DNS_PRESETS.chunks(2) {
        let mut r = row![].spacing(s(8.0)).width(Length::Fill);
        for preset in chunk {
            let selected = app.dns_d1 == preset.d1 && app.dns_d2 == preset.d2;
            let ping_tag = match app.dns_preset_pings.get(preset.d1) {
                Some(Some(ms)) => format!("{ms} ms"),
                Some(None) => "-1".into(),
                None => preset.d1.to_string(),
            };
            let ping_color = match app.dns_preset_pings.get(preset.d1) {
                Some(Some(ms)) if *ms <= 80 => p.accent,
                Some(Some(_)) => p.orange,
                Some(None) => p.red,
                None => p.muted,
            };
            r = r.push(
                button(
                    row![
                        mono(ping_tag, 9.8, ping_color).wrapping(Wrapping::None),
                        horizontal_space(),
                        txt(
                            truncate_chars(preset.name, 14),
                            11.0,
                            Weight::Bold,
                            if selected { p.accent } else { p.text },
                        )
                        .wrapping(Wrapping::None),
                        container(icons::flag(preset.cc, 18.0, 12.0))
                            .width(Length::Fixed(s(20.0)))
                            .height(Length::Fixed(s(14.0)))
                            .align_x(Horizontal::Center)
                            .align_y(Vertical::Center),
                    ]
                    .spacing(s(6.0))
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(9.0), s(10.0)]))
                .on_press(Message::SelectDnsPreset(preset.d1, preset.d2))
                .style(move |_, _| button::Style {
                    background: Some(Background::Color(if selected {
                        p.chip_bg
                    } else {
                        p.panel
                    })),
                    border: Border {
                        color: if selected { p.accent } else { p.border },
                        width: 1.0,
                        radius: s(10.0).into(),
                    },
                    ..Default::default()
                }),
            );
        }
        preset_grid = preset_grid.push(r);
    }

    let presets_card = container(preset_grid)
        .width(Length::Fill)
        .padding(s(14.0))
        .style(card2_style(p, 13.0));

    // Saved custom DNS profiles card
    let mut saved_col = Column::new().spacing(s(8.0)).width(Length::Fill);
    saved_col = saved_col.push(
        row![
            button(txt(
                if app.show_add_dns { "بستن" } else { "+ افزودن پروفایل" },
                10.5,
                Weight::Semibold,
                p.accent,
            ))
            .padding(Padding::from([s(5.0), s(9.0)]))
            .on_press(Message::ToggleAddDnsForm)
            .style(ghost_btn_style(p, 8.0)),
            horizontal_space(),
            txt("پروفایل‌های DNS ذخیره‌شده", 12.5, Weight::Bold, p.text),
        ]
        .align_y(Alignment::Center),
    );
    if app.show_add_dns {
        saved_col = saved_col.push(
            column![
                text_input(&fa("نام پروفایل (مثلاً دفتر)"), &app.draft_dns_name)
                    .font(ui_font(Weight::Normal))
                    .on_input(Message::DraftDnsNameChanged)
                    .size(s(11.5))
                    .padding(Padding::from([s(7.0), s(9.0)]))
                    .style(input_style(p)),
                row![
                    text_input("DNS دوم", &app.draft_dns_d2)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::DraftDnsD2Changed)
                        .size(s(11.5))
                        .padding(Padding::from([s(7.0), s(9.0)]))
                        .style(input_style(p)),
                    text_input("DNS اول", &app.draft_dns_d1)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::DraftDnsD1Changed)
                        .size(s(11.5))
                        .padding(Padding::from([s(7.0), s(9.0)]))
                        .style(input_style(p)),
                ]
                .spacing(s(8.0)),
                button(
                    container(txt("ذخیره پروفایل", 11.5, Weight::Bold, p.on_accent))
                        .width(Length::Fill)
                        .align_x(Horizontal::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(8.0), s(10.0)]))
                .on_press(Message::SaveDnsProfile)
                .style(primary_btn_style(p, 9.0)),
            ]
            .spacing(s(6.0)),
        );
    }
    if app.saved_dns.is_empty() {
        saved_col = saved_col.push(
            container(txt("هنوز پروفایل شخصی ذخیره نشده است.", 10.5, Weight::Normal, p.muted))
                .width(Length::Fill)
                .align_x(Horizontal::Right),
        );
    } else {
        for prof in &app.saved_dns {
            saved_col = saved_col.push(
                container(
                    row![
                        button(icons::icon(icons::TRASH, 13.0, p.red))
                            .padding(s(5.0))
                            .on_press(Message::DeleteDnsProfile(prof.id.clone()))
                            .style(|_, _| button::Style { background: None, ..Default::default() }),
                        button(txt("اعمال", 10.5, Weight::Bold, p.accent))
                            .padding(Padding::from([s(4.0), s(9.0)]))
                            .on_press(Message::ApplySavedDnsProfile(prof.id.clone()))
                            .style(move |_, _| button::Style {
                                background: Some(Background::Color(p.chip_bg)),
                                border: Border { color: p.chip_bd, width: 1.0, radius: s(8.0).into() },
                                ..Default::default()
                            }),
                        horizontal_space(),
                        column![
                            txt(&prof.name, 11.5, Weight::Bold, p.text),
                            mono(format!("{} · {}", prof.d1, prof.d2), 9.5, p.muted),
                        ]
                        .spacing(s(2.0))
                        .align_x(Alignment::End),
                    ]
                    .spacing(s(8.0))
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(8.0), s(10.0)]))
                .style(card_style(p, 10.0)),
            );
        }
    }
    let saved_card = container(saved_col)
        .width(Length::Fill)
        .padding(s(14.0))
        .style(card2_style(p, 13.0));

    let main_col = scrollable(
        container(column![active_card, saved_card, presets_card].spacing(s(12.0))).padding(
            Padding {
                top: 0.0,
                right: s(10.0),
                bottom: s(6.0),
                left: 0.0,
            },
        ),
    )
    .id(scrollable::Id::new("vpn_dns_scroll"))
    .direction(vscroll_dir())
    .style(scroll_style(p))
    .width(Length::Fill)
    .height(Length::Fill);

    row![rail, main_col]
        .spacing(s(14.0))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Dedicated wide landscape SNI Spoof (WinDivert) tab inside the VPN screen.
fn view_sni_spoof_tab<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let active_prof = app.active_sni_profile();
    let is_editing_active = app.sni_editing_id == active_prof.id;
    let listener_running = app.sni_runtime.as_ref().is_some_and(|r| r.is_running());

    let field_lbl = |label: &'static str| {
        txt(label, 9.6, Weight::Semibold, p.muted)
            .width(Length::Fill)
            .align_x(Horizontal::Right)
    };

    let listener_label = if app.sni_listener_busy {
        "در حال تغییر…"
    } else if listener_running {
        "توقف لیسنر"
    } else {
        "شروع لیسنر"
    };
    let listener_btn: Element<'a, Message> = if listener_running {
        button(txt(listener_label, 10.2, Weight::Bold, p.red))
            .padding(Padding::from([s(7.0), s(14.0)]))
            .on_press(Message::ToggleSniListener)
            .style(ghost_btn_style(p, 9.0))
            .into()
    } else {
        button(txt(listener_label, 10.2, Weight::Bold, p.on_accent))
            .padding(Padding::from([s(7.0), s(14.0)]))
            .on_press(Message::ToggleSniListener)
            .style(primary_btn_style(p, 9.0))
            .into()
    };

    let auto_apply_btn = button(txt(
        if app.sni_spoof_on {
            "ترکیب با کانفیگ‌ها: روشن ✓"
        } else {
            "ترکیب با کانفیگ‌ها: خاموش"
        },
        9.8,
        Weight::Bold,
        if app.sni_spoof_on { p.accent } else { p.muted },
    ))
    .width(Length::Fill)
    .padding(Padding::from([s(7.5), s(10.0)]))
    .on_press(Message::ToggleSniSpoof)
    .style(move |_, _| button::Style {
        background: Some(Background::Color(if app.sni_spoof_on {
            p.chip_bg
        } else {
            p.panel2
        })),
        border: Border {
            color: if app.sni_spoof_on { p.chip_bd } else { p.border2 },
            width: 1.0,
            radius: s(9.0).into(),
        },
        ..Default::default()
    });

    // Right sidebar: profile list + "+ افزودن پروفایل" + Listener control
    let mut prof_list = column![
        row![
            button(txt("+ افزودن", 9.8, Weight::Bold, p.on_accent))
                .padding(Padding::from([s(5.0), s(11.0)]))
                .on_press(Message::NewSniProfile)
                .style(primary_btn_style(p, 8.0)),
            horizontal_space(),
            txt("پروفایل‌ها", 12.2, Weight::Bold, p.text),
        ]
        .align_y(Alignment::Center),
        divider(p.border2),
    ]
    .spacing(s(7.0))
    .width(Length::Fill);

    for prof in &app.sni_profiles {
        let selected = prof.id == app.sni_editing_id;
        let is_act = prof.id == active_prof.id;
        let title_str = if is_act {
            format!("★ {}", prof.name)
        } else {
            prof.name.clone()
        };
        prof_list = prof_list.push(
            button(
                column![
                    txt(
                        title_str,
                        10.8,
                        if selected { Weight::Bold } else { Weight::Semibold },
                        if selected { p.accent } else { p.text },
                    )
                    .width(Length::Fill)
                    .align_x(Horizontal::Right),
                    mono(
                        format!("{}:{} · {}", prof.connect_ip, prof.connect_port, prof.fake_sni),
                        8.8,
                        p.muted,
                    )
                    .width(Length::Fill)
                    .align_x(Horizontal::Right),
                ]
                .spacing(s(2.0))
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(8.0), s(10.0)]))
            .on_press(Message::SelectSniProfile(prof.id.clone()))
            .style(move |_, _| button::Style {
                background: Some(Background::Color(if selected { p.chip_bg } else { p.panel2 })),
                border: Border {
                    color: if selected { p.chip_bd } else { p.border2 },
                    width: 1.0,
                    radius: s(9.0).into(),
                },
                ..Default::default()
            }),
        );
    }

    let right_col = container(
        column![
            prof_list,
            divider(p.border2),
            auto_apply_btn,
            row![
                listener_btn,
                horizontal_space(),
                mono(
                    if listener_running {
                        format!("فعال :{}", active_prof.listen_port)
                    } else {
                        "متوقف".into()
                    },
                    9.4,
                    if listener_running { p.accent } else { p.muted },
                ),
            ]
            .spacing(s(6.0))
            .align_y(Alignment::Center),
        ]
        .spacing(s(9.0))
        .width(Length::Fill),
    )
    .width(Length::Fixed(s(235.0)))
    .padding(s(12.0))
    .style(card_style(p, 12.0));

    // Left main editor card (SpoofGUI style)
    let editor_card = container(
        column![
            row![
                button(txt("اسکنر SNI ←", 10.0, Weight::Bold, p.accent))
                    .padding(Padding::from([s(5.5), s(11.0)]))
                    .on_press(Message::OpenSniScannerFromSettings)
                    .style(ghost_btn_style(p, 8.0)),
                horizontal_space(),
                column![
                    txt("تنظیمات پروفایل SNI Spoof", 13.0, Weight::Bold, p.text),
                    txt(
                        "موتور تزریق ClientHello جعلی (WinDivert · patterniha/SNI-Spoofing)",
                        9.4,
                        Weight::Normal,
                        p.muted,
                    ),
                ]
                .align_x(Alignment::End)
                .spacing(s(1.5)),
            ]
            .align_y(Alignment::Center),
            divider(p.border2),
            column![
                field_lbl("نام پروفایل"),
                text_input("default", &app.sni_draft_name)
                    .font(ui_font(Weight::Normal))
                    .on_input(Message::SniDraftNameChanged)
                    .size(s(11.0))
                    .padding(Padding::from([s(7.5), s(10.0)]))
                    .style(input_style(p)),
            ]
            .spacing(s(4.0)),
            row![
                column![
                    field_lbl("Listen Port"),
                    text_input("40443", &app.sni_draft_listen_port)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::SniDraftListenPortChanged)
                        .size(s(11.0))
                        .padding(Padding::from([s(7.5), s(10.0)]))
                        .style(input_style(p)),
                ]
                .spacing(s(4.0))
                .width(Length::FillPortion(2)),
                column![
                    field_lbl("Listen Host"),
                    text_input("127.0.0.1", &app.sni_draft_listen_host)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::SniDraftListenHostChanged)
                        .size(s(11.0))
                        .padding(Padding::from([s(7.5), s(10.0)]))
                        .style(input_style(p)),
                ]
                .spacing(s(4.0))
                .width(Length::FillPortion(3)),
            ]
            .spacing(s(8.0)),
            row![
                column![
                    field_lbl("Connect Port"),
                    text_input("443", &app.sni_draft_connect_port)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::SniDraftConnectPortChanged)
                        .size(s(11.0))
                        .padding(Padding::from([s(7.5), s(10.0)]))
                        .style(input_style(p)),
                ]
                .spacing(s(4.0))
                .width(Length::FillPortion(2)),
                column![
                    field_lbl("Connect IP (آی‌پی تمیز کلودفلر)"),
                    text_input("162.159.135.42", &app.sni_draft_connect_ip)
                        .font(ui_font(Weight::Normal))
                        .on_input(Message::SniDraftConnectIpChanged)
                        .size(s(11.0))
                        .padding(Padding::from([s(7.5), s(10.0)]))
                        .style(input_style(p)),
                ]
                .spacing(s(4.0))
                .width(Length::FillPortion(3)),
            ]
            .spacing(s(8.0)),
            column![
                field_lbl("Fake SNI (دامنه‌ای که DPI می‌بیند)"),
                text_input("www.hcaptcha.com", &app.sni_draft_fake_sni)
                    .font(ui_font(Weight::Normal))
                    .on_input(Message::SniDraftFakeSniChanged)
                    .size(s(11.0))
                    .padding(Padding::from([s(7.5), s(10.0)]))
                    .style(input_style(p)),
            ]
            .spacing(s(4.0)),
            divider(p.border2),
            row![
                button(txt("حذف پروفایل", 10.0, Weight::Semibold, p.red))
                    .padding(Padding::from([s(6.5), s(12.0)]))
                    .on_press(Message::DeleteSniProfile)
                    .style(ghost_btn_style(p, 8.0)),
                horizontal_space(),
                button(txt(
                    if is_editing_active {
                        "پروفایل فعال ✓"
                    } else {
                        "تنظیم به‌عنوان فعال"
                    },
                    10.0,
                    Weight::Semibold,
                    if is_editing_active { p.accent } else { p.text },
                ))
                .padding(Padding::from([s(6.5), s(12.0)]))
                .on_press(Message::SetActiveSniProfile)
                .style(ghost_btn_style(p, 8.0)),
                button(txt("ذخیره پروفایل", 10.2, Weight::Bold, p.on_accent))
                    .padding(Padding::from([s(6.5), s(14.0)]))
                    .on_press(Message::SaveSniProfile)
                    .style(primary_btn_style(p, 8.0)),
            ]
            .spacing(s(8.0))
            .align_y(Alignment::Center),
        ]
        .spacing(s(10.0))
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(s(14.0))
    .style(card_style(p, 12.0));

    scrollable(
        row![editor_card, right_col]
            .spacing(s(10.0))
            .width(Length::Fill)
            .align_y(Alignment::Start),
    )
    .direction(vscroll_dir())
    .style(scroll_style(p))
    .height(Length::Fill)
    .into()
}

/// Real Cloudflare / Fake SNI Scanner card for SNI-Spoofing profiles.
fn view_sni_scanner_card<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let cf_count = crate::net::sni_scanner::BUILTIN_CF_DOMAINS.len();
    let active_prof = app.active_sni_profile();

    let scan_btn = button(
        row![
            txt(
                if app.sni_scanning {
                    "در حال اسکن…"
                } else {
                    "شروع اسکن SNI"
                },
                10.5,
                Weight::Bold,
                p.on_accent,
            ),
            icons::icon(icons::PING, 13.5, p.on_accent),
        ]
        .spacing(s(5.0))
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([s(6.5), s(12.0)]))
    .on_press(Message::StartSniScan)
    .style(primary_btn_style(p, 9.0));

    let clear_btn = button(txt("پاک‌سازی", 10.0, Weight::Semibold, p.muted))
        .padding(Padding::from([s(6.5), s(10.0)]))
        .on_press(Message::ClearSniScan)
        .style(ghost_btn_style(p, 9.0));

    let header = row![
        scan_btn,
        clear_btn,
        horizontal_space(),
        column![
            txt("اسکنر Fake SNI کلودفلر", 12.8, Weight::Bold, p.text),
            txt(
                format!("پروفایل فعال: {} ({})", active_prof.name, active_prof.fake_sni),
                9.4,
                Weight::Normal,
                p.muted,
            ),
        ]
        .align_x(Alignment::End)
        .spacing(s(1.5)),
    ]
    .spacing(s(6.0))
    .align_y(Alignment::Center);

    let input = text_input(
        &fa("دامنه‌های دلخواه (جداشده با ویرگول یا خط جدید، مثلاً www.hcaptcha.com, discord.com)…"),
        &app.sni_scan_input,
    )
    .font(ui_font(Weight::Normal))
    .on_input(Message::SniScanInputChanged)
    .on_submit(Message::StartSniScan)
    .size(s(10.5))
    .padding(Padding::from([s(7.5), s(10.0)]))
    .style(input_style(p));

    let chip_toggle = |label: String, on: bool, msg: Message| {
        button(txt(
            label,
            9.6,
            if on { Weight::Bold } else { Weight::Semibold },
            if on { p.accent } else { p.muted },
        ))
        .padding(Padding::from([s(5.0), s(10.0)]))
        .on_press(msg)
        .style(move |_, _| button::Style {
            background: Some(Background::Color(if on { p.chip_bg } else { p.panel2 })),
            border: Border {
                color: if on { p.chip_bd } else { p.border2 },
                width: 1.0,
                radius: s(8.0).into(),
            },
            ..Default::default()
        })
    };

    let options_row = row![
        chip_toggle(
            format!("لیست کلودفلر ({cf_count} دامنه)"),
            app.sni_scan_builtin_cf,
            Message::ToggleSniScanBuiltinCf,
        ),
        chip_toggle(
            "تست HTTP (پورت 80)".into(),
            app.sni_scan_verify_http,
            Message::ToggleSniScanVerifyHttp,
        ),
        horizontal_space(),
        button(txt("انتخاب بهترین ← پروفایل فعال", 9.6, Weight::Bold, p.accent))
            .padding(Padding::from([s(5.0), s(10.0)]))
            .on_press(Message::AutoPickBestSniTarget)
            .style(ghost_btn_style(p, 8.0)),
    ]
    .spacing(s(6.0))
    .align_y(Alignment::Center);

    let mut card_col = column![
        container(column![header, input, options_row].spacing(s(9.0)))
            .padding(Padding::from([s(12.0), s(13.0)])),
    ]
    .width(Length::Fill);

    if !app.sni_scan_results.is_empty() {
        let total = app.sni_scan_results.len();
        let cf_ok = app
            .sni_scan_results
            .iter()
            .filter(|r| r.ok && r.is_cloudflare)
            .count();
        card_col = card_col.push(divider(p.border2)).push(
            container(
                row![
                    txt(format!("نمایش 40 نتیجه برتر از {total}"), 9.4, Weight::Normal, p.muted),
                    horizontal_space(),
                    txt(format!("{cf_ok} هدف کلودفلر سالم"), 10.2, Weight::Bold, p.accent),
                ]
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([s(6.0), s(12.0)])),
        );
        card_col = card_col.push(divider(p.border2));

        for (idx, res) in app.sni_scan_results.iter().take(40).enumerate() {
            if idx > 0 {
                card_col = card_col.push(divider(crate::theme::with_alpha(p.border2, 0.55)));
            }
            let ms_el: Element<'a, Message> = if let Some(ms) = res.ms {
                let col = if ms <= 150 {
                    p.accent
                } else if ms <= 350 {
                    p.orange
                } else {
                    p.red
                };
                mono(format!("{ms}ms"), 9.4, col).into()
            } else {
                txt("ناموفق", 9.0, Weight::Bold, p.red).into()
            };

            let mut badges = row![ms_el].spacing(s(5.0)).align_y(Alignment::Center);
            if res.is_cloudflare {
                badges = badges.push(
                    container(mono("CF", 8.5, p.accent))
                        .padding(Padding::from([s(1.5), s(5.0)]))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(p.chip_bg)),
                            border: Border {
                                color: p.chip_bd,
                                width: 1.0,
                                radius: s(5.0).into(),
                            },
                            ..Default::default()
                        }),
                );
            }
            if let Some(code) = res.http_status {
                badges = badges.push(mono(format!("HTTP {code}"), 8.5, p.muted));
            }

            let apply_btn = button(txt("اعمال", 9.4, Weight::Bold, p.on_accent))
                .padding(Padding::from([s(3.5), s(9.0)]))
                .on_press(Message::ApplySniScanTarget(
                    res.hostname.clone(),
                    res.ip.clone(),
                ))
                .style(primary_btn_style(p, 7.0));

            let r = row![
                apply_btn,
                badges,
                horizontal_space(),
                column![
                    mono(res.hostname.clone(), 10.2, p.text),
                    mono(
                        if res.ip.is_empty() {
                            "—".into()
                        } else {
                            res.ip.clone()
                        },
                        8.8,
                        p.muted
                    ),
                ]
                .align_x(Alignment::End)
                .spacing(s(1.0)),
            ]
            .spacing(s(8.0))
            .align_y(Alignment::Center)
            .width(Length::Fill);

            card_col = card_col.push(
                container(r)
                    .width(Length::Fill)
                    .padding(Padding::from([s(7.0), s(12.0)])),
            );
        }
    }

    container(card_col)
        .width(Length::Fill)
        .style(card_style(p, 12.0))
        .into()
}

/// Clean, flat, zero-box-in-box DNS Tunnel Resolver Scanner & Blackout Survival card.
fn view_tunnel_resolver_card<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let active_count = app.dns_tunnel_resolvers.len();
    let status_text = if app.dns_tunnel_preset == DnsTunnelPreset::Default || active_count == 0 {
        "پیش‌فرض ساب".to_string()
    } else {
        format!("{active_count} ریزالور فعال")
    };
    let status_active = app.dns_tunnel_preset != DnsTunnelPreset::Default && active_count > 0;

    let status_pill = container(txt(
        status_text,
        9.2,
        Weight::Bold,
        if status_active { p.accent } else { p.muted },
    ))
    .padding(Padding::from([s(2.0), s(8.0)]))
    .style(move |_| container::Style {
        background: Some(Background::Color(if status_active {
            p.chip_bg
        } else {
            p.panel2
        })),
        border: Border {
            color: if status_active { p.chip_bd } else { p.border2 },
            width: 1.0,
            radius: s(99.0).into(),
        },
        ..Default::default()
    });

    let scan_btn = button(
        row![
            txt(
                if app.resolver_scanning {
                    "در حال اسکن…"
                } else {
                    "اسکن ریزالورها"
                },
                10.5,
                Weight::Bold,
                p.on_accent,
            ),
            icons::icon(icons::PING, 13.5, p.on_accent),
        ]
        .spacing(s(5.0))
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([s(6.5), s(11.0)]))
    .on_press(Message::ScanTunnelResolvers)
    .style(primary_btn_style(p, 9.0));

    let pool_count = crate::net::dns_probe::total_resolver_pool_count();
    let header = row![
        scan_btn,
        horizontal_space(),
        status_pill,
        column![
            txt("ریزالورهای تونل DNS", 12.8, Weight::Bold, p.text),
            txt(
                format!("{pool_count} ریزالور در لیست اسکن"),
                9.5,
                Weight::Normal,
                p.muted,
            ),
        ]
        .align_x(Alignment::End)
        .spacing(s(1.5)),
    ]
    .spacing(s(8.0))
    .align_y(Alignment::Center);

    let src_btn = |label: &'static str, src: crate::net::dns_probe::ResolverScanSource| {
        let active = app.resolver_scan_source == src;
        button(
            container(txt(
                label,
                10.2,
                if active { Weight::Bold } else { Weight::Semibold },
                if active { p.accent } else { p.muted },
            ))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(6.5), s(6.0)]))
        .on_press(Message::SetResolverScanSource(src))
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if active {
                    p.chip_bg
                } else if hovered {
                    p.panel2
                } else {
                    Color::TRANSPARENT
                })),
                border: Border {
                    color: if active { p.chip_bd } else { Color::TRANSPARENT },
                    width: 1.0,
                    radius: s(8.0).into(),
                },
                ..Default::default()
            }
        })
    };

    let source_bar = container(
        row![
            src_btn("اسکن کامل (7600+)", crate::net::dns_probe::ResolverScanSource::Bulk),
            src_btn("فقط IPهای دلخواه من", crate::net::dns_probe::ResolverScanSource::CustomOnly),
            src_btn("لیست منتخب (26 تا)", crate::net::dns_probe::ResolverScanSource::Curated),
        ]
        .spacing(s(4.0))
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(s(3.0))
    .style(card2_style(p, 10.0));

    let custom_input = text_input(
        &fa("آی‌پی‌های دلخواه برای اسکن (جداشده با ویرگول یا فاصله، مثلاً 217.218.127.127, 1.1.1.1)…"),
        &app.resolver_custom_input,
    )
    .font(ui_font(Weight::Normal))
    .on_input(Message::ResolverCustomInputChanged)
    .on_submit(Message::ScanTunnelResolvers)
    .size(s(10.5))
    .padding(Padding::from([s(7.5), s(10.0)]))
    .style(input_style(p));

    let mut action_bar = row![
        button(txt("بازگشت به پیش‌فرض ساب", 9.6, Weight::Semibold, p.muted))
            .padding(Padding::from([s(5.0), s(10.0)]))
            .on_press(Message::ApplyTunnelPreset(DnsTunnelPreset::Default))
            .style(ghost_btn_style(p, 8.0)),
        horizontal_space(),
    ]
    .spacing(s(6.0))
    .align_y(Alignment::Center);

    if !app.resolver_results.is_empty() {
        action_bar = action_bar
            .push(
                button(txt("اعمال 6 تای پایدارترین", 9.6, Weight::Bold, p.accent))
                    .padding(Padding::from([s(5.0), s(10.0)]))
                    .on_press(Message::ApplyTunnelPreset(DnsTunnelPreset::Survival))
                    .style(ghost_btn_style(p, 8.0)),
            )
            .push(
                button(txt("اعمال 3 تای سریع‌ترین", 9.6, Weight::Bold, p.on_accent))
                    .padding(Padding::from([s(5.0), s(10.0)]))
                    .on_press(Message::ApplyTunnelPreset(DnsTunnelPreset::Speed))
                    .style(primary_btn_style(p, 8.0)),
            );
    }

    let mut card_col = column![
        container(column![header, source_bar, custom_input, action_bar].spacing(s(9.0)))
            .padding(Padding::from([s(12.0), s(13.0)])),
    ]
    .width(Length::Fill);

    // Always show the curated resolver list before scanning so the user can see & toggle resolvers immediately!
    if app.resolver_results.is_empty() {
        card_col = card_col.push(divider(p.border2)).push(
            container(
                row![
                    txt("برای تست پینگ و TXT روی «اسکن ریزالورها» بزنید یا دستی انتخاب کنید", 9.4, Weight::Normal, p.muted),
                    horizontal_space(),
                    txt("لیست ریزالورهای منتخب (26)", 10.2, Weight::Bold, p.text),
                ]
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([s(7.0), s(12.0)])),
        );
        card_col = card_col.push(divider(p.border2));
        for (idx, &(ip, label)) in crate::net::dns_probe::TUNNEL_RESOLVER_CANDIDATES.iter().enumerate() {
            if idx > 0 {
                card_col = card_col.push(divider(crate::theme::with_alpha(p.border2, 0.5)));
            }
            let ep = format!("{ip}:53");
            let selected = app.dns_tunnel_resolvers.contains(&ep);
            let pick_btn = button(txt(
                if selected { "انتخاب شده ✓" } else { "انتخاب" },
                9.2,
                Weight::Bold,
                if selected { p.on_accent } else { p.muted },
            ))
            .padding(Padding::from([s(3.5), s(9.0)]))
            .on_press(Message::ToggleTunnelResolver(ep.clone()))
            .style(move |_, _| button::Style {
                background: Some(Background::Color(if selected { p.accent } else { p.panel2 })),
                border: Border {
                    color: if selected { p.accent } else { p.border2 },
                    width: 1.0,
                    radius: s(7.0).into(),
                },
                ..Default::default()
            });
            card_col = card_col.push(
                container(
                    row![
                        pick_btn,
                        horizontal_space(),
                        column![
                            txt(label, 10.2, Weight::Semibold, p.text),
                            mono(ep, 8.8, p.muted),
                        ]
                        .align_x(Alignment::End)
                        .spacing(s(1.0)),
                    ]
                    .spacing(s(8.0))
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
                )
                .width(Length::Fill)
                .padding(Padding::from([s(6.5), s(12.0)])),
            );
        }
    }

    if !app.resolver_results.is_empty() {
        let total_scanned = app.resolver_results.len();
        let healthy_txt = app
            .resolver_results
            .iter()
            .filter(|r| r.ms.is_some() && !r.hijacked && r.txt_ok)
            .count();
        card_col = card_col.push(divider(p.border2)).push(
            container(
                row![
                    txt(
                        format!("نمایش ۵۰ مورد برتر از {total_scanned}"),
                        9.5,
                        Weight::Normal,
                        p.muted,
                    ),
                    horizontal_space(),
                    txt(
                        format!("{healthy_txt} ریزالور سالم (TXT)"),
                        10.2,
                        Weight::Bold,
                        p.accent,
                    ),
                ]
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([s(6.0), s(12.0)])),
        );
        card_col = card_col.push(divider(p.border2));
        let mut shown = 0usize;
        for res in app.resolver_results.iter().take(50) {
            if shown > 0 {
                card_col = card_col.push(divider(crate::theme::with_alpha(p.border2, 0.55)));
            }
            shown += 1;

            let selected = app.dns_tunnel_resolvers.contains(&res.endpoint);
            let status_el: Element<'a, Message> = if res.hijacked {
                container(txt("Hijack", 8.8, Weight::Bold, p.red))
                    .padding(Padding::from([s(1.5), s(6.0)]))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(crate::theme::with_alpha(p.red, 0.14))),
                        border: Border {
                            radius: s(6.0).into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .into()
            } else if let Some(ms) = res.ms {
                let col = if ms <= 80 {
                    p.accent
                } else if ms <= 200 {
                    p.orange
                } else {
                    p.red
                };
                let mut pills = row![
                    container(mono(format!("{ms}ms"), 9.2, col))
                        .padding(Padding::from([s(1.5), s(6.0)]))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(crate::theme::with_alpha(col, 0.12))),
                            border: Border {
                                radius: s(6.0).into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                ]
                .spacing(s(5.0))
                .align_y(Alignment::Center);
                if res.txt_ok {
                    pills = pills.push(
                        container(mono("TXT", 8.5, p.accent))
                            .padding(Padding::from([s(1.5), s(5.0)]))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(p.chip_bg)),
                                border: Border {
                                    color: p.chip_bd,
                                    width: 1.0,
                                    radius: s(6.0).into(),
                                },
                                ..Default::default()
                            }),
                    );
                }
                pills.into()
            } else {
                mono("×", 10.0, p.red).into()
            };

            let check_el: Element<'a, Message> = if selected {
                icons::icon(icons::CHECK, 13.5, p.accent).into()
            } else {
                horizontal_space().width(Length::Fixed(s(13.5))).into()
            };

            let row_btn = button(
                row![
                    status_el,
                    horizontal_space(),
                    mono(res.endpoint.clone(), 10.0, p.muted),
                    txt(
                        res.label.clone(),
                        11.0,
                        if selected { Weight::Bold } else { Weight::Medium },
                        if selected { p.accent } else { p.text },
                    ),
                    check_el,
                ]
                .spacing(s(8.0))
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(Padding::from([s(7.5), s(12.0)]))
            .on_press(Message::ToggleTunnelResolver(res.endpoint.clone()))
            .style(move |_, status| button::Style {
                background: Some(Background::Color(if selected {
                    crate::theme::with_alpha(p.accent, 0.08)
                } else {
                    match status {
                        button::Status::Hovered => p.panel2,
                        _ => Color::TRANSPARENT,
                    }
                })),
                border: Border::default(),
                ..Default::default()
            });

            card_col = card_col.push(row_btn);
        }
    }

    container(card_col)
        .width(Length::Fill)
        .style(card_style(p, 13.0))
        .into()
}
