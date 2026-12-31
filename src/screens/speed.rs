//! Speed Test screen styled after Speedtest.net (Ookla) with live 60fps needle,
//! non-linear Mbps scale (0–1000), real-time curve, and Cloudflare/Ookla streaming backend.

use iced::alignment::{Horizontal, Vertical};
use iced::font::Weight;
use iced::widget::canvas::{self, Canvas, Geometry, Path, Stroke, Text};
use iced::widget::{button, column, container, horizontal_space, row, stack, vertical_space};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Radians, Rectangle,
    Renderer, Theme,
};

use crate::i18n;
use crate::icons;
use crate::net::speedtest::Phase as LivePhase;
use crate::state::{App, Message, PowerState, SpeedPhase, SpeedProviderChoice, Tab};
use crate::theme::{
    card_style, ghost_btn_style, mono, primary_btn_style, s, txt_for, with_alpha, Palette,
};

/// Speedtest.net-style non-linear scale stops (Mbps).
const SCALE_STOPS: &[f32] = &[0.0, 5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0];

/// Map Mbps to normalized [0.0, 1.0] along the Speedtest.net non-linear dial.
fn mbps_to_ratio(mbps: f32) -> f32 {
    if mbps <= 0.0 {
        return 0.0;
    }
    let segs = (SCALE_STOPS.len() - 1) as f32;
    for i in 0..SCALE_STOPS.len() - 1 {
        let a = SCALE_STOPS[i];
        let b = SCALE_STOPS[i + 1];
        if mbps <= b {
            let t = (mbps - a) / (b - a);
            return ((i as f32) + t) / segs;
        }
    }
    1.0
}

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let lang = app.lang;
    let rtl = i18n::is_rtl(lang);
    let running = app.speed_phase == SpeedPhase::Running;
    let done = app.speed_phase == SpeedPhase::Done;
    let failed = app.speed_phase == SpeedPhase::Failed;
    let idle = app.speed_phase == SpeedPhase::Idle && app.speed_result.is_none();

    let res = app.speed_result.as_ref();
    let dl = res.and_then(|r| r.download_mbps);
    let ul = res.and_then(|r| r.upload_mbps);
    let ping = res.and_then(|r| r.ping_ms);
    let jitter = res.and_then(|r| r.jitter_ms);
    let loss = res.and_then(|r| r.loss_pct);

    let dl_color = p.accent;
    let ul_color = p.blue;

    // Header row
    let back_label = if rtl { "بازگشت" } else { "Back" };
    let title_label = if rtl { "تست سرعت" } else { "Speedtest" };
    let back_btn = button(txt_for(lang, back_label, 11.0, Weight::Semibold, p.text))
        .padding(Padding::from([s(5.0), s(10.0)]))
        .on_press(Message::SelectTab(Tab::Home))
        .style(ghost_btn_style(p, 9.0));
    let title_txt = txt_for(lang, title_label, 15.0, Weight::Bold, p.text);

    let header = if rtl {
        row![back_btn, horizontal_space(), title_txt]
    } else {
        row![title_txt, horizontal_space(), back_btn]
    }
    .align_y(Alignment::Center)
    .width(Length::Fill);

    // Compact provider selector
    let provider_row = row![
        provider_btn(
            p,
            "Cloudflare",
            app.speed_provider == SpeedProviderChoice::Cloudflare,
            SpeedProviderChoice::Cloudflare,
            running,
        ),
        provider_btn(
            p,
            "Ookla CLI",
            app.speed_provider == SpeedProviderChoice::Ookla,
            SpeedProviderChoice::Ookla,
            running,
        ),
    ]
    .spacing(s(8.0))
    .width(Length::Fill);

    // Speedtest.net-style 3-column live metrics bar (PING | DOWNLOAD | UPLOAD)
    let ping_active = running && app.speed_live_phase == Some(LivePhase::Ping);
    let dl_active = running && app.speed_live_phase == Some(LivePhase::Download);
    let ul_active = running && app.speed_live_phase == Some(LivePhase::Upload);

    let metrics_bar = container(
        row![
            metric_cell(
                lang,
                p,
                if rtl { "پینگ" } else { "PING" },
                None,
                p.orange,
                ping.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into()),
                "ms",
                jitter.map(|j| format!("±{j:.1} ms")),
                ping_active,
            ),
            vertical_sep(p),
            metric_cell(
                lang,
                p,
                if rtl { "دانلود" } else { "DOWNLOAD" },
                Some(icons::ARROW_DOWN),
                dl_color,
                dl.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into()),
                "Mbps",
                None,
                dl_active,
            ),
            vertical_sep(p),
            metric_cell(
                lang,
                p,
                if rtl { "آپلود" } else { "UPLOAD" },
                Some(icons::ARROW_UP),
                ul_color,
                ul.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into()),
                "Mbps",
                None,
                ul_active,
            ),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(10.0), s(6.0)]))
    .style(card_style(p, 12.0));

    // Centerpiece: Iconic "GO" orb when Idle, or 240° Speedometer Gauge when Running/Done/Failed
    let centerpiece: Element<'a, Message> = if idle {
        let pulse_phase = (app.speed_anim_tick as f32 * 0.045) % std::f32::consts::TAU;
        let orb_size = s(200.0);
        let ring_canvas = Canvas::new(GoPulseRing {
            phase: pulse_phase,
            accent: dl_color,
            track: p.border2,
        })
        .width(Length::Fixed(orb_size))
        .height(Length::Fixed(orb_size));

        let go_btn = button(
            container(
                column![
                    mono("GO", 34.0, p.text),
                    txt_for(
                        lang,
                        if rtl { "شروع تست" } else { "START" },
                        10.0,
                        Weight::Semibold,
                        p.muted,
                    ),
                ]
                .spacing(s(2.0))
                .align_x(Alignment::Center),
            )
            .width(Length::Fixed(s(146.0)))
            .height(Length::Fixed(s(146.0)))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .on_press(Message::ToggleSpeedTest)
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hovered {
                    with_alpha(dl_color, 0.16)
                } else {
                    p.panel
                })),
                border: Border {
                    color: if hovered {
                        dl_color
                    } else {
                        with_alpha(dl_color, 0.65)
                    },
                    width: if hovered { 2.5 } else { 2.0 },
                    radius: s(73.0).into(),
                },
                text_color: p.text,
                ..Default::default()
            }
        });

        let centered_btn = container(go_btn)
            .width(Length::Fixed(orb_size))
            .height(Length::Fixed(orb_size))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center);

        stack![ring_canvas, centered_btn]
            .width(Length::Fixed(orb_size))
            .height(Length::Fixed(orb_size))
            .into()
    } else {
        let active_phase = if running {
            app.speed_live_phase.unwrap_or(LivePhase::Ping)
        } else {
            LivePhase::Download
        };

        let active_color = if failed {
            p.red
        } else if running && active_phase == LivePhase::Upload {
            ul_color
        } else if running && active_phase == LivePhase::Ping {
            p.orange
        } else {
            dl_color
        };

        let gauge_ratio = if running {
            match active_phase {
                LivePhase::Ping => {
                    // Smooth radar sweep during ping
                    0.5 + 0.42 * (app.speed_anim_tick as f32 * 0.12).sin()
                }
                LivePhase::Download | LivePhase::Upload => mbps_to_ratio(app.speed_display_value),
            }
        } else if done {
            mbps_to_ratio(app.speed_display_value)
        } else {
            0.0
        };

        let gauge_w = s(270.0);
        let gauge_h = s(212.0);
        let gauge_canvas = Canvas::new(SpeedometerGauge {
            ratio: gauge_ratio,
            is_ping_sweep: running && active_phase == LivePhase::Ping,
            track: p.border2,
            arc: active_color,
            text_color: p.muted,
            needle_color: p.text,
            hub_bg: p.panel,
        })
        .width(Length::Fixed(gauge_w))
        .height(Length::Fixed(gauge_h));

        let (phase_text, num_text, unit_text) = if running {
            match active_phase {
                LivePhase::Ping => (
                    if rtl { "اندازه‌گیری پینگ…" } else { "PINGING…" },
                    ping.map(|v| format!("{v:.0}")).unwrap_or_else(|| "…".into()),
                    "ms",
                ),
                LivePhase::Download => (
                    if rtl { "دانلود" } else { "DOWNLOAD" },
                    format!("{:.1}", app.speed_display_value.max(0.0)),
                    "Mbps",
                ),
                LivePhase::Upload => (
                    if rtl { "آپلود" } else { "UPLOAD" },
                    format!("{:.1}", app.speed_display_value.max(0.0)),
                    "Mbps",
                ),
            }
        } else if done {
            (
                if rtl { "تست کامل شد" } else { "COMPLETE" },
                dl.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into()),
                "Mbps",
            )
        } else {
            (
                if rtl { "تست ناموفق" } else { "FAILED" },
                "—".into(),
                "Mbps",
            )
        };

        let readout = container(
            column![
                vertical_space().height(Length::Fixed(s(124.0))),
                mono(num_text, 28.0, p.text),
                row![
                    mono(unit_text, 10.0, p.muted),
                    txt_for(lang, "·", 10.0, Weight::Normal, p.muted),
                    txt_for(lang, phase_text, 10.0, Weight::Bold, active_color),
                ]
                .spacing(s(5.0))
                .align_y(Alignment::Center),
            ]
            .spacing(s(1.0))
            .align_x(Alignment::Center),
        )
        .width(Length::Fixed(gauge_w))
        .height(Length::Fixed(gauge_h))
        .align_x(Horizontal::Center);

        let gauge_stack = stack![gauge_canvas, readout]
            .width(Length::Fixed(gauge_w))
            .height(Length::Fixed(gauge_h));

        // Live throughput sparkline below the speedometer
        let samples: &[f32] = if running && active_phase == LivePhase::Upload {
            &app.speed_ul_samples
        } else if !app.speed_dl_samples.is_empty() {
            &app.speed_dl_samples
        } else {
            &app.speed_ul_samples
        };
        let spark_color = if running && active_phase == LivePhase::Upload {
            ul_color
        } else {
            dl_color
        };
        let sparkline = container(
            Canvas::new(SpeedSparkline {
                samples: samples.to_vec(),
                color: spark_color,
                grid: with_alpha(p.border2, 0.55),
            })
            .width(Length::Fill)
            .height(Length::Fixed(s(36.0))),
        )
        .width(Length::Fill)
        .padding(Padding::from([s(4.0), s(8.0)]))
        .style(card_style(p, 9.0));

        column![gauge_stack, sparkline]
            .spacing(s(6.0))
            .align_x(Alignment::Center)
            .width(Length::Fill)
            .into()
    };

    // Server & Route info pill
    let server_host = res
        .map(|r| r.server.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(match app.speed_provider {
            SpeedProviderChoice::Cloudflare => "speed.cloudflare.com",
            SpeedProviderChoice::Ookla => "speedtest.net",
        });
    let route_badge = if app.power == PowerState::On {
        if rtl { "مسیر: تونل VPN" } else { "Route: VPN Tunnel" }
    } else if rtl {
        "مسیر: اتصال مستقیم"
    } else {
        "Route: Direct"
    };
    let loss_suffix = loss
        .filter(|l| *l > 0.0)
        .map(|l| format!(" · Loss {l:.0}%"))
        .unwrap_or_default();

    let server_pill = container(
        row![
            icons::icon(icons::SIGNAL, 13.0, p.muted),
            mono(format!("{server_host}{loss_suffix}"), 10.2, p.text),
            horizontal_space(),
            txt_for(lang, route_badge, 9.6, Weight::Semibold, p.chip_tx),
        ]
        .spacing(s(6.0))
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(11.0)]))
    .style(card_style(p, 10.0));

    let mut col = column![
        header,
        provider_row,
        metrics_bar,
        vertical_space().height(Length::Fixed(s(4.0))),
        centerpiece,
        vertical_space().height(Length::Fixed(s(4.0))),
        server_pill,
    ]
    .spacing(s(8.0))
    .align_x(Alignment::Center)
    .width(Length::Fill);

    // Action button (hidden when idle because the big GO orb IS the start button)
    if !idle {
        let action_btn = button(
            container(
                row![
                    icons::icon(icons::BOLT, 13.5, if running { p.red } else { p.on_accent }),
                    txt_for(
                        lang,
                        if running {
                            if rtl { "لغو تست" } else { "Cancel" }
                        } else if rtl {
                            "تست دوباره"
                        } else {
                            "Test Again"
                        },
                        12.0,
                        Weight::Bold,
                        if running { p.red } else { p.on_accent },
                    ),
                ]
                .spacing(s(6.0))
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fixed(s(190.0)))
        .padding(Padding::from([s(9.0), s(16.0)]))
        .on_press(if running {
            Message::CancelSpeedTest
        } else {
            Message::ToggleSpeedTest
        })
        .style(move |t, st| {
            if running {
                ghost_btn_style(p, 11.0)(t, st)
            } else {
                primary_btn_style(p, 11.0)(t, st)
            }
        });
        col = col.push(action_btn);
    }

    if let Some(err) = &app.speed_error {
        col = col.push(
            container(txt_for(lang, err, 10.0, Weight::Normal, p.red))
                .width(Length::Fill)
                .padding(Padding::from([s(6.0), s(10.0)]))
                .align_x(Horizontal::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(with_alpha(p.red, 0.10))),
                    border: Border {
                        color: with_alpha(p.red, 0.30),
                        width: 1.0,
                        radius: s(8.0).into(),
                    },
                    ..Default::default()
                }),
        );
    }

    container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding::from([s(12.0), s(16.0)]))
        .into()
}

fn provider_btn<'a>(
    p: Palette,
    label: &'static str,
    active: bool,
    provider: SpeedProviderChoice,
    disabled: bool,
) -> Element<'a, Message> {
    button(
        container(mono(label, 10.6, if active { p.accent } else { p.muted }))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(6.0), s(8.0)]))
    .on_press_maybe((!disabled).then_some(Message::SetSpeedProvider(provider)))
    .style(move |_, _| button::Style {
        background: Some(Background::Color(if active {
            with_alpha(p.accent, 0.14)
        } else {
            p.panel2
        })),
        border: Border {
            color: if active {
                with_alpha(p.accent, 0.36)
            } else {
                p.border2
            },
            width: 1.0,
            radius: s(9.0).into(),
        },
        ..Default::default()
    })
    .into()
}

#[allow(clippy::too_many_arguments)]
fn metric_cell<'a>(
    lang: crate::state::LangChoice,
    p: Palette,
    label: &'static str,
    icon_data: Option<&'static [u8]>,
    accent: Color,
    value: String,
    unit: &'static str,
    sub: Option<String>,
    active: bool,
) -> Element<'a, Message> {
    let mut header_row = row![].spacing(s(4.0)).align_y(Alignment::Center);
    if let Some(ic) = icon_data {
        header_row = header_row.push(icons::icon(ic, 11.5, accent));
    }
    header_row = header_row.push(txt_for(
        lang,
        label,
        9.6,
        Weight::Bold,
        if active { accent } else { p.muted },
    ));

    let val_row = row![
        mono(value, 16.5, if active { accent } else { p.text }),
        mono(unit, 9.2, p.muted),
    ]
    .spacing(s(3.0))
    .align_y(Alignment::End);

    let mut col = column![header_row, val_row]
        .spacing(s(3.0))
        .align_x(Alignment::Center);

    if let Some(sub_txt) = sub {
        col = col.push(mono(sub_txt, 8.6, p.muted));
    }

    container(col)
        .width(Length::Fill)
        .align_x(Horizontal::Center)
        .into()
}

fn vertical_sep<'a>(p: Palette) -> Element<'a, Message> {
    container(vertical_space())
        .width(Length::Fixed(1.0))
        .height(Length::Fixed(s(36.0)))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.border2)),
            ..Default::default()
        })
        .into()
}

/// Pulsing outer ring behind the iconic "GO" button in Idle state.
struct GoPulseRing {
    phase: f32,
    accent: Color,
    track: Color,
}

impl canvas::Program<Message> for GoPulseRing {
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
        let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let base_r = s(74.0);

        // Subtle outer track
        frame.stroke(
            &Path::circle(center, base_r + s(12.0)),
            Stroke::default()
                .with_color(with_alpha(self.track, 0.55))
                .with_width(1.5),
        );

        // Two staggered pulsing rings
        for offset in [0.0_f32, std::f32::consts::PI] {
            let t = ((self.phase + offset) % std::f32::consts::TAU) / std::f32::consts::TAU;
            let r = base_r + t * s(22.0);
            let alpha = (1.0 - t).powf(1.6) * 0.45;
            frame.stroke(
                &Path::circle(center, r),
                Stroke::default()
                    .with_color(with_alpha(self.accent, alpha))
                    .with_width(2.0),
            );
        }

        vec![frame.into_geometry()]
    }
}

/// Authentic Speedtest.net 240° speedometer gauge with non-linear ticks & animated needle.
struct SpeedometerGauge {
    ratio: f32,
    is_ping_sweep: bool,
    track: Color,
    arc: Color,
    text_color: Color,
    needle_color: Color,
    hub_bg: Color,
}

impl canvas::Program<Message> for SpeedometerGauge {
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
        let cx = bounds.width / 2.0;
        let cy = bounds.height * 0.56;
        let center = Point::new(cx, cy);
        let radius = (bounds.width.min(bounds.height) * 0.44).max(s(60.0));
        let stroke_w = s(10.0);

        // 240° arc from 150° (bottom-left) clockwise to 390° (bottom-right)
        let start_deg = 150.0_f32;
        let sweep_deg = 240.0_f32;
        let start_rad = start_deg.to_radians();
        let sweep_rad = sweep_deg.to_radians();

        // Background track arc
        let track_arc = Path::new(|b| {
            b.arc(canvas::path::Arc {
                center,
                radius,
                start_angle: Radians(start_rad),
                end_angle: Radians(start_rad + sweep_rad),
            });
        });
        frame.stroke(
            &track_arc,
            Stroke::default()
                .with_color(with_alpha(self.track, 0.7))
                .with_width(stroke_w)
                .with_line_cap(canvas::LineCap::Round),
        );

        // Active colored arc
        let clamped = self.ratio.clamp(0.0, 1.0);
        if clamped > 0.005 {
            let (arc_start, arc_end) = if self.is_ping_sweep {
                let mid = start_rad + sweep_rad * clamped;
                let span = sweep_rad * 0.18;
                (
                    (mid - span).max(start_rad),
                    (mid + span).min(start_rad + sweep_rad),
                )
            } else {
                (start_rad, start_rad + sweep_rad * clamped)
            };

            // Outer soft glow
            let active_arc = Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center,
                    radius,
                    start_angle: Radians(arc_start),
                    end_angle: Radians(arc_end),
                });
            });
            frame.stroke(
                &active_arc,
                Stroke::default()
                    .with_color(with_alpha(self.arc, 0.22))
                    .with_width(stroke_w + s(7.0))
                    .with_line_cap(canvas::LineCap::Round),
            );
            frame.stroke(
                &active_arc,
                Stroke::default()
                    .with_color(self.arc)
                    .with_width(stroke_w)
                    .with_line_cap(canvas::LineCap::Round),
            );
        }

        // Major scale ticks & labels (0, 5, 10, 25, 50, 100, 250, 500, 1000)
        let segs = (SCALE_STOPS.len() - 1) as f32;
        for (i, &val) in SCALE_STOPS.iter().enumerate() {
            let frac = i as f32 / segs;
            let angle = start_rad + sweep_rad * frac;
            let (sin_a, cos_a) = angle.sin_cos();

            let r_outer = radius - stroke_w * 0.65;
            let r_inner = r_outer - s(6.5);
            let tick = Path::line(
                Point::new(cx + cos_a * r_inner, cy + sin_a * r_inner),
                Point::new(cx + cos_a * r_outer, cy + sin_a * r_outer),
            );
            let lit = !self.is_ping_sweep && frac <= clamped + 0.005;
            frame.stroke(
                &tick,
                Stroke::default()
                    .with_color(if lit { self.arc } else { self.text_color })
                    .with_width(1.6),
            );

            let r_lbl = r_inner - s(11.0);
            let label = if val >= 1000.0 {
                "1G".to_string()
            } else {
                format!("{}", val as u32)
            };
            frame.fill_text(Text {
                content: label,
                position: Point::new(cx + cos_a * r_lbl, cy + sin_a * r_lbl),
                color: if lit { self.arc } else { self.text_color },
                size: s(8.5).into(),
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Center,
                ..Text::default()
            });
        }

        // Tapered needle pointing to current speed (hidden during Ping sweep)
        if !self.is_ping_sweep {
            let needle_angle = start_rad + sweep_rad * clamped;
            let (sin_n, cos_n) = needle_angle.sin_cos();
            let perp_x = -sin_n;
            let perp_y = cos_n;

            let tip_r = radius - stroke_w * 0.9;
            let tip = Point::new(cx + cos_n * tip_r, cy + sin_n * tip_r);
            let base_half = s(3.6);
            let tail_r = s(10.0);
            let tail = Point::new(cx - cos_n * tail_r, cy - sin_n * tail_r);
            let left = Point::new(cx + perp_x * base_half, cy + perp_y * base_half);
            let right = Point::new(cx - perp_x * base_half, cy - perp_y * base_half);

            let needle = Path::new(|b| {
                b.move_to(tip);
                b.line_to(left);
                b.line_to(tail);
                b.line_to(right);
                b.close();
            });
            frame.fill(&needle, self.needle_color);

            // Pivot hub
            frame.fill(&Path::circle(center, s(6.5)), self.arc);
            frame.fill(&Path::circle(center, s(3.0)), self.hub_bg);
        }

        vec![frame.into_geometry()]
    }
}

/// Real-time Speedtest.net throughput sparkline curve.
struct SpeedSparkline {
    samples: Vec<f32>,
    color: Color,
    grid: Color,
}

impl canvas::Program<Message> for SpeedSparkline {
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

        // Subtle midline
        frame.stroke(
            &Path::line(Point::new(0.0, h * 0.5), Point::new(w, h * 0.5)),
            Stroke::default().with_color(self.grid).with_width(1.0),
        );

        if self.samples.len() < 2 {
            return vec![frame.into_geometry()];
        }

        let max_v = self
            .samples
            .iter()
            .copied()
            .fold(1.0_f32, f32::max)
            * 1.15;
        let n = (self.samples.len() - 1) as f32;
        let pad_y = s(3.0);
        let usable_h = (h - pad_y * 2.0).max(4.0);

        let line = Path::new(|b| {
            for (i, &v) in self.samples.iter().enumerate() {
                let x = (i as f32 / n) * w;
                let y = h - pad_y - (v.clamp(0.0, max_v) / max_v) * usable_h;
                if i == 0 {
                    b.move_to(Point::new(x, y));
                } else {
                    b.line_to(Point::new(x, y));
                }
            }
        });

        let area = Path::new(|b| {
            b.move_to(Point::new(0.0, h));
            for (i, &v) in self.samples.iter().enumerate() {
                let x = (i as f32 / n) * w;
                let y = h - pad_y - (v.clamp(0.0, max_v) / max_v) * usable_h;
                b.line_to(Point::new(x, y));
            }
            b.line_to(Point::new(w, h));
            b.close();
        });

        frame.fill(&area, with_alpha(self.color, 0.16));
        frame.stroke(
            &line,
            Stroke::default()
                .with_color(self.color)
                .with_width(2.0)
                .with_line_cap(canvas::LineCap::Round)
                .with_line_join(canvas::LineJoin::Round),
        );

        vec![frame.into_geometry()]
    }
}
