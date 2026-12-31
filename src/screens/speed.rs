//! Speed Test screen wired to real `net::speedtest` (Cloudflare & Ookla).

use iced::alignment::{Horizontal, Vertical};
use iced::font::Weight;
use iced::widget::canvas::{self, Canvas, Geometry, Path, Stroke};
use iced::widget::{button, column, container, horizontal_space, row, stack, vertical_space};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Radians, Rectangle,
    Renderer, Theme,
};

use crate::icons;
use crate::state::{App, Message, SpeedPhase, SpeedProviderChoice, Tab};
use crate::theme::{card_style, ghost_btn_style, mono, primary_btn_style, s, txt, with_alpha, Palette};

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let running = app.speed_phase == SpeedPhase::Running;
    let res = app.speed_result.as_ref();
    let dl = res.and_then(|r| r.download_mbps);
    let ul = res.and_then(|r| r.upload_mbps);
    let ping = res.and_then(|r| r.ping_ms);
    let jitter = res.and_then(|r| r.jitter_ms);
    let loss = res.and_then(|r| r.loss_pct);

    let header = row![
        button(txt("بازگشت", 11.5, Weight::Semibold, p.text))
            .padding(Padding::from([s(5.0), s(10.0)]))
            .on_press(Message::SelectTab(Tab::Home))
            .style(ghost_btn_style(p, 9.0)),
        horizontal_space(),
        txt("تست سرعت واقعی", 15.5, Weight::Bold, p.text),
    ]
    .align_y(Alignment::Center);

    let provider_row = row![
        provider_btn(
            p,
            "Speedtest.net · Ookla",
            app.speed_provider == SpeedProviderChoice::Ookla,
            SpeedProviderChoice::Ookla,
        ),
        provider_btn(
            p,
            "Cloudflare",
            app.speed_provider == SpeedProviderChoice::Cloudflare,
            SpeedProviderChoice::Cloudflare,
        ),
    ]
    .spacing(s(8.0))
    .width(Length::Fill);

    let phase_label = match app.speed_phase {
        SpeedPhase::Idle => "آماده برای تست",
        SpeedPhase::Running => match app.ping_ticks % 3 {
            0 => "در حال اندازه‌گیری.",
            1 => "در حال اندازه‌گیری..",
            _ => "در حال اندازه‌گیری...",
        },
        SpeedPhase::Done => "تست تکمیل شد",
        SpeedPhase::Failed => "تست ناموفق بود",
    };

    let display_mbps = dl.unwrap_or(0.0) as f32;
    let ratio = if running {
        0.18 + ((app.ping_ticks % 12) as f32 / 12.0) * 0.65
    } else if app.speed_phase == SpeedPhase::Done {
        (display_mbps / 140.0).clamp(0.04, 1.0)
    } else {
        0.0
    };

    let gauge_size = s(172.0);
    let gauge_canvas = Canvas::new(SpeedGauge {
        ratio,
        track: p.border2,
        arc: p.accent,
    })
    .width(Length::Fixed(gauge_size))
    .height(Length::Fixed(gauge_size));

    let readout = container(
        column![
            txt(
                phase_label,
                10.5,
                Weight::Semibold,
                if running { p.accent } else if app.speed_phase == SpeedPhase::Failed { p.red } else { p.muted },
            ),
            mono(
                if running {
                    "…".into()
                } else {
                    dl.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into())
                },
                30.0,
                p.text,
            ),
            mono("Mbps", 10.5, p.muted),
        ]
        .spacing(s(2.0))
        .align_x(Alignment::Center),
    )
    .width(Length::Fixed(gauge_size))
    .height(Length::Fixed(gauge_size))
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center);

    let gauge_stack = stack![gauge_canvas, readout]
        .width(Length::Fixed(gauge_size))
        .height(Length::Fixed(gauge_size));

    let server_host = res
        .map(|r| r.server.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(match app.speed_provider {
            SpeedProviderChoice::Cloudflare => "speed.cloudflare.com",
            SpeedProviderChoice::Ookla => "speedtest.net",
        });

    let action_btn = button(
        container(
            row![
                icons::icon(icons::BOLT, 14.5, if running { p.red } else { p.on_accent }),
                txt(
                    if running {
                        "لغو تست"
                    } else if app.speed_phase == SpeedPhase::Done {
                        "تست دوباره"
                    } else {
                        "شروع تست سرعت"
                    },
                    12.5,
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
    .width(Length::Fixed(s(200.0)))
    .padding(Padding::from([s(10.0), s(16.0)]))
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

    let dl_ul = row![
        result_card(
            p,
            "آپلود",
            icons::ARROW_UP,
            p.blue,
            ul.map(|v| format!("{v:.1} Mbps")).unwrap_or_else(|| "—".into()),
        ),
        result_card(
            p,
            "دانلود",
            icons::ARROW_DOWN,
            p.accent,
            dl.map(|v| format!("{v:.1} Mbps")).unwrap_or_else(|| "—".into()),
        ),
    ]
    .spacing(s(10.0))
    .width(Length::Fill);

    let details = row![
        small_stat(
            p,
            "پینگ",
            ping.map(|v| format!("{v:.0} ms")).unwrap_or_else(|| "—".into()),
        ),
        small_stat(
            p,
            "جیتر",
            jitter.map(|v| format!("{v:.1} ms")).unwrap_or_else(|| "—".into()),
        ),
        small_stat(
            p,
            "اتلاف",
            loss.map(|v| format!("{v:.1} %")).unwrap_or_else(|| "—".into()),
        ),
    ]
    .spacing(s(8.0))
    .width(Length::Fill);

    let mut col = column![
        header,
        provider_row,
        vertical_space().height(Length::Fixed(s(6.0))),
        gauge_stack,
        vertical_space().height(Length::Fixed(s(6.0))),
        action_btn,
        mono(format!("سرور: {server_host}"), 10.0, p.muted),
        vertical_space().height(Length::Fixed(s(4.0))),
        dl_ul,
        details,
    ]
    .spacing(s(9.0))
    .align_x(Alignment::Center)
    .width(Length::Fill);

    if let Some(err) = &app.speed_error {
        col = col.push(
            container(txt(err, 10.5, Weight::Normal, p.red))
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
        .padding(Padding::from([s(14.0), s(18.0)]))
        .into()
}

fn provider_btn<'a>(
    p: Palette,
    label: &'static str,
    active: bool,
    provider: SpeedProviderChoice,
) -> Element<'a, Message> {
    button(
        container(mono(label, 11.0, if active { p.accent } else { p.muted }))
            .width(Length::Fill)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(7.0), s(8.0)]))
    .on_press(Message::SetSpeedProvider(provider))
    .style(move |_, _| button::Style {
        background: Some(Background::Color(if active {
            with_alpha(p.accent, 0.14)
        } else {
            p.panel2
        })),
        border: Border {
            color: if active {
                with_alpha(p.accent, 0.32)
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

fn result_card<'a>(
    p: Palette,
    label: &'static str,
    icon_data: &'static [u8],
    accent: Color,
    value: String,
) -> Element<'a, Message> {
    container(
        column![
            row![
                horizontal_space(),
                txt(label, 11.5, Weight::Semibold, accent),
                icons::icon(icon_data, 13.0, accent),
            ]
            .spacing(s(5.0))
            .align_y(Alignment::Center),
            container(mono(value, 15.0, p.text))
                .width(Length::Fill)
                .align_x(Horizontal::Right),
        ]
        .spacing(s(6.0)),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(10.0), s(12.0)]))
    .style(card_style(p, 11.0))
    .into()
}

fn small_stat<'a>(p: Palette, label: &'static str, value: String) -> Element<'a, Message> {
    container(
        column![
            txt(label, 10.5, Weight::Normal, p.muted),
            mono(value, 12.0, p.text),
        ]
        .spacing(s(4.0))
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([s(8.0), s(6.0)]))
    .align_x(Horizontal::Center)
    .style(card_style(p, 10.0))
    .into()
}

struct SpeedGauge {
    ratio: f32,
    track: Color,
    arc: Color,
}

impl canvas::Program<Message> for SpeedGauge {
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
        let radius = (bounds.width.min(bounds.height) / 2.0) - s(12.0);
        let stroke_w = s(10.0);

        let track = Path::circle(center, radius);
        frame.stroke(
            &track,
            Stroke::default()
                .with_color(self.track)
                .with_width(stroke_w),
        );

        if self.ratio > 0.001 {
            let start = Radians(-std::f32::consts::FRAC_PI_2);
            let end = Radians(start.0 + std::f32::consts::TAU * self.ratio);
            let arc = Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center,
                    radius,
                    start_angle: start,
                    end_angle: end,
                });
            });
            frame.stroke(
                &arc,
                Stroke::default()
                    .with_color(self.arc)
                    .with_width(stroke_w)
                    .with_line_cap(canvas::LineCap::Round),
            );
        }

        vec![frame.into_geometry()]
    }
}
