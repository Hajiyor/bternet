#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub mod backend;
pub mod config;
pub mod engine;
pub mod error;
pub mod i18n;
pub mod icons;
pub mod net;
pub mod qr;
pub mod screens;
pub mod share_links;
pub mod state;
pub mod storage;
pub mod sys;
pub mod theme;
pub mod tray;
pub mod tray_ui;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use iced::alignment::{Horizontal, Vertical};
use iced::font::{Family, Weight};
use iced::widget::{button, column, container, image, mouse_area, row, text, Row};
use iced::{
    window, Alignment, Background, Border, Element, Font, Length, Padding, Size, Subscription, Task,
};

use backend::CoreRuntime;
use engine::logbus::LogLevel;
use share_links::{classify_paste, parse_many, PasteKind, StoredConfig};
use state::{
    App, CloseBehavior, DnsTunnelPreset, Message, PowerState, SavedDnsProfile, SpeedPhase,
    SpeedProviderChoice, SubUpdateMode, SubscriptionItem, Tab, TrayPage,
    UpdateState, VpnSubTab, DNS_PRESETS,
};
use sys::dns::AdapterScope;
use sys::proxy::ProxyMode;
use theme::{divider, s, ui_font, AccentName, Palette, ThemeName, SIDEBAR_W, WIN_H, WIN_W};
use tray::{TrayCmd, TRAY_WIN_TITLE, TRAY_WIN_W};

const FONT_VAZIR_REGULAR: &[u8] = include_bytes!("../assets/fonts/Vazirmatn-Regular.ttf");
const FONT_VAZIR_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Vazirmatn-SemiBold.ttf");
const FONT_VAZIR_BOLD: &[u8] = include_bytes!("../assets/fonts/Vazirmatn-Bold.ttf");

static CACHED_WINDOW_ICON_RGBA: once_cell::sync::OnceCell<Option<Vec<u8>>> =
    once_cell::sync::OnceCell::new();

fn load_window_icon() -> Option<window::Icon> {
    let size = 64u32;
    let rgba = CACHED_WINDOW_ICON_RGBA
        .get_or_init(|| tray::build_app_icon_rgba(size))
        .clone()?;
    window::icon::from_rgba(rgba, size, size).ok()
}

#[cfg(windows)]
const SINGLE_INSTANCE_ADDR: &str = "127.0.0.1:47921";

#[cfg(windows)]
static SINGLE_INSTANCE_LISTENER: once_cell::sync::OnceCell<
    std::sync::Mutex<Option<std::net::TcpListener>>,
> = once_cell::sync::OnceCell::new();

#[cfg(windows)]
fn ensure_single_instance_or_wake() {
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};

    match TcpListener::bind(SINGLE_INSTANCE_ADDR) {
        Ok(listener) => {
            let _ = SINGLE_INSTANCE_LISTENER.set(std::sync::Mutex::new(Some(listener)));
        }
        Err(_) => {
            // Another instance is already running (even across UAC/Admin boundaries).
            // Signal it over loopback TCP to restore its hidden tray window, then exit.
            if let Ok(mut stream) = TcpStream::connect_timeout(
                &SINGLE_INSTANCE_ADDR.parse().unwrap(),
                Duration::from_millis(600),
            ) {
                let _ = stream.write_all(b"SHOW\n");
                let _ = stream.flush();
            }
            focus_main_window();
            std::process::exit(0);
        }
    }
}

#[cfg(windows)]
fn focus_main_window() {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
    }
    const SW_SHOW: i32 = 5;
    let title: Vec<u16> = "BterNet\0".encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn open_main_window(app: &mut App) -> Task<Message> {
    let width = if app.wants_landscape() {
        app.width_anim = 1.0;
        app.width_anim_start = None;
        WIN_W + SIDEBAR_W
    } else {
        app.width_anim = 0.0;
        app.width_anim_start = None;
        WIN_W
    };
    let (main_id, open_main) = window::open(window::Settings {
        size: Size::new(width, WIN_H),
        resizable: false,
        decorations: false,
        transparent: true,
        exit_on_close_request: false,
        icon: load_window_icon(),
        position: window::Position::Centered,
        ..Default::default()
    });
    app.main_window_id = Some(main_id);
    app.main_window_visible = true;
    open_main.map(Message::WindowOpened)
}

fn close_main_to_tray(app: &mut App) -> Task<Message> {
    if let Some(mid) = app.main_window_id {
        app.main_window_visible = false;
        window::change_mode(mid, window::Mode::Hidden)
    } else {
        Task::none()
    }
}

pub fn main() -> iced::Result {
    // Handle elevated DNS helper invocation before initializing any GUI.
    #[cfg(windows)]
    if let Some(code) = sys::dns::worker_exit_code() {
        std::process::exit(code as i32);
    }

    // Hardware-accelerated GPU rendering (wgpu/DX12) for silky-smooth zero-lag UI.
    // Prefer low-power GPU adapter to keep memory and power usage minimal.
    if std::env::var_os("WGPU_POWER_PREFERENCE").is_none() {
        std::env::set_var("WGPU_POWER_PREFERENCE", "low");
    }
    #[cfg(windows)]
    {
        let args: Vec<String> = std::env::args().collect();
        let is_replacement = args.iter().any(|a| a == "--tun-elevated" || a == "--updated");
        if is_replacement {
            sys::tun::wait_for_previous_instance();
        }
        ensure_single_instance_or_wake();
    }

    iced::daemon(window_title, update, view)
        .antialiasing(true)
        .subscription(subscription)
        .theme(|_, _| iced::Theme::Dark)
        .style(|_, _| iced::daemon::Appearance {
            background_color: iced::Color::TRANSPARENT,
            text_color: iced::Color::WHITE,
        })
        .font(FONT_VAZIR_REGULAR)
        .font(FONT_VAZIR_SEMIBOLD)
        .font(FONT_VAZIR_BOLD)
        .default_font(Font {
            family: Family::Name("Vazirmatn"),
            ..Font::DEFAULT
        })
        .run_with(|| {
            let core = CoreRuntime::init();
            let tray_icon = tray::init_tray();
            let mut app = App::new(core.clone(), tray_icon);
            let args: Vec<String> = std::env::args().collect();
            let tun_elevated = args.iter().any(|a| a == "--tun-elevated") && sys::tun::is_admin();
            let start_hidden_arg = args.iter().any(|a| a == "--minimized" || a == "--hidden");
            let just_updated = args.iter().any(|a| a == "--updated");
            if tun_elevated {
                app.tun = true;
            }
            if just_updated {
                app.show_toast(
                    format!(
                        "بروزرسانی با موفقیت انجام شد ✓ (نسخه v{})",
                        net::updater::CURRENT_VERSION
                    ),
                    false,
                );
            }
            let mut boot_tasks = vec![
                Task::perform(
                    async move { net::publicip::lookup(None).await.ok() },
                    Message::PublicIpFetched,
                ),
                update(&mut app, Message::RefreshCoreStatuses),
            ];
            if !((app.start_hidden || start_hidden_arg) && !tun_elevated) {
                boot_tasks.push(open_main_window(&mut app));
            }
            if (app.auto_connect || tun_elevated) && app.selected_config().is_some() {
                boot_tasks.push(update(&mut app, Message::TogglePower));
            }
            (app, Task::batch(boot_tasks))
        })
}

fn window_title(app: &App, id: window::Id) -> String {
    if Some(id) == app.tray_window_id {
        TRAY_WIN_TITLE.to_string()
    } else {
        "BterNet".to_string()
    }
}

fn ease_out_quint(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv * inv * inv
}

#[cfg(windows)]
fn apply_dwm_rounded_corners() {
    use std::ffi::c_void;
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
    }
    let title: Vec<u16> = "BterNet\0".encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_ROUND = 2
            let pref: u32 = 2;
            let _ = DwmSetWindowAttribute(
                hwnd,
                33,
                (&pref as *const u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg(windows)]
fn resize_window_anchored_right(logical_w: f32, logical_h: f32) -> bool {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut Rect) -> i32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
        fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    let title: Vec<u16> = "BterNet\0".encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd == 0 {
            return false;
        }
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return false;
        }
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        let phys_w = (logical_w * scale).round() as i32;
        let phys_h = (rect.bottom - rect.top).max((logical_h * scale).round() as i32);

        let mut min_x = rect.right - phys_w;
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if hmon != 0 {
            let mut mi = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: Rect { left: 0, top: 0, right: 0, bottom: 0 },
                rc_work: Rect { left: 0, top: 0, right: 0, bottom: 0 },
                dw_flags: 0,
            };
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                min_x = (rect.right - phys_w).max(mi.rc_work.left);
            }
        }
        SetWindowPos(
            hwnd,
            0,
            min_x,
            rect.top,
            phys_w,
            phys_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) != 0
    }
}

fn sanitize_ip_input(raw: &str) -> String {
    let has_colon = raw.contains(':');
    raw.chars()
        .filter(|c| {
            c.is_ascii_digit()
                || *c == '.'
                || *c == ':'
                || (has_colon && matches!(c, 'a'..='f' | 'A'..='F'))
        })
        .take(39)
        .collect()
}

fn scope_for(label: &str) -> AdapterScope {
    match label {
        "Wi-Fi" => AdapterScope::Wifi,
        "Ethernet" => AdapterScope::Ethernet,
        _ => AdapterScope::All,
    }
}

fn start_selected_connection(app: &mut App, stop_existing: bool) -> Task<Message> {
    let Some(cfg) = app.selected_config().cloned() else {
        app.tab = Tab::Configs;
        app.vpn_tab = VpnSubTab::Connections;
        app.show_add_panel = true;
        app.import_feedback = Some("ابتدا حداقل یک کانفیگ وارد کنید.".into());
        return Task::none();
    };
    let socks_port = app.socks_port.parse::<u16>().unwrap_or(10808);
    let http_port = app
        .http_proxy_enabled
        .then(|| app.http_port.parse::<u16>().unwrap_or(10809));
    let sni_profile = app.sni_spoof_on.then(|| app.active_sni_profile());
    let use_windivert_sni = sni_profile.is_some()
        && matches!(
            cfg.protocol,
            engine::Protocol::Vless | engine::Protocol::VMess | engine::Protocol::Trojan
        )
        && cfg.tls.eq_ignore_ascii_case("tls");
    // When real WinDivert SNI-Spoofing is active, keep the config's real SNI/Host intact
    // and route the outbound TCP connection through the local SNI Spoof listener (`127.0.0.1:listen_port`).
    let sni: Option<(&str, Option<&str>)> = None;
    let frag = app.tls_fragment_on.then_some((
        app.frag_packets.as_str(),
        app.frag_length.as_str(),
        app.frag_interval.as_str(),
    ));
    let core_for_avail = app.core.clone();
    let effective_pref = if app.preferred_core.is_none() && app.zurvan_fallback_to_xray {
        Some(engine::EngineId::Xray)
    } else {
        app.preferred_core
    };
    let mut chain = cfg.to_chain(
        socks_port,
        http_port,
        app.sniffing,
        &app.core_log_level,
        sni,
        frag,
        effective_pref,
        |id| core_for_avail.is_core_available(id),
    );
    if use_windivert_sni {
        if let Some(ref prof) = sni_profile {
            if let Some(link) = chain.links.last_mut() {
                link.params["addr"] = serde_json::json!("127.0.0.1");
                link.params["port"] = serde_json::json!(prof.listen_port);
            }
        }
    }
    let fallback_xray_chain = if app.preferred_core.is_none()
        && !app.zurvan_fallback_to_xray
        && chain.links.len() == 1
        && chain.links[0].engine == engine::EngineId::Zurvan
        && core_for_avail.is_core_available(engine::EngineId::Xray)
        && matches!(
            cfg.protocol,
            engine::Protocol::Vless
                | engine::Protocol::VMess
                | engine::Protocol::Trojan
                | engine::Protocol::Shadowsocks
        ) {
        let mut fb = cfg.to_chain(
            socks_port,
            http_port,
            app.sniffing,
            &app.core_log_level,
            sni,
            frag,
            Some(engine::EngineId::Xray),
            |id| core_for_avail.is_core_available(id),
        );
        if use_windivert_sni {
            if let Some(ref prof) = sni_profile {
                if let Some(link) = fb.links.last_mut() {
                    link.params["addr"] = serde_json::json!("127.0.0.1");
                    link.params["port"] = serde_json::json!(prof.listen_port);
                }
            }
        }
        if fb.links.first().map(|l| l.engine) == Some(engine::EngineId::Xray) {
            Some(fb)
        } else {
            None
        }
    } else {
        None
    };
    let sni_auto_start_task = if use_windivert_sni {
        if let Some(prof) = sni_profile {
            let already_same = app
                .sni_runtime
                .as_ref()
                .is_some_and(|r| r.is_running() && r.profile == prof);
            if !already_same {
                if let Some(old) = app.sni_runtime.take() {
                    old.stop();
                }
                let logs_sni = app.core.logs.clone();
                Some(Task::perform(
                    async move { engine::sni_spoof::start(prof, logs_sni).await },
                    Message::SniListenerStarted,
                ))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    if app.dns_tunnel_preset != DnsTunnelPreset::Default && !app.dns_tunnel_resolvers.is_empty() {
        let joined = app.dns_tunnel_resolvers.join(",");
        let sched = match app.dns_tunnel_preset {
            DnsTunnelPreset::Speed => Some("latency"),
            DnsTunnelPreset::Survival => Some("round-robin"),
            _ => None,
        };
        for link in &mut chain.links {
            if link.params.get("dnsTunnelProtocol").is_some()
                || link.params.get("dnsTunnelEngine").and_then(|v| v.as_str()) == Some("zurvan")
            {
                link.params["resolvers"] = serde_json::Value::String(joined.clone());
                if let Some(s) = sched {
                    link.params["schedule"] = serde_json::Value::String(s.into());
                }
            }
        }
    }

    let tun = app.tun;
    let proxy_mode = app.proxy_mode;
    let lan = app.lan_sharing;
    let core = app.core.clone();
    app.power = PowerState::Connecting;
    app.connect_ticks = 0;
    app.public_ip = None;
    app.conn_error = None;

    let start_task = Task::perform(
        async move {
            if stop_existing {
                let _ = sys::proxy::revert();
                let _ = core.supervisor.stop().await;
            }
            let mut endpoints = match core.supervisor.start_with_tun(chain, tun).await {
                Ok(ep) => ep,
                Err(primary_err) => {
                    if let Some(fb_chain) = fallback_xray_chain {
                        core.logs.app(
                            LogLevel::Warn,
                            format!(
                                "هسته‌ی Zurvan اجرا یا پایدار نشد ({primary_err})؛ انتقال خودکار به Xray…"
                            ),
                        );
                        let _ = core.supervisor.stop().await;
                        core.supervisor
                            .start_with_tun(fb_chain, tun)
                            .await
                            .map_err(|e| e.to_string())?
                    } else {
                        return Err(primary_err.to_string());
                    }
                }
            };
            let post_res: Result<(), String> = async {
                if !endpoints.tun_active {
                    match proxy_mode {
                        ProxyMode::Set => {
                            endpoints = core
                                .supervisor
                                .ensure_http_proxy()
                                .await
                                .map_err(|e| e.to_string())?;
                            sys::proxy::apply(ProxyMode::Set, endpoints.http_port)
                                .map_err(|e| e.to_string())?;
                        }
                        ProxyMode::Clear => {
                            let _ = sys::proxy::apply(ProxyMode::Clear, None);
                        }
                        ProxyMode::Noset => {}
                    }
                } else {
                    let _ = sys::proxy::revert();
                }
                if lan {
                    if let Ok(addrs) = core.supervisor.set_lan(true).await {
                        endpoints.lan_addresses = addrs;
                    }
                }
                Ok(())
            }
            .await;

            if let Err(err) = post_res {
                let _ = sys::proxy::revert();
                let _ = core.supervisor.stop().await;
                return Err(err);
            }
            Ok(endpoints)
        },
        Message::ConnectFinished,
    );
    if let Some(sni_t) = sni_auto_start_task {
        Task::batch([sni_t, start_task])
    } else {
        start_task
    }
}

async fn fetch_subscription_once(
    url: &str,
    socks: Option<u16>,
    system_proxy: bool,
) -> Result<(SubscriptionItem, Vec<StoredConfig>), String> {
    let body = net::subscription::fetch(url, socks, system_proxy)
        .await
        .map_err(|e| e.to_string())?;
    let items = parse_many(&body.body, Some(url));
    if items.is_empty() {
        return Err("اشتراک هیچ کانفیگ معتبری برنگرداند.".into());
    }
    let host = reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "Subscription".into());
    let sub = SubscriptionItem {
        url: url.to_owned(),
        title: body.title.filter(|t| !t.trim().is_empty()).unwrap_or(host),
        upload: body.upload,
        download: body.download,
        total: body.total,
        expire: body.expire.map(|e| e as i64),
        collapsed: true,
        auto_update_hours: None,
    };
    Ok((sub, items))
}

async fn fetch_subscription_url(
    url: String,
    socks: Option<u16>,
    mode: SubUpdateMode,
) -> Result<(SubscriptionItem, Vec<StoredConfig>), String> {
    match mode {
        SubUpdateMode::DirectOnly => fetch_subscription_once(&url, None, false).await,
        SubUpdateMode::ProxyOnly => {
            if socks.is_some() {
                fetch_subscription_once(&url, socks, false).await
            } else {
                fetch_subscription_once(&url, None, true).await.map_err(|_| {
                    "پروکسی فعالی در دسترس نیست؛ ابتدا VPN را متصل کنید.".into()
                })
            }
        }
        SubUpdateMode::DirectThenProxy => {
            match fetch_subscription_once(&url, None, false).await {
                Ok(res) => Ok(res),
                Err(direct_err) => {
                    if socks.is_some() {
                        fetch_subscription_once(&url, socks, false)
                            .await
                            .map_err(|proxy_err| format!("{direct_err} / {proxy_err}"))
                    } else {
                        fetch_subscription_once(&url, None, true)
                            .await
                            .map_err(|_| direct_err)
                    }
                }
            }
        }
    }
}

async fn measure_configs_real(
    core: CoreRuntime,
    configs: Vec<StoredConfig>,
    active_id: Option<String>,
    active_socks: Option<u16>,
    sniffing: bool,
    core_log_level: String,
    sni_spoof: Option<(String, Option<String>)>,
    tls_fragment: Option<(String, String, String)>,
    preferred_core: Option<engine::EngineId>,
) -> Vec<(String, i32)> {
    use std::sync::{Arc, Mutex};
    use engine::ports::{PortAllocator, PortWish};
    use engine::registry::Registry;
    use engine::{modifiers, EngineId, EngineSpec};
    use net::batchtest::{self, BatchItem};

    let results: Arc<Mutex<Vec<(String, i32)>>> = Arc::new(Mutex::new(Vec::new()));
    let mut xray_items: Vec<BatchItem> = Vec::new();
    let mut other_items: Vec<(String, engine::supervisor::LinkSpec)> = Vec::new();

    for cfg in configs {
        if active_id.as_deref() == Some(cfg.id.as_str()) {
            if let Some(port) = active_socks {
                let ms = net::latency::through_proxy(port, 1)
                    .await
                    .ok()
                    .and_then(|r| r.ms)
                    .map(|m| m.min(u32::from(u16::MAX)) as i32)
                    .unwrap_or(-1);
                results.lock().unwrap().push((cfg.id, ms));
                continue;
            }
        }
        let sni_ref = sni_spoof
            .as_ref()
            .map(|(h, f)| (h.as_str(), f.as_deref()));
        let frag_ref = tls_fragment
            .as_ref()
            .map(|(p, l, i)| (p.as_str(), l.as_str(), i.as_str()));
        let chain = cfg.to_chain(
            0,
            None,
            sniffing,
            &core_log_level,
            sni_ref,
            frag_ref,
            preferred_core,
            |id| core.is_core_available(id),
        );
        if chain.links.len() == 1 && chain.links[0].engine == EngineId::Xray {
            xray_items.push(BatchItem {
                id: cfg.id,
                link: chain.links.into_iter().next().unwrap(),
            });
        } else if chain.links.len() == 1 {
            other_items.push((cfg.id, chain.links.into_iter().next().unwrap()));
        } else {
            results.lock().unwrap().push((cfg.id, -1));
        }
    }

    if !xray_items.is_empty() {
        if let Ok(xray_bin) = core.binaries.require(EngineId::Xray) {
            let res_cb = results.clone();
            let on_result: batchtest::OnResult = Arc::new(move |r| {
                let ms = r
                    .ms
                    .map(|m| m.min(u32::from(u16::MAX)) as i32)
                    .unwrap_or(-1);
                res_cb.lock().unwrap().push((r.id, ms));
            });
            batchtest::run(
                xray_items,
                xray_bin,
                storage::run_dir(),
                core.logs.clone(),
                on_result,
            )
            .await;
        } else {
            let mut lock = results.lock().unwrap();
            for item in xray_items {
                lock.push((item.id, -1));
            }
        }
    }

    if !other_items.is_empty() {
        let registry = Arc::new(Registry::new());
        let alloc = Arc::new(PortAllocator::new());
        let sem = Arc::new(tokio::sync::Semaphore::new(4));
        let mut handles = Vec::with_capacity(other_items.len());
        for (id, link) in other_items {
            let registry = registry.clone();
            let alloc = alloc.clone();
            let sem = sem.clone();
            let core = core.clone();
            let results = results.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem.acquire_owned().await;
                let ms = async {
                    let eng = registry.get(link.engine)?;
                    let mut spec = EngineSpec {
                        engine: link.engine,
                        protocol: link.protocol,
                        params: link.params,
                        modifiers: link.modifiers,
                        upstream: None,
                    };
                    modifiers::apply_all(&mut spec).ok()?;
                    let ctx = engine::RunCtx {
                        binaries: core.binaries.clone(),
                        logs: core.logs.clone(),
                        run_dir: storage::run_dir(),
                    };
                    if let Err(err) = eng.preflight(&spec, &ctx).await {
                        core.logs.app(
                            LogLevel::Warn,
                            format!("تست {}: پیش‌بررسی ناموفق ({err})", link.engine.display_name()),
                        );
                        return None;
                    }
                    let lease = alloc
                        .lease(PortWish::Ephemeral, PortWish::None, PortWish::None)
                        .ok()?;
                    let rendered = match eng.build_config(&spec, &lease) {
                        Ok(r) => r,
                        Err(err) => {
                            core.logs.app(
                                LogLevel::Warn,
                                format!("تست {}: ساخت کانفیگ ناموفق ({err})", link.engine.display_name()),
                            );
                            return None;
                        }
                    };
                    let handle = match eng.start(rendered, lease, ctx.clone()).await {
                        Ok(h) => h,
                        Err(err) => {
                            core.logs.app(
                                LogLevel::Warn,
                                format!("تست {}: اجرای هسته ناموفق ({err})", link.engine.display_name()),
                            );
                            return None;
                        }
                    };
                    let port = handle.exposes.as_ref().map(|e| e.port);
                    let measured = if let Some(p) = port {
                        // DNS tunnels need a brief settle window after SOCKS bind before the
                        // first request so the UDP/Noise transport doesn't close mid-request.
                        if matches!(
                            link.protocol,
                            engine::Protocol::Dnstt
                                | engine::Protocol::VayDns
                                | engine::Protocol::Slipstream
                                | engine::Protocol::MasterDns
                        ) {
                            tokio::time::sleep(Duration::from_millis(500)).await;
                        }
                        match net::latency::through_proxy(p, 1).await {
                            Ok(r) => r.ms.map(|m| m.min(u32::from(u16::MAX)) as i32),
                            Err(err) => {
                                core.logs.app(
                                    LogLevel::Warn,
                                    format!("تست {}: خطای پینگ ({err})", link.engine.display_name()),
                                );
                                None
                            }
                        }
                    } else {
                        None
                    };
                    let _ = eng.stop(&handle, &ctx).await;
                    measured
                }
                .await
                .unwrap_or(-1);
                results.lock().unwrap().push((id, ms));
            }));
        }
        for h in handles {
            let _ = h.await;
        }
    }

    let out = results.lock().unwrap().clone();
    out
}

fn spawn_ping_single(app: &mut App, cfg: StoredConfig) -> Task<Message> {
    let id = cfg.id.clone();
    app.pinging_ids.insert(id.clone());
    let core = app.core.clone();
    let active_id = (app.power == PowerState::On)
        .then(|| app.selected_config_id.clone())
        .flatten();
    let active_socks = (app.power == PowerState::On)
        .then(|| {
            app.endpoints
                .as_ref()
                .and_then(|e| e.socks.as_ref())
                .map(|s| s.port)
        })
        .flatten();
    let sniffing = app.sniffing;
    let core_log_level = app.core_log_level.clone();
    let sni_spoof = app.sni_spoof_on.then(|| {
        let fake = (!app.sni_fake_domain.trim().is_empty()).then(|| app.sni_fake_domain.clone());
        (app.sni_host.clone(), fake)
    });
    let tls_fragment = app.tls_fragment_on.then(|| {
        (
            app.frag_packets.clone(),
            app.frag_length.clone(),
            app.frag_interval.clone(),
        )
    });
    let preferred_core = app.preferred_core;

    Task::perform(
        async move {
            let res = measure_configs_real(
                core,
                vec![cfg],
                active_id,
                active_socks,
                sniffing,
                core_log_level,
                sni_spoof,
                tls_fragment,
                preferred_core,
            )
            .await;
            let ms = res.into_iter().next().map(|(_, m)| m).unwrap_or(-1);
            (id, ms)
        },
        |(id, ms)| Message::PingOneDone(id, ms),
    )
}

fn dispatch_next_ping_chunk(app: &mut App) -> Task<Message> {
    const CHUNK_SIZE: usize = 4;
    let mut batch: Vec<StoredConfig> = Vec::with_capacity(CHUNK_SIZE);
    while batch.len() < CHUNK_SIZE && !app.ping_queue.is_empty() {
        let next_id = app.ping_queue.remove(0);
        if let Some(cfg) = app.configs.iter().find(|c| c.id == next_id).cloned() {
            app.pinging_ids.insert(next_id);
            batch.push(cfg);
        }
    }
    if batch.is_empty() {
        app.testing_all = false;
        return Task::none();
    }

    let run_id = app.ping_run_id;
    let core = app.core.clone();
    let active_id = (app.power == PowerState::On)
        .then(|| app.selected_config_id.clone())
        .flatten();
    let active_socks = (app.power == PowerState::On)
        .then(|| {
            app.endpoints
                .as_ref()
                .and_then(|e| e.socks.as_ref())
                .map(|s| s.port)
        })
        .flatten();
    let sniffing = app.sniffing;
    let core_log_level = app.core_log_level.clone();
    let sni_spoof = app.sni_spoof_on.then(|| {
        let fake = (!app.sni_fake_domain.trim().is_empty()).then(|| app.sni_fake_domain.clone());
        (app.sni_host.clone(), fake)
    });
    let tls_fragment = app.tls_fragment_on.then(|| {
        (
            app.frag_packets.clone(),
            app.frag_length.clone(),
            app.frag_interval.clone(),
        )
    });
    let preferred_core = app.preferred_core;

    Task::perform(
        async move {
            let res = measure_configs_real(
                core,
                batch,
                active_id,
                active_socks,
                sniffing,
                core_log_level,
                sni_spoof,
                tls_fragment,
                preferred_core,
            )
            .await;
            (run_id, res)
        },
        |(run_id, res)| Message::TestChunkDone(run_id, res),
    )
}

fn start_ping_batch(app: &mut App, ids: Vec<String>) -> Task<Message> {
    if app.testing_all {
        app.ping_run_id = app.ping_run_id.wrapping_add(1);
        app.testing_all = false;
        app.ping_queue.clear();
        app.pinging_ids.clear();
        app.ping_done = 0;
        app.ping_total = 0;
        return Task::none();
    }
    if ids.is_empty() {
        return Task::none();
    }
    app.ping_run_id = app.ping_run_id.wrapping_add(1);
    app.testing_all = true;
    app.ping_total = ids.len();
    app.ping_done = 0;
    app.ping_ticks = 0;
    app.ping_queue = ids;
    dispatch_next_ping_chunk(app)
}

fn handle_tray_cmd(app: &mut App, cmd: TrayCmd) -> Task<Message> {
    match cmd {
        TrayCmd::ShowWindow => update(app, Message::TrayOpenMainWindow),
        TrayCmd::TogglePopup(x, y) => {
            if let Some(tid) = app.tray_window_id.take() {
                window::close(tid)
            } else {
                let h = tray::popup_height_for(TrayPage::Main);
                let pos = tray::compute_popup_position(TRAY_WIN_W, h, x, y);
                app.tray_page = TrayPage::Main;
                app.tray_search.clear();
                app.tray_opened_at = Some(Instant::now());
                let (tid, open_task) = window::open(window::Settings {
                    size: Size::new(TRAY_WIN_W, h),
                    position: window::Position::Specific(pos),
                    resizable: false,
                    decorations: false,
                    transparent: true,
                    level: window::Level::AlwaysOnTop,
                    exit_on_close_request: false,
                    ..Default::default()
                });
                app.tray_window_id = Some(tid);
                open_task.map(Message::WindowOpened)
            }
        }
    }
}

fn tray_event_subscription() -> iced::futures::stream::BoxStream<'static, Message> {
    use iced::futures::{SinkExt, StreamExt};
    iced::stream::channel(16, |mut output| async move {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<TrayCmd>();
        #[cfg(windows)]
        {
            if let Some(lock) = SINGLE_INSTANCE_LISTENER.get() {
                if let Some(listener) = lock.lock().ok().and_then(|mut g| g.take()) {
                    let tx_wake = tx.clone();
                    std::thread::spawn(move || {
                        for conn in listener.incoming() {
                            if let Ok(_stream) = conn {
                                if tx_wake.send(TrayCmd::ShowWindow).is_err() {
                                    break;
                                }
                            }
                        }
                    });
                }
            }
        }
        std::thread::spawn(move || {
            let receiver = tray_icon::TrayIconEvent::receiver();
            while let Ok(ev) = receiver.recv() {
                if let Some(cmd) = tray::event_to_cmd(ev) {
                    if tx.send(cmd).is_err() {
                        break;
                    }
                }
            }
        });
        while let Some(cmd) = rx.recv().await {
            if output.send(Message::TrayCommand(cmd)).await.is_err() {
                break;
            }
        }
    })
    .boxed()
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    match message {
        Message::WindowOpened(id) => {
            #[cfg(windows)]
            {
                if Some(id) == app.tray_window_id {
                    tray::style_tray_popup_window();
                } else if Some(id) == app.main_window_id {
                    apply_dwm_rounded_corners();
                }
            }
            let _ = id;
        }
        Message::WindowEvent(id, ev) => {
            if Some(id) == app.tray_window_id {
                match ev {
                    window::Event::Unfocused => {
                        let grace_passed = app
                            .tray_opened_at
                            .map(|t| t.elapsed() > Duration::from_millis(260))
                            .unwrap_or(true);
                        if grace_passed {
                            app.tray_window_id = None;
                            return window::close(id);
                        }
                    }
                    window::Event::Closed => {
                        app.tray_window_id = None;
                    }
                    _ => {}
                }
            } else if Some(id) == app.main_window_id {
                match ev {
                    window::Event::CloseRequested => {
                        return update(app, Message::RequestClose);
                    }
                    window::Event::Closed => {
                        app.main_window_id = None;
                        app.main_window_visible = false;
                    }
                    _ => {}
                }
            }
        }
        Message::TrayEscape => {
            if app.tray_page != TrayPage::Main {
                app.tray_page = TrayPage::Main;
                if let Some(tid) = app.tray_window_id {
                    let h = tray::popup_height_for(TrayPage::Main);
                    tray::resize_tray_popup_anchored_bottom(TRAY_WIN_W, h);
                    return window::resize(tid, Size::new(TRAY_WIN_W, h));
                }
            } else if let Some(tid) = app.tray_window_id.take() {
                return window::close(tid);
            }
        }
        Message::TrayOpenMainWindow => {
            let mut tasks = Vec::new();
            if let Some(tid) = app.tray_window_id.take() {
                tasks.push(window::close(tid));
            }
            if let Some(mid) = app.main_window_id {
                app.main_window_visible = true;
                #[cfg(windows)]
                focus_main_window();
                tasks.push(Task::batch([
                    window::change_mode(mid, window::Mode::Windowed),
                    window::minimize(mid, false),
                    window::gain_focus(mid),
                ]));
            } else {
                tasks.push(open_main_window(app));
            }
            return Task::batch(tasks);
        }
        Message::TraySetPage(page) => {
            app.tray_page = page;
            app.tray_search.clear();
            if let Some(tid) = app.tray_window_id {
                let h = tray::popup_height_for(page);
                tray::resize_tray_popup_anchored_bottom(TRAY_WIN_W, h);
                return window::resize(tid, Size::new(TRAY_WIN_W, h));
            }
        }
        Message::TraySearchChanged(q) => {
            app.tray_search = q;
        }
        Message::TrayApplyDns(d1, d2) => {
            app.dns_d1 = d1;
            app.dns_d2 = d2;
            app.tray_page = TrayPage::Main;
            let apply_task = update(app, Message::ApplyDns);
            if let Some(tid) = app.tray_window_id {
                let h = tray::popup_height_for(TrayPage::Main);
                tray::resize_tray_popup_anchored_bottom(TRAY_WIN_W, h);
                return Task::batch([window::resize(tid, Size::new(TRAY_WIN_W, h)), apply_task]);
            }
            return apply_task;
        }
        Message::DragWindow => {
            if let Some(mid) = app.main_window_id {
                return window::drag(mid);
            }
        }
        Message::MinimizeWindow => {
            if app.minimize_to_tray {
                return close_main_to_tray(app);
            }
            if let Some(mid) = app.main_window_id {
                return window::minimize(mid, true);
            }
        }
        Message::RequestClose => match app.close_behavior {
            CloseBehavior::Ask => app.close_dialog_open = true,
            CloseBehavior::Tray => return update(app, Message::HideToTray),
            CloseBehavior::Quit => return update(app, Message::QuitApp),
        },
        Message::CancelCloseDialog => {
            app.close_dialog_open = false;
        }
        Message::HideToTray => {
            app.close_dialog_open = false;
            return close_main_to_tray(app);
        }
        Message::QuitApp => {
            app.close_dialog_open = false;
            let close_tray = app.tray_window_id.take().map(window::close).unwrap_or_else(Task::none);
            let core = app.core.clone();
            return Task::batch([
                close_tray,
                Task::perform(
                    async move {
                        core.shutdown().await;
                    },
                    |_| Message::ShutdownDone,
                ),
            ]);
        }
        Message::ShutdownDone => return iced::exit(),
        Message::TrayCommand(cmd) => return handle_tray_cmd(app, cmd),
        Message::TrayPollTick => {
            let cmds = tray::poll_events();
            if !cmds.is_empty() {
                let tasks: Vec<_> = cmds.into_iter().map(|c| handle_tray_cmd(app, c)).collect();
                return Task::batch(tasks);
            }
        }

        Message::SelectTab(tab) => {
            app.tab = tab;
            app.proxy_menu_open = false;
            app.logs_open = false;
            app.server_picker_open = false;
            if tab != Tab::Home {
                app.sidebar_was_picker = false;
            }
            if tab != Tab::Settings {
                app.settings_section = None;
            }
        }
        Message::SelectVpnTab(sub) => {
            app.tab = Tab::Configs;
            app.vpn_tab = sub;
            app.settings_section = None;
            app.server_picker_open = false;
            app.sidebar_was_picker = false;
            if sub == VpnSubTab::Dns {
                let scope = scope_for(app.dns_scope);
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            sys::dns::current(scope).unwrap_or_default()
                        })
                        .await
                        .unwrap_or_default()
                    },
                    Message::DnsLoaded,
                );
            }
        }
        Message::OpenSettingsSection(sec) => {
            app.settings_section = sec;
            if sec == Some(state::SettingsSection::Methods) && app.core_statuses.is_empty() {
                return update(app, Message::RefreshCoreStatuses);
            }
        }
        Message::ToggleSettingsSection(sec) => {
            if app.settings_section == Some(sec) {
                app.settings_section = None;
            } else {
                app.settings_section = Some(sec);
                if sec == state::SettingsSection::Methods && app.core_statuses.is_empty() {
                    return update(app, Message::RefreshCoreStatuses);
                }
            }
        }
        Message::SettingsQueryChanged(q) => app.settings_query = q,
        Message::ToggleServerPicker(open) => {
            app.server_picker_open = open;
            if open {
                app.sidebar_was_picker = true;
            }
        }
        Message::WidthAnimTick => {
            let target = if app.wants_landscape() { 1.0 } else { 0.0 };
            if (app.width_anim_to - target).abs() > 0.001 || app.width_anim_start.is_none() {
                app.width_anim_from = app.width_anim;
                app.width_anim_to = target;
                app.width_anim_start = Some(Instant::now());
            }
            let elapsed = app
                .width_anim_start
                .map(|s| s.elapsed().as_secs_f32())
                .unwrap_or(1.0);
            let duration = 0.24_f32;
            let progress = (elapsed / duration).clamp(0.0, 1.0);
            let eased = ease_out_quint(progress);
            app.width_anim = app.width_anim_from + (app.width_anim_to - app.width_anim_from) * eased;
            if progress >= 1.0 {
                app.width_anim = target;
                app.width_anim_start = None;
                if target <= 0.001 {
                    app.sidebar_was_picker = false;
                }
            }
            let width = (WIN_W + SIDEBAR_W * app.width_anim).round();
            #[cfg(windows)]
            let _ = resize_window_anchored_right(width, WIN_H);
            if let Some(mid) = app.main_window_id {
                return window::resize(mid, Size::new(width, WIN_H));
            }
        }
        Message::ToggleLogs(open) => {
            app.logs_open = open;
            if open {
                app.logs = app.core.logs.snapshot();
            }
        }
        Message::ClearLogs => {
            app.core.logs.clear();
            app.logs.clear();
        }
        Message::CopyLogs => {
            let text = app
                .logs
                .iter()
                .map(|l| format!("[{}] {}", l.tag, l.text))
                .collect::<Vec<_>>()
                .join("\n");
            let _ = clipboard_win::set_clipboard_string(&text);
            app.copied_key = Some("logs".into());
            app.copied_ticks = 3;
        }
        Message::CopyText(key, val) => {
            let _ = clipboard_win::set_clipboard_string(&val);
            app.copied_key = Some(key);
            app.copied_ticks = 3;
        }

        // --- REAL CONNECTION ---
        Message::TogglePower => {
            app.proxy_menu_open = false;
            app.conn_error = None;
            match app.power {
                PowerState::Off => {
                    app.reconnect_attempts = 0;
                    return start_selected_connection(app, false);
                }
                PowerState::On | PowerState::Connecting => {
                    app.reconnect_attempts = 0;
                    let core = app.core.clone();
                    app.power = PowerState::Connecting;
                    return Task::perform(
                        async move {
                            let _ = sys::proxy::revert();
                            core.supervisor.stop().await.map_err(|e| e.to_string())
                        },
                        Message::DisconnectFinished,
                    );
                }
            }
        }
        Message::ConnectFinished(result) => {
            app.logs = app.core.logs.snapshot();
            match result {
                Ok(endpoints) => {
                    let socks = endpoints.socks.as_ref().map(|s| s.port);
                    app.endpoints = Some(endpoints);
                    app.power = PowerState::On;
                    app.conn_error = None;
                    app.reconnect_attempts = 0;
                    app.prev_traffic = None;
                    let mut tasks = vec![Task::perform(
                        async move { net::publicip::lookup(socks).await.ok() },
                        Message::PublicIpFetched,
                    )];
                    if let (Some(port), Some(sel_id)) = (socks, app.selected_config().map(|c| c.id.clone())) {
                        app.pinging_ids.insert(sel_id.clone());
                        tasks.push(Task::perform(
                            async move {
                                let ms = net::latency::through_proxy(port, 1)
                                    .await
                                    .ok()
                                    .and_then(|r| r.ms)
                                    .map(|m| m.min(u32::from(u16::MAX)) as i32)
                                    .unwrap_or(-1);
                                (sel_id, ms)
                            },
                            |(id, ms)| Message::PingOneDone(id, ms),
                        ));
                    }
                    return Task::batch(tasks);
                }
                Err(err) => {
                    app.power = PowerState::Off;
                    app.endpoints = None;
                    app.conn_error = Some(err);
                }
            }
        }
        Message::DisconnectFinished(_) => {
            app.power = PowerState::Off;
            app.endpoints = None;
            app.traffic = Default::default();
            app.prev_traffic = None;
            app.down_bps = 0.0;
            app.up_bps = 0.0;
            app.logs = app.core.logs.snapshot();
            return Task::perform(
                async move { net::publicip::lookup(None).await.ok() },
                Message::PublicIpFetched,
            );
        }
        Message::CoreExited(engine) => {
            if app.power != PowerState::On {
                return Task::none();
            }
            let _ = sys::proxy::revert();
            app.power = PowerState::Off;
            app.endpoints = None;
            app.traffic = Default::default();
            app.prev_traffic = None;
            app.down_bps = 0.0;
            app.up_bps = 0.0;
            app.logs = app.core.logs.snapshot();
            if engine == engine::EngineId::Zurvan
                && app.preferred_core.is_none()
                && !app.zurvan_fallback_to_xray
                && app.core.is_core_available(engine::EngineId::Xray)
                && app.selected_config().is_some()
            {
                app.zurvan_fallback_to_xray = true;
                app.core.logs.app(
                    LogLevel::Warn,
                    "هسته‌ی Zurvan ناپایدار بود؛ انتقال خودکار به هسته‌ی Xray…",
                );
                app.show_toast("Zurvan ناپایدار بود؛ انتقال خودکار به Xray…", false);
                return start_selected_connection(app, false);
            }
            if app.auto_reconnect && app.reconnect_attempts < 3 && app.selected_config().is_some() {
                app.reconnect_attempts += 1;
                app.core.logs.app(
                    LogLevel::Warn,
                    format!(
                        "هسته‌ی {} متوقف شد؛ تلاش برای اتصال مجدد ({}/3)…",
                        engine.display_name(),
                        app.reconnect_attempts
                    ),
                );
                return start_selected_connection(app, false);
            }
            app.conn_error = Some(format!(
                "هسته‌ی {} به‌طور غیرمنتظره متوقف شد.",
                engine.display_name()
            ));
            return Task::perform(
                async move { net::publicip::lookup(None).await.ok() },
                Message::PublicIpFetched,
            );
        }
        Message::ToggleProxyMenu => app.proxy_menu_open = !app.proxy_menu_open,
        Message::SetProxyMode(mode) => {
            app.proxy_mode = mode;
            app.proxy_menu_open = false;
            app.save_settings();
            if app.power == PowerState::On && !app.endpoints.as_ref().is_some_and(|e| e.tun_active) {
                let core = app.core.clone();
                return Task::perform(
                    async move {
                        match mode {
                            ProxyMode::Set => {
                                let ep = core
                                    .supervisor
                                    .ensure_http_proxy()
                                    .await
                                    .map_err(|e| e.to_string())?;
                                sys::proxy::apply(ProxyMode::Set, ep.http_port)
                                    .map_err(|e| e.to_string())?;
                                Ok(Some(ep))
                            }
                            ProxyMode::Clear => {
                                sys::proxy::apply(ProxyMode::Clear, None)
                                    .map_err(|e| e.to_string())?;
                                Ok(None)
                            }
                            ProxyMode::Noset => {
                                sys::proxy::revert().map_err(|e| e.to_string())?;
                                Ok(None)
                            }
                        }
                    },
                    Message::ProxyResult,
                );
            }
        }
        Message::ProxyResult(res) => match res {
            Ok(Some(ep)) => {
                app.endpoints = Some(ep);
                app.conn_error = None;
            }
            Ok(None) => {
                app.conn_error = None;
            }
            Err(err) => {
                app.conn_error = Some(err);
            }
        },
        Message::ToggleTun => {
            if !sys::tun::is_admin() {
                let core = app.core.clone();
                let was_running = app.power != PowerState::Off;
                return Task::perform(
                    async move {
                        if was_running {
                            let _ = sys::proxy::revert();
                            let _ = core.supervisor.stop().await;
                        }
                        sys::tun::request_elevation(None).map_err(|e| e.to_string())
                    },
                    Message::TunElevateResult,
                );
            }
            let next = !app.tun;
            app.tun = next;
            if app.power == PowerState::On {
                let core = app.core.clone();
                let proxy_mode = app.proxy_mode;
                return Task::perform(
                    async move {
                        if next {
                            let _ = sys::proxy::revert();
                        }
                        let mut ep = core
                            .supervisor
                            .set_tun(next)
                            .await
                            .map_err(|e| e.to_string())?;
                        if !next && proxy_mode == ProxyMode::Set {
                            ep = core
                                .supervisor
                                .ensure_http_proxy()
                                .await
                                .map_err(|e| e.to_string())?;
                            sys::proxy::apply(ProxyMode::Set, ep.http_port)
                                .map_err(|e| e.to_string())?;
                        }
                        Ok(ep)
                    },
                    Message::TunResult,
                );
            }
        }
        Message::TunElevateResult(res) => {
            if let Err(err) = res {
                app.conn_error = Some(err);
            }
        }
        Message::TunResult(res) => match res {
            Ok(ep) => {
                app.tun = ep.tun_active;
                app.endpoints = Some(ep);
                app.conn_error = None;
            }
            Err(err) => {
                app.tun = false;
                app.conn_error = Some(err);
            }
        },
        Message::ToggleIpMask => app.ip_masked = !app.ip_masked,
        Message::PublicIpFetched(ip) => app.public_ip = ip,
        Message::PingSelected => {
            if let Some(cfg) = app.selected_config().cloned() {
                return spawn_ping_single(app, cfg);
            }
        }
        Message::PingOneDone(id, ms) => {
            app.pinging_ids.remove(&id);
            if let Some(cfg) = app.configs.iter_mut().find(|c| c.id == id) {
                cfg.ping_ms = Some(ms);
            }
            app.save_configs();
        }
        Message::StatsTick => {
            if app.testing_all
                || !app.pinging_ids.is_empty()
                || app.speed_phase == SpeedPhase::Running
            {
                app.ping_ticks = app.ping_ticks.wrapping_add(1);
            }
            if app.copied_ticks > 0 {
                app.copied_ticks -= 1;
                if app.copied_ticks == 0 {
                    app.copied_key = None;
                }
            }
            if app.toast_ticks > 0 {
                app.toast_ticks -= 1;
                if app.toast_ticks == 0 {
                    app.toast_msg = None;
                }
            }
            if app.logs_open {
                app.logs = app.core.logs.snapshot();
            }
            if app.power == PowerState::Connecting {
                app.connect_ticks = app.connect_ticks.wrapping_add(1);
                return Task::none();
            }
            // Periodic auto-subscription refresh
            let mut tasks = Vec::new();
            if app.auto_sub && !app.subscriptions.is_empty() && !app.game_mode {
                let interval_secs = app
                    .sub_hours
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(6)
                    .clamp(1, 720)
                    * 3600;
                app.sub_tick_secs = app.sub_tick_secs.saturating_add(1);
                if app.sub_tick_secs >= interval_secs {
                    app.sub_tick_secs = 0;
                    tasks.push(update(app, Message::RefreshAllSubscriptions));
                }
            }
            if app.power == PowerState::On {
                let core = app.core.clone();
                let fetch_stats = !app.game_mode;
                tasks.push(Task::perform(
                    async move {
                        if let Some(exited) = core.supervisor.detect_core_exit().await {
                            return Err(exited);
                        }
                        if fetch_stats {
                            Ok(core.supervisor.stats().await.ok())
                        } else {
                            Ok(None)
                        }
                    },
                    |res| match res {
                        Ok(stats) => Message::StatsFetched(stats),
                        Err(engine) => Message::CoreExited(engine),
                    },
                ));
            }
            if !tasks.is_empty() {
                return Task::batch(tasks);
            }
        }
        Message::StatsFetched(Some(stats)) => {
            let now = Instant::now();
            if let Some((prev, prev_time)) = app.prev_traffic {
                let dt = now.duration_since(prev_time).as_secs_f64();
                if dt > 0.05 {
                    app.down_bps = stats.down_bytes.saturating_sub(prev.down_bytes) as f64 / dt;
                    app.up_bps = stats.up_bytes.saturating_sub(prev.up_bytes) as f64 / dt;
                }
            }
            app.prev_traffic = Some((stats, now));
            app.traffic = stats;
        }
        Message::StatsFetched(None) => {}

        // --- CONFIGS, SUBSCRIPTIONS & ALL 20 PROTOCOLS ---
        Message::ToggleAddMenu => {
            app.show_add_menu = !app.show_add_menu;
            app.open_sub_menu_url = None;
            app.open_sub_update_menu = None;
        }
        Message::CloseAddMenu => {
            app.show_add_menu = false;
        }
        Message::ToggleSubMenu(url) => {
            app.open_sub_menu_url = url;
            app.open_sub_update_menu = None;
            app.show_add_menu = false;
        }
        Message::OpenSubUpdateMenu(target) => {
            app.open_sub_update_menu = target;
            app.open_sub_menu_url = None;
            app.show_add_menu = false;
        }
        Message::CopySubLink(url) => {
            app.open_sub_menu_url = None;
            let _ = clipboard_win::set_clipboard_string(&url);
            app.show_toast("لینک اشتراک کپی شد.", false);
        }
        Message::ShowSubQr(title, url) => {
            app.open_sub_menu_url = None;
            if let Some(matrix) = qr::encode(&url) {
                app.qr_modal = Some((title, url, matrix));
            } else {
                app.show_toast("لینک برای ساخت QR کد بیش از حد طولانی است.", true);
            }
        }
        Message::CloseSubQr => {
            app.qr_modal = None;
        }
        Message::ImportFromClipboard => {
            app.show_add_menu = false;
            match clipboard_win::get_clipboard_string() {
                Ok(text) if !text.trim().is_empty() => {
                    app.paste_input = text;
                    return update(app, Message::ImportPaste);
                }
                _ => {
                    app.show_toast("کلیپ‌بورد خالی است.", true);
                }
            }
        }
        Message::ImportFromFile => {
            app.show_add_menu = false;
            #[cfg(windows)]
            {
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(|| {
                            use std::os::windows::process::CommandExt;
                            let script = "Add-Type -AssemblyName System.Windows.Forms; \
                                $d = New-Object System.Windows.Forms.OpenFileDialog; \
                                $d.Filter = 'Configs (*.json;*.conf;*.ovpn;*.txt)|*.json;*.conf;*.ovpn;*.txt|All (*.*)|*.*'; \
                                if ($d.ShowDialog() -eq 'OK') { Write-Output $d.FileName }";
                            let out = std::process::Command::new("powershell")
                                .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
                                .creation_flags(0x0800_0000)
                                .output()
                                .ok()?;
                            let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                            if path.is_empty() {
                                return None;
                            }
                            std::fs::read_to_string(&path).ok()
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    Message::FileImportPicked,
                );
            }
        }
        Message::FileImportPicked(content) => {
            if let Some(text) = content {
                app.paste_input = text;
                return update(app, Message::ImportPaste);
            }
        }
        Message::OpenSubPaste => {
            app.show_add_menu = false;
            app.show_add_panel = true;
            app.show_protocol_picker = false;
        }
        Message::ToggleProtocolPicker => {
            app.show_add_menu = false;
            app.open_sub_menu_url = None;
            app.open_sub_update_menu = None;
            app.show_protocol_picker = !app.show_protocol_picker;
            app.show_add_panel = false;
        }
        Message::CloseProtocolPicker => {
            app.show_protocol_picker = false;
        }
        Message::ToggleManualGroup => app.manual_collapsed = !app.manual_collapsed,
        Message::ToggleSubGroup(url) => {
            if let Some(sub) = app.subscriptions.iter_mut().find(|s| s.url == url) {
                sub.collapsed = !sub.collapsed;
            }
        }
        Message::RefreshSubscription(url) => {
            return update(
                app,
                Message::RefreshSubscriptionMode(url, SubUpdateMode::DirectThenProxy),
            );
        }
        Message::RefreshSubscriptionMode(url, mode) => {
            app.open_sub_menu_url = None;
            app.open_sub_update_menu = None;
            if app.import_busy {
                return Task::none();
            }
            app.import_busy = true;
            let label = match mode {
                SubUpdateMode::DirectOnly => "در حال بروزرسانی بدون پروکسی…",
                SubUpdateMode::ProxyOnly => "در حال بروزرسانی با پروکسی…",
                SubUpdateMode::DirectThenProxy => "در حال بروزرسانی اشتراک…",
            };
            app.show_toast(label, false);
            let socks = app
                .endpoints
                .as_ref()
                .and_then(|e| e.socks.as_ref())
                .map(|s| s.port);
            return Task::perform(
                fetch_subscription_url(url, socks, mode),
                Message::SubscriptionFetched,
            );
        }
        Message::RemoveSubscription(url) => {
            app.open_sub_menu_url = None;
            app.subscriptions.retain(|s| s.url != url);
            app.configs.retain(|c| c.sub_url.as_deref() != Some(url.as_str()));
            app.save_configs();
        }
        Message::ToggleServerSearch => {
            app.server_search_open = !app.server_search_open;
            if !app.server_search_open {
                app.server_search.clear();
            }
        }
        Message::ServerSearchChanged(q) => app.server_search = q,
        Message::ConnectBestRoute => {
            if app.configs.is_empty() {
                app.server_picker_open = false;
                app.tab = Tab::Configs;
                app.show_add_panel = true;
                return Task::none();
            }
            if let Some(best) = app
                .configs
                .iter()
                .filter_map(|c| c.ping_ms.filter(|&m| m >= 0).map(|m| (m, c.id.clone())))
                .min_by_key(|(m, _)| *m)
                .map(|(_, id)| id)
            {
                let changed = app.selected_config_id.as_deref() != Some(best.as_str());
                app.selected_config_id = Some(best);
                app.save_configs();
                if app.power == PowerState::Off {
                    return start_selected_connection(app, false);
                } else if app.power == PowerState::On && changed {
                    return start_selected_connection(app, true);
                }
            } else {
                return update(app, Message::TestAllConfigs);
            }
        }
        Message::RefreshAllSubscriptions => {
            return update(
                app,
                Message::RefreshAllSubscriptionsMode(SubUpdateMode::DirectThenProxy),
            );
        }
        Message::RefreshAllSubscriptionsMode(mode) => {
            app.open_sub_update_menu = None;
            if app.import_busy || app.subscriptions.is_empty() {
                return Task::none();
            }
            app.import_busy = true;
            app.import_feedback = Some("در حال به‌روزرسانی همه‌ی اشتراک‌ها…".into());
            let label = match mode {
                SubUpdateMode::DirectOnly => "در حال بروزرسانی همه (بدون پروکسی)…",
                SubUpdateMode::ProxyOnly => "در حال بروزرسانی همه (با پروکسی)…",
                SubUpdateMode::DirectThenProxy => "در حال بروزرسانی همه‌ی اشتراک‌ها…",
            };
            app.show_toast(label, false);
            let urls: Vec<String> = app.subscriptions.iter().map(|s| s.url.clone()).collect();
            let socks = app
                .endpoints
                .as_ref()
                .and_then(|e| e.socks.as_ref())
                .map(|s| s.port);
            return Task::perform(
                async move {
                    let mut handles = Vec::with_capacity(urls.len());
                    for url in urls {
                        handles.push(tokio::spawn(fetch_subscription_url(url, socks, mode)));
                    }
                    let mut results = Vec::new();
                    for h in handles {
                        if let Ok(res) = h.await {
                            results.push(res);
                        }
                    }
                    results
                },
                Message::SubscriptionsBatchFetched,
            );
        }
        Message::ShortcutCopyConfigs => {
            if app.manual_proto.is_some()
                || app.show_add_panel
                || app.editing_sub_url.is_some()
                || app.show_protocol_picker
                || app.qr_modal.is_some()
            {
                return Task::none();
            }
            let links: Vec<String> = if !app.selected_config_ids.is_empty() {
                app.configs
                    .iter()
                    .filter(|c| app.selected_config_ids.contains(&c.id))
                    .map(|c| c.to_share_link())
                    .collect()
            } else if let Some(cfg) = app.selected_config() {
                vec![cfg.to_share_link()]
            } else {
                Vec::new()
            };
            if links.is_empty() {
                app.show_toast("کانفیگی برای کپی انتخاب نشده است.", true);
            } else {
                let count = links.len();
                let joined = links.join("\n");
                let _ = clipboard_win::set_clipboard_string(&joined);
                if count == 1 {
                    app.show_toast("لینک کانفیگ کپی شد.", false);
                } else {
                    app.show_toast(format!("{count} کانفیگ کپی شد."), false);
                }
            }
        }
        Message::ShortcutPasteConfigs => {
            if app.manual_proto.is_some()
                || app.show_add_panel
                || app.editing_sub_url.is_some()
                || app.show_protocol_picker
                || app.qr_modal.is_some()
            {
                return Task::none();
            }
            return update(app, Message::ImportFromClipboard);
        }
        Message::ShortcutPingConfigs => {
            if app.manual_proto.is_some()
                || app.show_add_panel
                || app.editing_sub_url.is_some()
                || app.show_protocol_picker
                || app.qr_modal.is_some()
            {
                return Task::none();
            }
            if !app.selected_config_ids.is_empty() {
                let ids: Vec<String> = app
                    .configs
                    .iter()
                    .filter(|c| app.selected_config_ids.contains(&c.id))
                    .map(|c| c.id.clone())
                    .collect();
                if !ids.is_empty() {
                    return start_ping_batch(app, ids);
                }
            } else if let Some(cfg) = app.selected_config().cloned() {
                return spawn_ping_single(app, cfg);
            }
        }
        Message::ShortcutSelectAllConfigs => {
            if app.manual_proto.is_some()
                || app.show_add_panel
                || app.editing_sub_url.is_some()
                || app.show_protocol_picker
                || app.qr_modal.is_some()
                || app.configs.is_empty()
            {
                return Task::none();
            }
            if app.selected_config_ids.len() == app.configs.len() {
                app.selected_config_ids.clear();
            } else {
                app.selected_config_ids = app.configs.iter().map(|c| c.id.clone()).collect();
                let n = app.selected_config_ids.len();
                app.show_toast(format!("{n} کانفیگ انتخاب شد (Ctrl+C کپی · Ctrl+T پینگ · Del حذف)"), false);
            }
        }
        Message::ShortcutDeleteSelectedConfigs => {
            if !app.selected_config_ids.is_empty() {
                let to_remove = std::mem::take(&mut app.selected_config_ids);
                let count = to_remove.len();
                app.configs.retain(|c| !to_remove.contains(&c.id));
                if let Some(sel) = &app.selected_config_id {
                    if !app.configs.iter().any(|c| &c.id == sel) {
                        app.selected_config_id = app.configs.first().map(|c| c.id.clone());
                    }
                }
                app.save_configs();
                app.show_toast(format!("{count} کانفیگ حذف شد."), false);
            }
        }
        Message::ClearMultiSelect => {
            app.selected_config_ids.clear();
        }
        Message::CloseActivePopup => {
            if app.qr_modal.is_some() {
                app.qr_modal = None;
            } else if app.show_protocol_picker {
                app.show_protocol_picker = false;
            } else if app.open_sub_menu_url.is_some() {
                app.open_sub_menu_url = None;
            } else if app.open_sub_update_menu.is_some() {
                app.open_sub_update_menu = None;
            } else if app.show_add_menu {
                app.show_add_menu = false;
            } else if !app.selected_config_ids.is_empty() {
                app.selected_config_ids.clear();
            }
        }
        Message::RemoveManualConfigs => {
            app.configs.retain(|c| c.sub_url.is_some());
            if let Some(sel) = &app.selected_config_id {
                if !app.configs.iter().any(|c| &c.id == sel) {
                    app.selected_config_id = app.configs.first().map(|c| c.id.clone());
                }
            }
            app.save_configs();
        }
        Message::StartEditSubUrl(url) => {
            app.open_sub_menu_url = None;
            if let Some(sub) = app.subscriptions.iter().find(|s| s.url == url) {
                app.editing_sub_title = sub.title.clone();
                app.editing_sub_hours = sub
                    .auto_update_hours
                    .map(|h| h.to_string())
                    .unwrap_or_else(|| app.sub_hours.clone());
            } else {
                app.editing_sub_title.clear();
                app.editing_sub_hours = app.sub_hours.clone();
            }
            app.editing_sub_url = Some(url.clone());
            app.editing_sub_draft = url;
        }
        Message::EditSubTitleChanged(v) => app.editing_sub_title = v,
        Message::EditSubDraftChanged(v) => app.editing_sub_draft = v,
        Message::EditSubHoursChanged(v) => app.editing_sub_hours = v,
        Message::CancelEditSubUrl => {
            app.editing_sub_url = None;
            app.editing_sub_title.clear();
            app.editing_sub_draft.clear();
            app.editing_sub_hours.clear();
        }
        Message::SaveSubUrl => {
            if let Some(old_url) = app.editing_sub_url.take() {
                let new_url = app.editing_sub_draft.trim().to_owned();
                let new_title = app.editing_sub_title.trim().to_owned();
                let new_hours = app.editing_sub_hours.trim().parse::<u32>().ok().map(|h| h.clamp(1, 720));
                app.editing_sub_title.clear();
                app.editing_sub_draft.clear();
                app.editing_sub_hours.clear();

                let target_url = if new_url.is_empty() { old_url.clone() } else { new_url };
                let url_changed = target_url != old_url;
                if let Some(sub) = app.subscriptions.iter_mut().find(|s| s.url == old_url) {
                    sub.url = target_url.clone();
                    if !new_title.is_empty() {
                        sub.title = new_title;
                    }
                    sub.auto_update_hours = new_hours;
                }
                if url_changed {
                    for c in &mut app.configs {
                        if c.sub_url.as_deref() == Some(old_url.as_str()) {
                            c.sub_url = Some(target_url.clone());
                        }
                    }
                }
                app.save_configs();
                if url_changed {
                    return update(app, Message::RefreshSubscription(target_url));
                }
            }
        }
        Message::SetPickerGroup(group) => app.picker_group = group,
        Message::PingConfig(id) => {
            if let Some(cfg) = app.configs.iter().find(|c| c.id == id).cloned() {
                return spawn_ping_single(app, cfg);
            }
        }
        Message::PickManualProtocol(proto, label) => {
            app.editing_config_id = None;
            app.editing_config_is_sub = false;
            app.manual_proto = Some((proto, label));
            app.show_protocol_picker = false;
            app.draft_name.clear();
            app.draft_addr.clear();
            app.draft_port = "443".into();
            app.draft_pass.clear();
            app.draft_sni.clear();
            app.draft_network = "raw".into();
            app.draft_path = "/".into();
            app.draft_tls = "tls".into();
            app.draft_flow = "none".into();
            app.draft_pbk.clear();
            app.draft_sid.clear();
            app.draft_fp = "chrome".into();
            app.draft_allow_insecure = false;
        }
        Message::EditConfig(id) => {
            if let Some(cfg) = app.configs.iter().find(|c| c.id == id).cloned() {
                let label = share_links::ALL_PROTOCOLS
                    .iter()
                    .find(|(p, _, _)| *p == cfg.protocol)
                    .map(|(_, l, _)| *l)
                    .unwrap_or("Custom");
                app.editing_config_id = Some(cfg.id.clone());
                app.editing_config_is_sub = cfg.sub_url.is_some();
                app.manual_proto = Some((cfg.protocol, label));
                app.draft_name = cfg.display_name();
                app.draft_addr = cfg.addr;
                app.draft_port = cfg.port.to_string();
                app.draft_pass = cfg.pass;
                app.draft_sni = cfg.sni;
                app.draft_network = if cfg.network == "tcp" { "raw".into() } else { cfg.network };
                app.draft_path = cfg.path;
                app.draft_tls = cfg.tls;
                app.draft_flow = cfg.flow;
                app.draft_pbk = cfg
                    .extra
                    .get("publicKey")
                    .or_else(|| cfg.extra.get("pbk"))
                    .cloned()
                    .unwrap_or_default();
                app.draft_sid = cfg
                    .extra
                    .get("shortId")
                    .or_else(|| cfg.extra.get("sid"))
                    .cloned()
                    .unwrap_or_default();
                app.draft_fp = cfg
                    .extra
                    .get("fingerprint")
                    .or_else(|| cfg.extra.get("fp"))
                    .cloned()
                    .unwrap_or_else(|| "chrome".into());
                app.draft_allow_insecure = cfg.allow_insecure;
                app.draft_resolvers = cfg
                    .extra
                    .get("resolvers")
                    .or_else(|| cfg.extra.get("resolver"))
                    .cloned()
                    .unwrap_or_default();
                app.draft_record_type = cfg
                    .extra
                    .get("record_type")
                    .cloned()
                    .unwrap_or_else(|| "TXT".into());
                app.draft_schedule = cfg
                    .extra
                    .get("schedule")
                    .cloned()
                    .unwrap_or_else(|| "round-robin".into());
                app.draft_qname_len = cfg
                    .extra
                    .get("max_qname_len")
                    .cloned()
                    .unwrap_or_default();
            }
        }
        Message::CancelManualDraft => {
            app.manual_proto = None;
            app.editing_config_id = None;
            app.editing_config_is_sub = false;
        }
        Message::DraftNameChanged(v) => app.draft_name = v,
        Message::DraftAddrChanged(v) => app.draft_addr = v,
        Message::DraftPortChanged(v) => app.draft_port = v,
        Message::DraftPassChanged(v) => app.draft_pass = v,
        Message::DraftSniChanged(v) => app.draft_sni = v,
        Message::DraftNetworkChanged(v) => app.draft_network = v,
        Message::DraftPathChanged(v) => app.draft_path = v,
        Message::DraftTlsChanged(v) => app.draft_tls = v,
        Message::DraftFlowChanged(v) => app.draft_flow = v,
        Message::DraftPbkChanged(v) => app.draft_pbk = v,
        Message::DraftSidChanged(v) => app.draft_sid = v,
        Message::DraftFpChanged(v) => app.draft_fp = v,
        Message::ToggleDraftAllowInsecure => app.draft_allow_insecure = !app.draft_allow_insecure,
        Message::DraftResolversChanged(v) => app.draft_resolvers = v,
        Message::DraftRecordTypeChanged(v) => app.draft_record_type = v,
        Message::DraftScheduleChanged(v) => app.draft_schedule = v,
        Message::DraftQnameLenChanged(v) => {
            app.draft_qname_len = v.chars().filter(|c| c.is_ascii_digit()).take(4).collect();
        }
        Message::SaveManualDraft => {
            if let Some((protocol, label)) = app.manual_proto.take() {
                let editing_id = app.editing_config_id.take();
                let addr = app.draft_addr.trim().to_owned();
                if !addr.is_empty() {
                    let port = app.draft_port.trim().parse::<u16>().unwrap_or(443);
                    let name = if app.draft_name.trim().is_empty() {
                        format!("{label} — {addr}")
                    } else {
                        app.draft_name.trim().to_owned()
                    };
                    let mut extra = BTreeMap::new();
                    if !app.draft_pbk.trim().is_empty() {
                        extra.insert("publicKey".into(), app.draft_pbk.trim().to_owned());
                    }
                    if !app.draft_sid.trim().is_empty() {
                        extra.insert("shortId".into(), app.draft_sid.trim().to_owned());
                    }
                    if !app.draft_fp.trim().is_empty() {
                        extra.insert("fingerprint".into(), app.draft_fp.trim().to_owned());
                    }
                    if !app.draft_resolvers.trim().is_empty() {
                        extra.insert("resolvers".into(), app.draft_resolvers.trim().to_owned());
                    }
                    if !app.draft_record_type.trim().is_empty() {
                        extra.insert("record_type".into(), app.draft_record_type.trim().to_owned());
                    }
                    if !app.draft_schedule.trim().is_empty() {
                        extra.insert("schedule".into(), app.draft_schedule.trim().to_owned());
                    }
                    if !app.draft_qname_len.trim().is_empty() {
                        extra.insert("max_qname_len".into(), app.draft_qname_len.trim().to_owned());
                    }

                    if let Some(eid) = editing_id {
                        if let Some(existing) = app.configs.iter_mut().find(|c| c.id == eid) {
                            existing.name = name;
                            existing.addr = addr;
                            existing.port = port;
                            existing.pass = app.draft_pass.trim().to_owned();
                            existing.network = app.draft_network.clone();
                            existing.path = app.draft_path.trim().to_owned();
                            existing.tls = app.draft_tls.clone();
                            existing.sni = app.draft_sni.trim().to_owned();
                            existing.flow = app.draft_flow.clone();
                            existing.allow_insecure = app.draft_allow_insecure;
                            for (k, v) in extra {
                                existing.extra.insert(k, v);
                            }
                            app.save_configs();
                            app.show_toast("تغییرات کانفیگ ذخیره شد.", false);
                        }
                    } else {
                        let item = StoredConfig {
                            id: uuid::Uuid::new_v4().to_string(),
                            name,
                            cc: String::new(),
                            addr,
                            port,
                            pass: app.draft_pass.trim().to_owned(),
                            protocol,
                            proto_label: label.into(),
                            network: app.draft_network.clone(),
                            tls: app.draft_tls.clone(),
                            sni: app.draft_sni.trim().to_owned(),
                            path: app.draft_path.trim().to_owned(),
                            flow: app.draft_flow.clone(),
                            allow_insecure: app.draft_allow_insecure,
                            extra,
                            ping_ms: None,
                            sub_url: None,
                            raw_uri: None,
                        };
                        let id = item.id.clone();
                        app.configs.push(item);
                        app.selected_config_id = Some(id);
                        app.save_configs();
                        app.show_toast(format!("کانفیگ {label} ذخیره شد."), false);
                    }
                }
            }
        }
        Message::PasteInputChanged(val) => app.paste_input = val,
        Message::ImportPaste => {
            if app.import_busy {
                return Task::none();
            }
            match classify_paste(&app.paste_input) {
                PasteKind::Empty => {
                    app.show_toast("فرمت لینک معتبر نیست.", true);
                }
                PasteKind::Configs(items) => {
                    let count = items.len();
                    for item in items {
                        if app.selected_config_id.is_none() {
                            app.selected_config_id = Some(item.id.clone());
                        }
                        app.configs.push(item);
                    }
                    app.paste_input.clear();
                    app.show_add_panel = false;
                    app.show_toast(format!("{count} کانفیگ ذخیره شد."), false);
                    app.save_configs();
                }
                PasteKind::Subscription(url) => {
                    // Immediately add the subscription to the list and persist it so even if
                    // the initial fetch fails (e.g. needs proxy or direct), the user can see it
                    // right away and click "Update with proxy" or "Update without proxy".
                    if !app.subscriptions.iter().any(|s| s.url == url) {
                        let title = reqwest::Url::parse(&url)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_owned))
                            .unwrap_or_else(|| "Subscription".into());
                        app.subscriptions.push(SubscriptionItem {
                            url: url.clone(),
                            title,
                            upload: None,
                            download: None,
                            total: None,
                            expire: None,
                            collapsed: false,
                            auto_update_hours: None,
                        });
                        app.save_configs();
                    }
                    app.paste_input.clear();
                    app.show_add_panel = false;
                    app.import_busy = true;
                    app.show_toast("اشتراک اضافه شد؛ در حال بروزرسانی…", false);
                    let socks = app
                        .endpoints
                        .as_ref()
                        .and_then(|e| e.socks.as_ref())
                        .map(|s| s.port);
                    return Task::perform(
                        fetch_subscription_url(url, socks, SubUpdateMode::DirectThenProxy),
                        Message::SubscriptionFetched,
                    );
                }
            }
        }
        Message::SubscriptionFetched(res) => {
            app.import_busy = false;
            match res {
                Ok((sub, items)) => {
                    let url = sub.url.clone();
                    app.configs
                        .retain(|c| c.sub_url.as_deref() != Some(url.as_str()));
                    if let Some(existing) = app.subscriptions.iter_mut().find(|s| s.url == url) {
                        let collapsed = existing.collapsed;
                        let custom_hours = existing.auto_update_hours;
                        *existing = sub;
                        existing.collapsed = collapsed;
                        existing.auto_update_hours = custom_hours;
                    } else {
                        app.subscriptions.push(sub);
                    }
                    let count = items.len();
                    for item in items {
                        if app.selected_config_id.is_none() {
                            app.selected_config_id = Some(item.id.clone());
                        }
                        app.configs.push(item);
                    }
                    app.paste_input.clear();
                    app.show_add_panel = false;
                    app.show_toast(format!("بروزرسانی شد ({count} کانفیگ)"), false);
                    app.save_configs();
                }
                Err(err) => {
                    app.show_toast(err, true);
                }
            }
        }
        Message::SubscriptionsBatchFetched(results) => {
            app.import_busy = false;
            let mut updated_subs = 0usize;
            let mut total_cfgs = 0usize;
            let mut last_err: Option<String> = None;
            for res in results {
                match res {
                    Ok((sub, items)) => {
                        updated_subs += 1;
                        total_cfgs += items.len();
                        let url = sub.url.clone();
                        app.configs
                            .retain(|c| c.sub_url.as_deref() != Some(url.as_str()));
                        if let Some(existing) = app.subscriptions.iter_mut().find(|s| s.url == url)
                        {
                            let collapsed = existing.collapsed;
                            let custom_hours = existing.auto_update_hours;
                            *existing = sub;
                            existing.collapsed = collapsed;
                            existing.auto_update_hours = custom_hours;
                        } else {
                            app.subscriptions.push(sub);
                        }
                        for item in items {
                            if app.selected_config_id.is_none() {
                                app.selected_config_id = Some(item.id.clone());
                            }
                            app.configs.push(item);
                        }
                    }
                    Err(err) => {
                        last_err = Some(err);
                    }
                }
            }
            app.save_configs();
            if updated_subs > 0 {
                app.show_toast(format!("بروزرسانی شد ({total_cfgs} کانفیگ)"), false);
            } else {
                app.show_toast(
                    last_err.unwrap_or_else(|| "به‌روزرسانی اشتراک‌ها ناموفق بود.".into()),
                    true,
                );
            }
        }
        Message::SelectConfig(id) => {
            let changed = app.selected_config_id.as_deref() != Some(id.as_str());
            app.selected_config_id = Some(id);
            app.selected_config_ids.clear();
            if changed {
                app.zurvan_fallback_to_xray = false;
            }
            app.save_configs();
            app.server_picker_open = false;
            if changed && app.power == PowerState::On {
                return start_selected_connection(app, true);
            }
        }
        Message::RemoveConfig(id) => {
            app.configs.retain(|c| c.id != id);
            if app.selected_config_id.as_deref() == Some(id.as_str()) {
                app.selected_config_id = app.configs.first().map(|c| c.id.clone());
            }
            if app.editing_config_id.as_deref() == Some(id.as_str()) {
                app.manual_proto = None;
                app.editing_config_id = None;
                app.editing_config_is_sub = false;
            }
            app.save_configs();
        }
        Message::TestAllConfigs => {
            let ids: Vec<String> = app.configs.iter().map(|c| c.id.clone()).collect();
            return start_ping_batch(app, ids);
        }
        Message::TestGroupConfigs(group) => {
            let ids: Vec<String> = app
                .configs
                .iter()
                .filter(|c| match &group {
                    None => c.sub_url.is_none(),
                    Some(url) => c.sub_url.as_deref() == Some(url.as_str()),
                })
                .map(|c| c.id.clone())
                .collect();
            return start_ping_batch(app, ids);
        }
        Message::TestChunkDone(run_id, results) => {
            for (id, ms) in results {
                app.pinging_ids.remove(&id);
                if let Some(cfg) = app.configs.iter_mut().find(|c| c.id == id) {
                    cfg.ping_ms = Some(ms);
                }
                if run_id == app.ping_run_id {
                    app.ping_done = app.ping_done.saturating_add(1);
                }
            }
            app.save_configs();
            if run_id == app.ping_run_id {
                if !app.ping_queue.is_empty() {
                    return dispatch_next_ping_chunk(app);
                }
                if app.pinging_ids.is_empty() {
                    app.testing_all = false;
                    app.configs.sort_by_key(|c| match c.ping_ms {
                        Some(m) if m >= 0 => (0, m),
                        None => (1, i32::MAX),
                        Some(_) => (2, i32::MAX),
                    });
                    app.save_configs();
                }
            }
        }

        // --- METHODS ---
        Message::ToggleSniSpoof => {
            app.sni_spoof_on = !app.sni_spoof_on;
            app.save_settings();
        }
        Message::SniHostChanged(v) => {
            app.sni_host = v;
            app.save_settings();
        }
        Message::SniFakeDomainChanged(v) => {
            app.sni_fake_domain = v;
            app.save_settings();
        }
        Message::ToggleTlsFragment => {
            app.tls_fragment_on = !app.tls_fragment_on;
            app.save_settings();
        }
        Message::FragPacketsChanged(v) => {
            app.frag_packets = v;
            app.save_settings();
        }
        Message::FragLengthChanged(v) => {
            app.frag_length = v;
            app.save_settings();
        }
        Message::FragIntervalChanged(v) => {
            app.frag_interval = v;
            app.save_settings();
        }
        Message::SetPreferredCore(core) => {
            app.preferred_core = core;
            app.zurvan_fallback_to_xray = false;
            app.save_settings();
        }
        Message::RefreshCoreStatuses => {
            let binaries = app.core.binaries.clone();
            return Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let mut map = std::collections::HashMap::new();
                        for id in engine::EngineId::ALL {
                            map.insert(id, engine::core_packages::status(&binaries, id));
                        }
                        map
                    })
                    .await
                    .unwrap_or_default()
                },
                Message::CoreStatusesLoaded,
            );
        }
        Message::CoreStatusesLoaded(map) => {
            app.core_statuses = map;
        }
        Message::CheckCoreUpdates => {
            if app.core_checking_updates {
                return Task::none();
            }
            app.core_checking_updates = true;
            app.core_notice = Some("در حال بررسی آخرین نسخه هسته‌ها از GitHub…".into());
            let socks = app
                .endpoints
                .as_ref()
                .and_then(|e| e.socks.as_ref())
                .map(|s| s.port);
            return Task::perform(
                async move {
                    let targets = [
                        engine::EngineId::Xray,
                        engine::EngineId::SingBox,
                        engine::EngineId::Zurvan,
                        engine::EngineId::Dnstt,
                        engine::EngineId::MasterDns,
                        engine::EngineId::VayDns,
                        engine::EngineId::Slipstream,
                    ];
                    let mut set = tokio::task::JoinSet::new();
                    for id in targets {
                        set.spawn(async move {
                            let res = engine::core_packages::releases::check_latest(
                                id,
                                socks,
                                socks.is_none(),
                            )
                            .await
                            .map_err(|e| e.to_string());
                            (id, res)
                        });
                    }
                    let mut out = Vec::with_capacity(targets.len());
                    while let Some(res) = set.join_next().await {
                        if let Ok(item) = res {
                            out.push(item);
                        }
                    }
                    out
                },
                Message::CoreUpdatesChecked,
            );
        }
        Message::CoreUpdatesChecked(results) => {
            app.core_checking_updates = false;
            let mut updates_found = 0usize;
            let mut ok_count = 0usize;
            for (id, res) in results {
                if let Ok(ref latest) = res {
                    ok_count += 1;
                    let latest_clean = latest.trim_start_matches('v');
                    if let Some(st) = app.core_statuses.get(&id) {
                        if st.installed {
                            let cur_clean = st
                                .version
                                .as_deref()
                                .unwrap_or_default()
                                .trim_start_matches('v');
                            if !latest_clean.is_empty() && cur_clean != latest_clean {
                                updates_found += 1;
                            }
                        }
                    }
                }
                app.core_latest.insert(id, res);
            }
            app.core_notice = Some(if ok_count == 0 {
                "خطا در ارتباط با GitHub برای بررسی هسته‌ها.".into()
            } else if updates_found > 0 {
                format!("بررسی انجام شد — {updates_found} هسته نسخه جدیدتر دارد.")
            } else {
                "همه‌ی هسته‌های نصب‌شده بروز هستند ✓".into()
            });
        }
        Message::InstallCore(id, is_update) => {
            if app.core_busy.is_some() {
                return Task::none();
            }
            app.core_busy = Some(id);
            app.core_notice = Some(format!("در حال دریافت {}…", id.display_name()));
            let binaries = app.core.binaries.clone();
            let socks = app
                .endpoints
                .as_ref()
                .and_then(|e| e.socks.as_ref())
                .map(|s| s.port);
            return Task::perform(
                async move {
                    let res = engine::core_packages::releases::install(
                        &binaries,
                        id,
                        is_update,
                        socks,
                        socks.is_none(),
                    )
                    .await
                    .map(|_| format!("هسته‌ی {} با موفقیت نصب/بروزرسانی شد.", id.display_name()))
                    .map_err(|e| e.to_string());
                    (id, res)
                },
                |(id, res)| Message::CoreActionDone(id, res),
            );
        }
        Message::VerifyCore(id) => {
            if app.core_busy.is_some() {
                return Task::none();
            }
            app.core_busy = Some(id);
            app.core_notice = Some(format!("در حال بررسی امضای {}…", id.display_name()));
            let binaries = app.core.binaries.clone();
            return Task::perform(
                async move {
                    let res = tokio::task::spawn_blocking(move || {
                        engine::core_packages::verify(&binaries, id)
                    })
                    .await
                    .unwrap_or_else(|e| Err(error::Error::Other(e.to_string())))
                    .map(|_| format!("امضای SHA-256 هسته‌ی {} معتبر است ✓", id.display_name()))
                    .map_err(|e| e.to_string());
                    (id, res)
                },
                |(id, res)| Message::CoreActionDone(id, res),
            );
        }
        Message::CoreActionDone(_id, res) => {
            app.core_busy = None;
            app.core_notice = Some(match res {
                Ok(msg) => msg,
                Err(err) => err,
            });
            return update(app, Message::RefreshCoreStatuses);
        }

        // --- REAL WINDOWS DNS ---
        Message::SetDnsScope(scope) => {
            app.dns_scope = scope;
            let s = scope_for(scope);
            return Task::perform(
                async move { sys::dns::current(s).unwrap_or_default() },
                Message::DnsLoaded,
            );
        }
        Message::DnsLoaded(active) => {
            app.dns_active = active.clone();
            if active.is_empty() {
                app.dns_d1.clear();
                app.dns_d2.clear();
            } else {
                app.dns_d1 = active.first().cloned().unwrap_or_default();
                app.dns_d2 = active.get(1).cloned().unwrap_or_default();
            }
        }
        Message::SelectDnsPreset(d1, d2) => {
            app.dns_d1 = d1.into();
            app.dns_d2 = d2.into();
            app.dns_notice = None;
        }
        Message::DnsD1Changed(v) => app.dns_d1 = sanitize_ip_input(&v),
        Message::DnsD2Changed(v) => app.dns_d2 = sanitize_ip_input(&v),
        Message::ApplyDns => {
            let scope = scope_for(app.dns_scope);
            let d1 = app.dns_d1.trim().to_owned();
            let d2 = app.dns_d2.trim().to_owned();
            if !sys::dns::is_valid_address(&d1) {
                app.show_toast("آدرس DNS اول باید یک IP معتبر باشد.", true);
                return Task::none();
            }
            if !d2.is_empty() && !sys::dns::is_valid_address(&d2) {
                app.show_toast("آدرس DNS دوم باید یک IP معتبر باشد.", true);
                return Task::none();
            }
            app.dns_busy = true;
            return Task::perform(
                async move {
                    let secondary = (!d2.is_empty()).then_some(d2.as_str());
                    sys::dns::apply(scope.clone(), &d1, secondary).map_err(|e| e.to_string())?;
                    let active = sys::dns::current(scope).unwrap_or_else(|_| vec![d1]);
                    Ok((active, "DNS روی ویندوز اعمال شد.".into()))
                },
                Message::DnsFinished,
            );
        }
        Message::ClearDns => {
            let scope = scope_for(app.dns_scope);
            app.dns_busy = true;
            return Task::perform(
                async move {
                    sys::dns::reset(scope, false).map_err(|e| e.to_string())?;
                    Ok((Vec::new(), "DNS دستی حذف شد.".into()))
                },
                Message::DnsFinished,
            );
        }
        Message::RestoreDns => {
            let scope = scope_for(app.dns_scope);
            app.dns_busy = true;
            return Task::perform(
                async move {
                    sys::dns::restore(scope.clone(), false).map_err(|e| e.to_string())?;
                    let active = sys::dns::current(scope).unwrap_or_default();
                    Ok((active, "تنظیم قبلی DNS بازگردانی شد.".into()))
                },
                Message::DnsFinished,
            );
        }
        Message::FlushDns => {
            app.dns_busy = true;
            let scope = scope_for(app.dns_scope);
            return Task::perform(
                async move {
                    sys::dns::flush_cache().map_err(|e| e.to_string())?;
                    let active = sys::dns::current(scope).unwrap_or_default();
                    Ok((active, "کش DNS سیستم پاک‌سازی شد.".into()))
                },
                Message::DnsFinished,
            );
        }
        Message::DnsFinished(res) => {
            app.dns_busy = false;
            match res {
                Ok((active, msg)) => {
                    app.dns_active = active.clone();
                    if active.is_empty() {
                        app.dns_d1.clear();
                        app.dns_d2.clear();
                    } else {
                        app.dns_d1 = active.first().cloned().unwrap_or_default();
                        app.dns_d2 = active.get(1).cloned().unwrap_or_default();
                    }
                    app.dns_notice = None;
                    app.show_toast(msg, false);
                }
                Err(err) => {
                    app.dns_notice = None;
                    app.show_toast(err, true);
                }
            }
        }
        Message::TestManualDns => {
            let addr = app.dns_d1.trim().to_owned();
            if addr.parse::<std::net::Ipv4Addr>().is_err() {
                app.dns_notice = Some("آدرس IPv4 معتبر وارد کنید.".into());
                return Task::none();
            }
            app.dns_testing = true;
            return Task::perform(
                async move {
                    let r = net::dns_probe::probe_address(&addr).await;
                    (r.ms, r.loss_pct)
                },
                |(ms, loss)| Message::TestManualDnsDone(ms, loss),
            );
        }
        Message::TestManualDnsDone(ms, loss) => {
            app.dns_testing = false;
            app.dns_manual_result = Some((ms, loss));
        }
        Message::TestAllDnsPresets => {
            if app.dns_testing {
                return Task::none();
            }
            app.dns_testing = true;
            app.dns_notice = Some("در حال تست سرعت ۲۲ سرور DNS…".into());
            return Task::perform(
                async move {
                    let mut handles = Vec::new();
                    for preset in DNS_PRESETS {
                        let d1 = preset.d1;
                        handles.push(tokio::spawn(async move {
                            let r = net::dns_probe::probe_address(d1).await;
                            (d1, r.ms)
                        }));
                    }
                    let mut results = Vec::new();
                    for h in handles {
                        if let Ok(item) = h.await {
                            results.push(item);
                        }
                    }
                    results
                },
                Message::TestAllDnsPresetsDone,
            );
        }
        Message::TestAllDnsPresetsDone(results) => {
            app.dns_testing = false;
            for (d1, ms) in results {
                app.dns_preset_pings.insert(d1, ms);
            }
            app.dns_notice = Some("تست سرعت همه‌ی DNSها کامل شد.".into());
        }
        Message::ApplyFastestDns => {
            if let Some(best) = DNS_PRESETS
                .iter()
                .filter_map(|pr| app.dns_preset_pings.get(pr.d1).and_then(|m| *m).map(|ms| (ms, pr)))
                .min_by_key(|(ms, _)| *ms)
                .map(|(_, pr)| pr)
            {
                app.dns_d1 = best.d1.into();
                app.dns_d2 = best.d2.into();
                return update(app, Message::ApplyDns);
            }
        }
        Message::ToggleAddDnsForm => {
            app.show_add_dns = !app.show_add_dns;
        }
        Message::DraftDnsNameChanged(v) => app.draft_dns_name = v,
        Message::DraftDnsD1Changed(v) => app.draft_dns_d1 = sanitize_ip_input(&v),
        Message::DraftDnsD2Changed(v) => app.draft_dns_d2 = sanitize_ip_input(&v),
        Message::SaveDnsProfile => {
            let d1 = app.draft_dns_d1.trim().to_owned();
            let d2 = app.draft_dns_d2.trim().to_owned();
            if d1.parse::<std::net::Ipv4Addr>().is_err() {
                app.dns_notice = Some("DNS اول باید یک آدرس IPv4 معتبر باشد.".into());
                return Task::none();
            }
            let name = if app.draft_dns_name.trim().is_empty() {
                d1.clone()
            } else {
                app.draft_dns_name.trim().to_owned()
            };
            app.saved_dns.push(SavedDnsProfile {
                id: uuid::Uuid::new_v4().to_string(),
                name,
                d1,
                d2,
            });
            app.draft_dns_name.clear();
            app.draft_dns_d1.clear();
            app.draft_dns_d2.clear();
            app.show_add_dns = false;
            app.save_settings();
            app.dns_notice = Some("پروفایل DNS ذخیره شد.".into());
        }
        Message::DeleteDnsProfile(id) => {
            app.saved_dns.retain(|p| p.id != id);
            app.save_settings();
        }
        Message::ApplySavedDnsProfile(id) => {
            if let Some(p) = app.saved_dns.iter().find(|p| p.id == id).cloned() {
                app.dns_d1 = p.d1;
                app.dns_d2 = p.d2;
                return update(app, Message::ApplyDns);
            }
        }
        Message::ResolverCustomInputChanged(v) => {
            app.resolver_custom_input = v;
        }
        Message::ScanTunnelResolvers => {
            if app.resolver_scanning {
                return Task::none();
            }
            let source = app.resolver_scan_source;
            let custom = app.resolver_custom_input.clone();
            if source == net::dns_probe::ResolverScanSource::CustomOnly && custom.trim().is_empty() {
                app.show_toast("ابتدا حداقل یک IP دلخواه وارد کنید.", true);
                return Task::none();
            }
            app.resolver_scanning = true;
            return Task::perform(
                async move { net::dns_probe::scan_tunnel_resolvers(custom, source).await },
                Message::TunnelResolversScanned,
            );
        }
        Message::TunnelResolversScanned(results) => {
            app.resolver_scanning = false;
            let ok_count = results
                .iter()
                .filter(|r| r.ms.is_some() && !r.hijacked && r.txt_ok)
                .count();
            app.resolver_results = results;
            app.show_toast(
                format!("{ok_count} ریزالور سالم (TXT) پیدا شد."),
                ok_count == 0,
            );
        }
        Message::ApplyTunnelPreset(preset) => {
            app.dns_tunnel_preset = preset;
            match preset {
                DnsTunnelPreset::Default => {
                    app.dns_tunnel_resolvers.clear();
                    app.show_toast("ریزالور تونل DNS روی پیش‌فرض اشتراک تنظیم شد.", false);
                }
                DnsTunnelPreset::Speed => {
                    let top: Vec<String> = app
                        .resolver_results
                        .iter()
                        .filter(|r| r.ms.is_some() && !r.hijacked && r.txt_ok)
                        .take(3)
                        .map(|r| r.endpoint.clone())
                        .collect();
                    if top.is_empty() {
                        app.show_toast("ابتدا «اسکن ریزالورها» را بزنید تا سریع‌ترین‌ها پیدا شوند.", true);
                        app.dns_tunnel_preset = DnsTunnelPreset::Default;
                    } else {
                        let n = top.len();
                        app.dns_tunnel_resolvers = top;
                        app.show_toast(format!("حالت سریع: {n} ریزالور برتر روی تونل‌های DNS اعمال شد."), false);
                    }
                }
                DnsTunnelPreset::Survival => {
                    let top: Vec<String> = app
                        .resolver_results
                        .iter()
                        .filter(|r| r.ms.is_some() && !r.hijacked && r.txt_ok)
                        .take(6)
                        .map(|r| r.endpoint.clone())
                        .collect();
                    if top.is_empty() {
                        app.show_toast("ابتدا «اسکن ریزالورها» را بزنید تا ریزالورهای سالم پیدا شوند.", true);
                        app.dns_tunnel_preset = DnsTunnelPreset::Default;
                    } else {
                        let n = top.len();
                        app.dns_tunnel_resolvers = top;
                        app.show_toast(format!("حالت بقا در قطعی: {n} ریزالور فعال روی تونل‌های DNS اعمال شد."), false);
                    }
                }
                DnsTunnelPreset::Custom => {}
            }
            app.save_settings();
        }
        Message::ToggleTunnelResolver(ep) => {
            if let Some(pos) = app.dns_tunnel_resolvers.iter().position(|x| x == &ep) {
                app.dns_tunnel_resolvers.remove(pos);
                if app.dns_tunnel_resolvers.is_empty() {
                    app.dns_tunnel_preset = DnsTunnelPreset::Default;
                }
            } else {
                app.dns_tunnel_resolvers.push(ep);
                app.dns_tunnel_preset = DnsTunnelPreset::Custom;
            }
            app.save_settings();
        }

        // --- REAL SPEED TEST ---
        Message::SetSpeedProvider(p) => app.speed_provider = p,
        Message::CancelSpeedTest => {
            app.speed_run_id = app.speed_run_id.wrapping_add(1);
            app.speed_phase = SpeedPhase::Idle;
            app.speed_live_phase = None;
            app.speed_live_value = 0.0;
            app.speed_error = None;
        }
        Message::ToggleSpeedTest => {
            if app.speed_phase == SpeedPhase::Running {
                return Task::none();
            }
            app.speed_run_id = app.speed_run_id.wrapping_add(1);
            let run_id = app.speed_run_id;
            app.speed_phase = SpeedPhase::Running;
            app.speed_live_phase = Some(net::speedtest::Phase::Ping);
            app.speed_live_value = 0.0;
            app.speed_display_value = 0.0;
            app.speed_dl_samples.clear();
            app.speed_ul_samples.clear();
            app.speed_result = None;
            app.speed_error = None;
            let provider = app.speed_provider;
            let socks = app
                .endpoints
                .as_ref()
                .and_then(|e| e.socks.as_ref())
                .map(|s| s.port);
            return Task::run(
                iced::stream::channel(32, move |mut output| async move {
                    let tx = std::sync::Mutex::new(output.clone());
                    let on_progress = |prog: net::speedtest::SpeedProgress| {
                        if let Ok(mut guard) = tx.lock() {
                            let _ = guard.try_send(Message::SpeedProgressUpdate(run_id, prog));
                        }
                    };
                    let res = match provider {
                        SpeedProviderChoice::Cloudflare => {
                            net::speedtest::run(socks, socks.is_none(), on_progress)
                                .await
                                .map_err(|e| e.to_string())
                        }
                        SpeedProviderChoice::Ookla => {
                            if net::speedtest::ookla_program().is_some() {
                                net::speedtest::run_ookla(on_progress)
                                    .await
                                    .map_err(|e| e.to_string())
                            } else {
                                net::speedtest::run(socks, socks.is_none(), on_progress)
                                    .await
                                    .map_err(|e| e.to_string())
                            }
                        }
                    };
                    let _ = output.try_send(Message::SpeedFinished(run_id, res));
                }),
                |msg| msg,
            );
        }
        Message::SpeedProgressUpdate(run_id, prog) => {
            if run_id != app.speed_run_id || app.speed_phase != SpeedPhase::Running {
                return Task::none();
            }
            app.speed_live_phase = Some(prog.phase);
            if let Some(m) = prog.measurements {
                app.speed_result = Some(m);
            }
            if let Some(v) = prog.value {
                if v.is_finite() && v >= 0.0 {
                    app.speed_live_value = v;
                    match prog.phase {
                        net::speedtest::Phase::Download => {
                            if app.speed_dl_samples.len() >= 80 {
                                app.speed_dl_samples.remove(0);
                            }
                            app.speed_dl_samples.push(v as f32);
                        }
                        net::speedtest::Phase::Upload => {
                            if app.speed_ul_samples.len() >= 80 {
                                app.speed_ul_samples.remove(0);
                            }
                            app.speed_ul_samples.push(v as f32);
                        }
                        net::speedtest::Phase::Ping => {}
                    }
                }
            }
        }
        Message::SpeedFinished(run_id, res) => {
            if run_id != app.speed_run_id {
                return Task::none();
            }
            app.speed_live_phase = None;
            match res {
                Ok(result) => {
                    app.speed_live_value = result.download_mbps.unwrap_or(0.0);
                    app.speed_result = Some(result);
                    app.speed_phase = SpeedPhase::Done;
                    app.speed_error = None;
                }
                Err(err) => {
                    app.speed_live_value = 0.0;
                    app.speed_phase = SpeedPhase::Failed;
                    app.speed_error = Some(err);
                }
            }
        }
        Message::SpeedAnimTick => {
            app.speed_anim_tick = app.speed_anim_tick.wrapping_add(1);
            let target = match app.speed_phase {
                SpeedPhase::Running => match app.speed_live_phase {
                    Some(net::speedtest::Phase::Download | net::speedtest::Phase::Upload) => {
                        app.speed_live_value as f32
                    }
                    _ => 0.0,
                },
                SpeedPhase::Done => app
                    .speed_result
                    .as_ref()
                    .and_then(|r| r.download_mbps)
                    .unwrap_or(0.0) as f32,
                _ => 0.0,
            };
            let diff = target - app.speed_display_value;
            if diff.abs() < 0.04 {
                app.speed_display_value = target;
            } else {
                app.speed_display_value += diff * 0.16;
            }
        }

        // --- REAL SETTINGS ---
        Message::SetTheme(t) => {
            app.theme = t;
            app.save_settings();
        }
        Message::SetAccent(a) => {
            app.accent = a;
            app.save_settings();
        }
        Message::ToggleStartWithWindows => {
            let next = !app.start_with_windows;
            if sys::autostart::set_enabled(next, app.start_hidden).is_ok() {
                app.start_with_windows = next;
            }
        }
        Message::ToggleStartHidden => {
            app.start_hidden = !app.start_hidden;
            if app.start_with_windows {
                let _ = sys::autostart::set_enabled(true, app.start_hidden);
            }
            app.save_settings();
        }
        Message::ToggleAutoConnect => {
            app.auto_connect = !app.auto_connect;
            app.save_settings();
        }
        Message::ToggleMinimizeToTray => {
            app.minimize_to_tray = !app.minimize_to_tray;
            app.save_settings();
        }
        Message::ToggleGameMode => {
            app.game_mode = !app.game_mode;
            app.core.logs.set_low_resource(app.game_mode);
            app.save_settings();
        }
        Message::ToggleAutoReconnect => {
            app.auto_reconnect = !app.auto_reconnect;
            app.save_settings();
        }
        Message::ToggleSniffing => {
            app.sniffing = !app.sniffing;
            app.save_settings();
        }
        Message::ToggleLanSharing => {
            let next = !app.lan_sharing;
            app.lan_sharing = next;
            app.save_settings();
            if app.power == PowerState::On {
                let core = app.core.clone();
                return Task::perform(
                    async move { core.supervisor.set_lan(next).await.map_err(|e| e.to_string()) },
                    Message::LanResult,
                );
            }
        }
        Message::LanResult(res) => {
            if let Ok(addrs) = res {
                if let Some(ep) = app.endpoints.as_mut() {
                    ep.lan_addresses = addrs;
                }
            }
        }
        Message::ToggleHttpProxy => {
            app.http_proxy_enabled = !app.http_proxy_enabled;
            app.save_settings();
        }
        Message::ToggleAutoSub => {
            app.auto_sub = !app.auto_sub;
            app.save_settings();
        }
        Message::SocksPortChanged(v) => {
            app.draft_socks_port = v.chars().filter(|c| c.is_ascii_digit()).take(5).collect();
        }
        Message::HttpPortChanged(v) => {
            app.draft_http_port = v.chars().filter(|c| c.is_ascii_digit()).take(5).collect();
        }
        Message::SavePorts => {
            let tr = i18n::strings(app.lang);
            let socks = app.draft_socks_port.trim().parse::<u16>().ok().filter(|&p| p >= 1);
            let http = app.draft_http_port.trim().parse::<u16>().ok().filter(|&p| p >= 1);
            match (socks, http) {
                (Some(sp), Some(hp)) if sp == hp => {
                    app.show_toast(tr.proxy_ports_duplicate, true);
                }
                (Some(sp), Some(hp)) => {
                    app.socks_port = sp.to_string();
                    app.http_port = hp.to_string();
                    app.draft_socks_port = app.socks_port.clone();
                    app.draft_http_port = app.http_port.clone();
                    app.save_settings();
                    if app.power == PowerState::On {
                        app.show_toast(tr.proxy_ports_saved_reconnect_toast, false);
                    } else {
                        app.show_toast(tr.proxy_ports_saved_toast, false);
                    }
                }
                _ => {
                    app.show_toast(tr.proxy_ports_invalid, true);
                }
            }
        }
        Message::SubHoursChanged(v) => {
            app.sub_hours = v;
            app.save_settings();
        }
        Message::SetLang(l) => {
            app.lang = l;
            app.save_settings();
        }
        Message::CompleteWelcome => {
            app.welcome_open = false;
            app.save_settings();
        }
        Message::SetCloseBehavior(b) => {
            app.close_behavior = b;
            app.save_settings();
        }
        Message::SetTunStack(st) => {
            app.tun_stack = st;
            app.save_settings();
        }
        Message::TunMtuChanged(v) => {
            app.tun_mtu = v;
            app.save_settings();
        }
        Message::SetCoreLogLevel(lvl) => {
            app.core_log_level = lvl;
            app.save_settings();
        }
        Message::ResetPortsDefault => {
            app.socks_port = "10808".into();
            app.http_port = "10809".into();
            app.draft_socks_port = "10808".into();
            app.draft_http_port = "10809".into();
            app.save_settings();
            let tr = i18n::strings(app.lang);
            app.show_toast(tr.proxy_ports_saved_toast, false);
        }
        Message::OpenUrl(url) => {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("cmd")
                    .args(["/c", "start", "", url])
                    .creation_flags(0x0800_0000)
                    .spawn();
            }
        }
        Message::OpenUrlString(url) => {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("cmd")
                    .args(["/c", "start", "", &url])
                    .creation_flags(0x0800_0000)
                    .spawn();
            }
            let _ = url;
        }
        Message::CheckForUpdates => {
            if matches!(
                app.update_state,
                UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Applying
            ) {
                return Task::none();
            }
            app.update_state = UpdateState::Checking;
            let socks = (app.power == PowerState::On)
                .then(|| {
                    app.endpoints
                        .as_ref()
                        .and_then(|e| e.socks.as_ref().map(|s| s.port))
                })
                .flatten();
            return Task::perform(
                async move {
                    net::updater::check_for_updates(socks)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::UpdateChecked,
            );
        }
        Message::UpdateChecked(res) => match res {
            Ok(net::updater::UpdateCheckOutcome::UpToDate(_)) => {
                app.update_state = UpdateState::UpToDate;
                app.update_modal_open = false;
                let tr = i18n::strings(app.lang);
                app.show_toast(tr.about_update_uptodate, false);
            }
            Ok(net::updater::UpdateCheckOutcome::Available(info)) => {
                app.update_state = UpdateState::Available(info);
                app.update_modal_open = true;
            }
            Err(err) => {
                app.update_state = UpdateState::Error(err.clone());
                app.show_toast(err, true);
            }
        },
        Message::OpenUpdateModal => {
            app.update_modal_open = true;
        }
        Message::CloseUpdateModal => {
            if !matches!(
                app.update_state,
                UpdateState::Downloading { .. } | UpdateState::Applying
            ) {
                app.update_modal_open = false;
            }
        }
        Message::InstallBrowserExtension(idx) => {
            if app.ext_installing.is_some() {
                return Task::none();
            }
            let Some(browser) = app.detected_browsers.get(idx).cloned() else {
                return Task::none();
            };
            app.ext_installing = Some(browser.name.to_string());
            app.ext_status = None;
            let socks_port = (app.power == PowerState::On)
                .then(|| {
                    app.endpoints
                        .as_ref()
                        .and_then(|e| e.socks.as_ref().map(|s| s.port))
                })
                .flatten();
            return Task::perform(
                async move {
                    let dir = net::extension_installer::download_and_extract(
                        browser.is_firefox,
                        socks_port,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                    net::extension_installer::launch_browser_install(&browser, &dir)
                        .map_err(|e| e.to_string())?;
                    Ok((browser.name.to_string(), dir))
                },
                Message::BrowserExtensionInstalled,
            );
        }
        Message::BrowserExtensionInstalled(res) => {
            app.ext_installing = None;
            match res {
                Ok((browser_name, dir)) => {
                    let msg = format!(
                        "{} — {}",
                        browser_name,
                        dir.to_string_lossy()
                    );
                    app.ext_status = Some((false, msg.clone()));
                    app.show_toast(msg, false);
                }
                Err(err) => {
                    app.ext_status = Some((true, err.clone()));
                    app.show_toast(err, true);
                }
            }
        }
        Message::OpenExtensionFolder(is_firefox) => {
            net::extension_installer::open_extension_folder(is_firefox);
        }
        Message::DownloadAndInstallUpdate => {
            let info = match &app.update_state {
                UpdateState::Available(info) => info.clone(),
                _ => return Task::none(),
            };
            let total = info.asset.as_ref().map(|a| a.size).unwrap_or(0);
            app.update_modal_open = true;
            app.update_state = UpdateState::Downloading {
                info: info.clone(),
                downloaded: 0,
                total,
            };
            let socks = (app.power == PowerState::On)
                .then(|| {
                    app.endpoints
                        .as_ref()
                        .and_then(|e| e.socks.as_ref().map(|s| s.port))
                })
                .flatten();
            return Task::run(
                iced::stream::channel(32, move |mut output| async move {
                    let tx = std::sync::Mutex::new(output.clone());
                    let res = net::updater::download_update_with_progress(
                        &info,
                        socks,
                        move |dl, tot| {
                            if let Ok(mut guard) = tx.lock() {
                                let _ = guard.try_send(Message::UpdateDownloadProgress(dl, tot));
                            }
                        },
                    )
                    .await
                    .map_err(|e| e.to_string());
                    let _ = output.try_send(Message::UpdateDownloaded(res));
                }),
                |msg| msg,
            );
        }
        Message::UpdateDownloadProgress(dl, tot) => {
            if let UpdateState::Downloading {
                downloaded, total, ..
            } = &mut app.update_state
            {
                *downloaded = dl;
                if tot > 0 {
                    *total = tot;
                }
            }
        }
        Message::UpdateDownloaded(res) => match res {
            Ok((path, asset)) => {
                app.update_state = UpdateState::Applying;
                let close_tray = app
                    .tray_window_id
                    .take()
                    .map(window::close)
                    .unwrap_or_else(Task::none);
                let core = app.core.clone();
                return Task::batch([
                    close_tray,
                    Task::perform(
                        async move {
                            core.shutdown().await;
                            net::updater::launch_apply_helper(&path, &asset)
                                .map_err(|e| e.to_string())
                        },
                        |res| match res {
                            Ok(()) => Message::ShutdownDone,
                            Err(e) => Message::UpdateChecked(Err(e)),
                        },
                    ),
                ]);
            }
            Err(err) => {
                app.update_state = UpdateState::Error(err.clone());
                app.show_toast(err, true);
            }
        },
        Message::RequestResetSettings => {
            app.reset_confirm_open = true;
        }
        Message::CancelResetSettings => {
            app.reset_confirm_open = false;
        }
        Message::ResetSettings => {
            app.reset_confirm_open = false;
            app.theme = ThemeName::Betrnet;
            app.accent = AccentName::Green;
            app.lang = state::LangChoice::Fa;
            app.close_behavior = CloseBehavior::Ask;
            app.preferred_core = None;
            app.socks_port = "10808".into();
            app.http_port = "10809".into();
            app.draft_socks_port = "10808".into();
            app.draft_http_port = "10809".into();
            app.sub_hours = "6".into();
            app.tun_stack = "mixed".into();
            app.tun_mtu = "1500".into();
            app.core_log_level = "warning".into();
            app.sni_spoof_on = false;
            app.tls_fragment_on = false;
            app.game_mode = false;
            app.minimize_to_tray = true;
            app.save_settings();
            app.core
                .logs
                .app(LogLevel::Info, "تنظیمات به حالت پیش‌فرض بازگردانی شد.");
        }
        // SNI Spoof Profiles (WinDivert) & SNI Scanner
        Message::SelectScannerTab(tab) => {
            app.scanner_tab = tab;
        }
        Message::SelectSniProfile(id) => {
            if let Some(prof) = app.sni_profiles.iter().find(|p| p.id == id).cloned() {
                app.load_sni_draft(&prof);
            }
        }
        Message::NewSniProfile => {
            let n = app.sni_profiles.len() + 1;
            let prof = engine::sni_spoof::SniSpoofProfile {
                id: uuid::Uuid::new_v4().to_string(),
                name: format!("profile-{n}"),
                listen_host: "127.0.0.1".into(),
                listen_port: 40443u16.saturating_add((n as u16).saturating_sub(1)),
                connect_ip: "162.159.135.42".into(),
                connect_port: 443,
                fake_sni: "www.hcaptcha.com".into(),
            };
            app.sni_profiles.push(prof.clone());
            app.load_sni_draft(&prof);
            app.save_settings();
            app.show_toast("پروفایل جدید SNI Spoof ساخته شد.", false);
        }
        Message::SniDraftNameChanged(v) => app.sni_draft_name = v,
        Message::SniDraftListenHostChanged(v) => app.sni_draft_listen_host = v,
        Message::SniDraftListenPortChanged(v) => app.sni_draft_listen_port = v,
        Message::SniDraftConnectIpChanged(v) => app.sni_draft_connect_ip = v,
        Message::SniDraftConnectPortChanged(v) => app.sni_draft_connect_port = v,
        Message::SniDraftFakeSniChanged(v) => app.sni_draft_fake_sni = v,
        Message::SaveSniProfile => {
            let lport = app.sni_draft_listen_port.trim().parse::<u16>().unwrap_or(40443);
            let cport = app.sni_draft_connect_port.trim().parse::<u16>().unwrap_or(443);
            let name = app.sni_draft_name.trim().to_string();
            let lhost = app.sni_draft_listen_host.trim().to_string();
            let cip = app.sni_draft_connect_ip.trim().to_string();
            let fsni = app.sni_draft_fake_sni.trim().to_string();
            if name.is_empty() || cip.is_empty() || fsni.is_empty() {
                app.show_toast("نام، Connect IP و Fake SNI نمی‌توانند خالی باشند.", true);
                return Task::none();
            }
            if let Some(existing) = app.sni_profiles.iter_mut().find(|p| p.id == app.sni_editing_id) {
                existing.name = name;
                existing.listen_host = if lhost.is_empty() { "127.0.0.1".into() } else { lhost };
                existing.listen_port = lport;
                existing.connect_ip = cip;
                existing.connect_port = cport;
                existing.fake_sni = fsni;
            }
            app.save_settings();
            app.show_toast("پروفایل SNI Spoof ذخیره شد ✓", false);
        }
        Message::SetActiveSniProfile => {
            app.active_sni_profile_id = app.sni_editing_id.clone();
            app.save_settings();
            app.show_toast("پروفایل به‌عنوان فعال تنظیم شد ✓", false);
        }
        Message::DeleteSniProfile => {
            if app.sni_profiles.len() <= 1 {
                app.show_toast("حداقل یک پروفایل باید باقی بماند.", true);
                return Task::none();
            }
            let del_id = app.sni_editing_id.clone();
            app.sni_profiles.retain(|p| p.id != del_id);
            if app.active_sni_profile_id == del_id {
                app.active_sni_profile_id = app
                    .sni_profiles
                    .first()
                    .map(|p| p.id.clone())
                    .unwrap_or_else(|| "default".into());
            }
            if let Some(first) = app.sni_profiles.first().cloned() {
                app.load_sni_draft(&first);
            }
            app.save_settings();
            app.show_toast("پروفایل حذف شد.", false);
        }
        Message::ToggleSniListener => {
            if app.sni_listener_busy {
                return Task::none();
            }
            if let Some(rt) = app.sni_runtime.take() {
                rt.stop();
                app.core.logs.app(LogLevel::Info, "لیسنر SNI Spoof متوقف شد.");
                app.show_toast("لیسنر SNI Spoof متوقف شد.", false);
                return Task::none();
            }
            let prof = app.active_sni_profile();
            let logs = app.core.logs.clone();
            app.sni_listener_busy = true;
            return Task::perform(
                async move { engine::sni_spoof::start(prof, logs).await },
                Message::SniListenerStarted,
            );
        }
        Message::SniListenerStarted(res) => {
            app.sni_listener_busy = false;
            match res {
                Ok(rt) => {
                    let msg = format!(
                        "لیسنر SNI Spoof فعال شد ({}:{} ← {}:{})",
                        rt.profile.listen_host,
                        rt.profile.listen_port,
                        rt.profile.connect_ip,
                        rt.profile.connect_port
                    );
                    app.sni_runtime = Some(rt);
                    app.show_toast(msg, false);
                }
                Err(err) => {
                    app.core
                        .logs
                        .app(LogLevel::Error, format!("خطای SNI Spoof: {err}"));
                    app.show_toast(err, true);
                }
            }
        }
        Message::OpenSniScannerFromSettings => {
            app.tab = Tab::Configs;
            app.vpn_tab = VpnSubTab::Scanner;
            app.scanner_tab = state::ScannerTab::Sni;
        }
        Message::OpenSniSpoofTab => {
            app.tab = Tab::Configs;
            app.vpn_tab = VpnSubTab::SniSpoof;
        }
        Message::SetResolverScanSource(src) => {
            app.resolver_scan_source = src;
        }
        Message::SniScanInputChanged(v) => app.sni_scan_input = v,
        Message::ToggleSniScanVerifyHttp => app.sni_scan_verify_http = !app.sni_scan_verify_http,
        Message::ToggleSniScanBuiltinCf => app.sni_scan_builtin_cf = !app.sni_scan_builtin_cf,
        Message::ClearSniScan => {
            app.sni_scan_input.clear();
            app.sni_scan_results.clear();
        }
        Message::StartSniScan => {
            if app.sni_scanning {
                return Task::none();
            }
            app.sni_scanning = true;
            let raw = app.sni_scan_input.replace(',', "\n");
            let builtin = app.sni_scan_builtin_cf;
            let verify_http = app.sni_scan_verify_http;
            app.show_toast("اسکن SNI کلودفلر شروع شد…", false);
            return Task::perform(
                net::sni_scanner::scan_sni_targets(raw, builtin, verify_http),
                Message::SniScanDone,
            );
        }
        Message::SniScanDone(results) => {
            app.sni_scanning = false;
            let ok_cf = results.iter().filter(|r| r.ok && r.is_cloudflare).count();
            app.sni_scan_results = results;
            app.show_toast(
                format!("اسکن SNI کامل شد: {ok_cf} دامنه کلودفلر سالم پیدا شد."),
                ok_cf == 0,
            );
        }
        Message::ApplySniScanTarget(host, ip) => {
            let active_id = app.active_sni_profile_id.clone();
            if let Some(prof) = app.sni_profiles.iter_mut().find(|p| p.id == active_id) {
                prof.fake_sni = host.clone();
                if !ip.is_empty() {
                    prof.connect_ip = ip.clone();
                }
                let updated = prof.clone();
                if app.sni_editing_id == active_id {
                    app.load_sni_draft(&updated);
                }
            }
            app.save_settings();
            app.show_toast(format!("روی پروفایل فعال اعمال شد: {host} ({ip})"), false);
        }
        Message::AutoPickBestSniTarget => {
            if let Some(best) = app
                .sni_scan_results
                .iter()
                .find(|r| r.ok && r.is_cloudflare && !r.ip.is_empty())
                .or_else(|| app.sni_scan_results.iter().find(|r| r.ok && !r.ip.is_empty()))
                .cloned()
            {
                let active_id = app.active_sni_profile_id.clone();
                if let Some(prof) = app.sni_profiles.iter_mut().find(|p| p.id == active_id) {
                    prof.fake_sni = best.hostname.clone();
                    prof.connect_ip = best.ip.clone();
                    let updated = prof.clone();
                    if app.sni_editing_id == active_id {
                        app.load_sni_draft(&updated);
                    }
                }
                app.save_settings();
                app.show_toast(
                    format!(
                        "بهترین هدف روی پروفایل فعال اعمال شد: {} ({} · {}ms)",
                        best.hostname,
                        best.ip,
                        best.ms.unwrap_or(0)
                    ),
                    false,
                );
            } else {
                app.show_toast("ابتدا اسکن SNI را اجرا کنید.", true);
            }
        }
    }
    Task::none()
}

fn subscription(app: &App) -> Subscription<Message> {
    let mut subs = vec![
        Subscription::run(tray_event_subscription),
        iced::event::listen_with(|event, _status, id| match event {
            iced::Event::Window(
                ev @ (window::Event::CloseRequested
                | window::Event::Closed
                | window::Event::Unfocused),
            ) => Some(Message::WindowEvent(id, ev)),
            _ => None,
        }),
    ];
    if app.tray_window_id.is_some() {
        subs.push(iced::keyboard::on_key_press(|key, _| {
            matches!(key, iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape))
                .then_some(Message::TrayEscape)
        }));
    } else if app.main_window_visible && app.tab == Tab::Configs && app.vpn_tab == VpnSubTab::Connections {
        subs.push(iced::event::listen_with(|event, status, _id| {
            if status == iced::event::Status::Captured {
                return None;
            }
            if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                physical_key,
                modifiers,
                ..
            }) = event
            {
                use iced::keyboard::key::{Code, Physical};
                if let Physical::Code(code) = physical_key {
                    if code == Code::Escape {
                        return Some(Message::CloseActivePopup);
                    }
                    if modifiers.control() && !modifiers.alt() {
                        return match code {
                            Code::KeyC => Some(Message::ShortcutCopyConfigs),
                            Code::KeyV => Some(Message::ShortcutPasteConfigs),
                            Code::KeyT => Some(Message::ShortcutPingConfigs),
                            Code::KeyA => Some(Message::ShortcutSelectAllConfigs),
                            _ => None,
                        };
                    }
                    if code == Code::Delete {
                        return Some(Message::ShortcutDeleteSelectedConfigs);
                    }
                }
            }
            None
        }));
    }
    if app.is_width_animating() {
        subs.push(iced::time::every(Duration::from_millis(16)).map(|_| Message::WidthAnimTick));
    }
    if app.tab == Tab::Speed && app.main_window_visible {
        let target = if app.speed_phase == SpeedPhase::Done {
            app.speed_result
                .as_ref()
                .and_then(|r| r.download_mbps)
                .unwrap_or(0.0) as f32
        } else {
            app.speed_live_value as f32
        };
        let settling = (app.speed_display_value - target).abs() > 0.05;
        if app.speed_phase == SpeedPhase::Running || settling {
            subs.push(iced::time::every(Duration::from_millis(16)).map(|_| Message::SpeedAnimTick));
        } else if app.speed_phase == SpeedPhase::Idle && app.speed_result.is_none() {
            subs.push(iced::time::every(Duration::from_millis(33)).map(|_| Message::SpeedAnimTick));
        }
    }
    if app.power == PowerState::Connecting
        || app.testing_all
        || !app.pinging_ids.is_empty()
        || app.speed_phase == SpeedPhase::Running
    {
        subs.push(iced::time::every(Duration::from_millis(250)).map(|_| Message::StatsTick));
    } else if app.power == PowerState::On
        || app.logs_open
        || app.copied_ticks > 0
        || app.toast_ticks > 0
        || (app.auto_sub && !app.subscriptions.is_empty() && !app.game_mode)
    {
        subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::StatsTick));
    }
    Subscription::batch(subs)
}

fn view(app: &App, id: window::Id) -> Element<'_, Message> {
    if Some(id) == app.tray_window_id {
        return tray_ui::view(app);
    }
    let p = Palette::of(app.theme, app.accent);

    let title_bar = view_title_bar(app, p);
    let body: Element<'_, Message> = match app.tab {
        Tab::Home => screens::home::view(app, p),
        Tab::Configs => screens::vpn::view(app, p),
        Tab::Settings => screens::settings::view(app, p),
        Tab::Speed => screens::speed::view(app, p),
    };
    let sidebar_w = if app.server_picker_open || (app.sidebar_was_picker && app.width_anim > 0.01) {
        (SIDEBAR_W * app.width_anim).round()
    } else {
        0.0
    };
    let bottom_nav = view_bottom_nav(app, p);

    let main_shell = column![
        title_bar,
        divider(p.tborder),
        body,
        bottom_nav,
    ]
    .width(if sidebar_w >= 4.0 {
        Length::Fixed(WIN_W)
    } else {
        Length::Fill
    })
    .height(Length::Fill);

    let base_root: Element<'_, Message> = if sidebar_w >= 4.0 {
        let v_div = container(iced::widget::vertical_space())
            .width(Length::Fixed(1.0))
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.border2)),
                ..Default::default()
            });
        row![
            screens::home::view_server_picker(app, p, sidebar_w),
            v_div,
            main_shell
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        main_shell.into()
    };

    // Keep a stable root Stack so toggling modals or toasts never changes the
    // widget tree tag above `base_root` (which would otherwise reset scrollable
    // positions across the app whenever a toast appears or expires).
    let mut root_stack = iced::widget::Stack::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(base_root);

    if app.welcome_open {
        root_stack = root_stack.push(screens::home::view_welcome_dialog(app, p));
    } else if app.update_modal_open {
        root_stack = root_stack.push(screens::home::view_update_dialog(app, p));
    } else if app.close_dialog_open {
        root_stack = root_stack.push(screens::home::view_close_dialog(app.lang, p));
    } else if app.reset_confirm_open {
        root_stack = root_stack.push(screens::home::view_reset_dialog(app.lang, p));
    } else if app.logs_open {
        root_stack = root_stack.push(screens::home::view_logs_modal(app, p));
    }

    if let Some((msg, is_err)) = &app.toast_msg {
        let tone = if *is_err { p.red } else { p.accent };
        let toast_pill = container(
            theme::txt_for(app.lang, msg, 11.5, Weight::Semibold, tone),
        )
        .padding(Padding::from([s(8.0), s(16.0)]))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.menu_bg)),
            border: Border {
                color: theme::with_alpha(tone, 0.45),
                width: 1.0,
                radius: s(20.0).into(),
            },
            shadow: iced::Shadow {
                color: theme::with_alpha(iced::Color::BLACK, 0.45),
                offset: iced::Vector::new(0.0, s(6.0)),
                blur_radius: s(18.0),
            },
            ..Default::default()
        });
        let toast_overlay = container(toast_pill)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Top)
            .padding(Padding {
                top: s(50.0),
                right: s(16.0),
                bottom: 0.0,
                left: s(16.0),
            });
        root_stack = root_stack.push(toast_overlay);
    }

    let content: Element<'_, Message> = root_stack.into();

    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(1.0)
        .style(move |_| container::Style {
            background: Some(p.window_background()),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: s(14.0).into(),
            },
            text_color: Some(p.text),
            ..Default::default()
        })
        .into()
}

fn view_title_bar(app: &App, p: Palette) -> Element<'_, Message> {
    let logo_box = container(
        image(app.logo.clone())
            .width(Length::Fixed(s(28.0)))
            .height(Length::Fixed(s(28.0))),
    )
    .width(Length::Fixed(s(30.0)))
    .height(Length::Fixed(s(30.0)))
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .style(|_| container::Style {
        background: Some(Background::Color(theme::rgb(0x0C, 0x1E, 0x15))),
        border: Border {
            radius: s(8.0).into(),
            ..Default::default()
        },
        ..Default::default()
    });

    let brand = row![
        logo_box,
        text("BterNet")
            .size(s(13.5))
            .font(ui_font(Weight::Bold))
            .color(p.text),
    ]
    .spacing(s(9.0))
    .align_y(Alignment::Center);

    let drag_area = mouse_area(
        container(brand)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Center),
    )
    .on_press(Message::DragWindow);

    let min_btn = button(
        container(icons::icon(icons::MINIMIZE, 11.0, p.muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(s(32.0)))
    .height(Length::Fixed(s(28.0)))
    .padding(0)
    .on_press(Message::MinimizeWindow)
    .style(move |_, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(Background::Color(p.panel)),
            _ => None,
        },
        border: Border {
            radius: s(7.0).into(),
            ..Default::default()
        },
        ..Default::default()
    });

    let close_btn = button(
        container(icons::icon(icons::CLOSE, 11.0, p.muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(s(32.0)))
    .height(Length::Fixed(s(28.0)))
    .padding(0)
    .on_press(Message::RequestClose)
    .style(move |_, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(Background::Color(p.red)),
            _ => None,
        },
        border: Border {
            radius: s(7.0).into(),
            ..Default::default()
        },
        ..Default::default()
    });

    row![drag_area, min_btn, close_btn]
        .spacing(s(2.0))
        .align_y(Alignment::Center)
        .padding(Padding {
            top: 0.0,
            right: s(8.0),
            bottom: 0.0,
            left: s(12.0),
        })
        .height(Length::Fixed(s(43.0)))
        .width(Length::Fill)
        .into()
}

fn view_bottom_nav(app: &App, p: Palette) -> Element<'_, Message> {
    let active_tab = match app.tab {
        Tab::Speed => Tab::Home,
        other => other,
    };
    let tr = i18n::strings(app.lang);
    let rtl = i18n::is_rtl(app.lang);

    // RTL tab order (Left -> Right): Settings, VPN, Home
    // LTR tab order (Left -> Right): Home, VPN, Settings
    let items = if rtl {
        [
            (Tab::Settings, icons::NAV_SETTINGS, tr.nav_settings),
            (Tab::Configs, icons::NAV_PROTOCOLS, tr.nav_vpn),
            (Tab::Home, icons::NAV_HOME, tr.nav_home),
        ]
    } else {
        [
            (Tab::Home, icons::NAV_HOME, tr.nav_home),
            (Tab::Configs, icons::NAV_PROTOCOLS, tr.nav_vpn),
            (Tab::Settings, icons::NAV_SETTINGS, tr.nav_settings),
        ]
    };

    let mut pills = Row::new()
        .spacing(s(4.0))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Center);

    for (tab, icon_bytes, label) in items {
        let active = active_tab == tab;
        let fg = if active { p.chip_tx } else { p.muted };
        let weight = if active {
            Weight::Semibold
        } else {
            Weight::Normal
        };

        let inner_row = if rtl {
            row![
                theme::txt_for(app.lang, label, 10.6, weight, fg),
                icons::icon(icon_bytes, 16.0, fg),
            ]
        } else {
            row![
                icons::icon(icon_bytes, 16.0, fg),
                theme::txt_for(app.lang, label, 10.6, weight, fg),
            ]
        }
        .spacing(s(6.0))
        .align_y(Alignment::Center);

        let pill_content = container(inner_row)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center);

        pills = pills.push(
            button(pill_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(Padding::from([0.0, s(6.0)]))
                .on_press(Message::SelectTab(tab))
                .style(theme::nav_pill_style(p, active)),
        );
    }

    let dock = container(pills)
        .width(Length::Fill)
        .height(Length::Fixed(s(48.0)))
        .padding(Padding::from([s(5.0), s(5.0)]))
        .style(theme::nav_dock_style(p));

    container(dock)
        .width(Length::Fill)
        .padding(Padding {
            top: s(4.0),
            right: s(18.0),
            bottom: s(12.0),
            left: s(18.0),
        })
        .into()
}
