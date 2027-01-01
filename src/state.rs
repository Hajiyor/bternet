//! Real application state backed by `CoreRuntime` & `%APPDATA%\BterNet\` persistence.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use iced::widget::image;
use iced::window;
use serde::{Deserialize, Serialize};

use crate::backend::CoreRuntime;
use crate::engine::core_packages::CoreStatus;
use crate::engine::logbus::LogLine;
use crate::engine::supervisor::ChainEndpoints;
use crate::engine::{EngineId, Protocol, TrafficStats};
use crate::engine::sni_spoof::{SniSpoofProfile, SniSpoofRuntime};
use crate::net::dns_probe::{ResolverScanResult, ResolverScanSource};
use crate::net::sni_scanner::SniScanResult;
use crate::net::publicip::PublicIp;
use crate::net::speedtest::{Phase as SpeedLivePhase, SpeedProgress, SpeedResult};
use crate::net::updater::{UpdateAsset, UpdateCheckOutcome, UpdateInfo};
use crate::share_links::StoredConfig;
use crate::storage;
use crate::sys::proxy::ProxyMode;
use crate::theme::{AccentName, ThemeName};

pub const LOGO_BYTES: &[u8] = include_bytes!("../../app/src/assets/betrnet-logo.png");
pub const CONFIGS_FILE: &str = "native-configs.json";
pub const SETTINGS_FILE: &str = "native-settings.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayPage {
    Main,
    Proxy,
    Configs,
    Dns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Configs,
    Settings,
    Speed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VpnSubTab {
    Connections,
    Scanner,
    SniSpoof,
    Dns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubUpdateMode {
    DirectThenProxy,
    DirectOnly,
    ProxyOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubUpdateMenuTarget {
    Single(String),
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Appearance,
    Window,
    Connection,
    Methods,
    Proxy,
    Subscriptions,
    Extension,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerState {
    Off,
    Connecting,
    On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedProviderChoice {
    Cloudflare,
    Ookla,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading {
        info: UpdateInfo,
        downloaded: u64,
        total: u64,
    },
    Applying,
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedPhase {
    Idle,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DnsTunnelPreset {
    #[default]
    Default,
    Speed,
    Survival,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloseBehavior {
    #[default]
    Ask,
    Tray,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LangChoice {
    Fa,
    #[default]
    En,
    Ru,
    Zh,
}

impl LangChoice {
    pub const ALL: [LangChoice; 4] = [LangChoice::Fa, LangChoice::En, LangChoice::Ru, LangChoice::Zh];
    pub const fn label(self) -> &'static str {
        match self {
            LangChoice::Fa => "فارسی",
            LangChoice::En => "English",
            LangChoice::Ru => "Русский",
            LangChoice::Zh => "中文",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedDnsProfile {
    pub id: String,
    pub name: String,
    pub d1: String,
    pub d2: String,
}

#[derive(Debug, Clone)]
pub struct DnsPreset {
    pub name: &'static str,
    pub cc: &'static str,
    pub d1: &'static str,
    pub d2: &'static str,
}

pub const DNS_PRESETS: &[DnsPreset] = &[
    DnsPreset { name: "Shecan", cc: "IR", d1: "178.22.122.100", d2: "185.51.200.2" },
    DnsPreset { name: "403.online", cc: "IR", d1: "10.202.10.202", d2: "10.202.10.102" },
    DnsPreset { name: "Electro", cc: "IR", d1: "78.157.42.100", d2: "78.157.42.101" },
    DnsPreset { name: "Radar Game", cc: "IR", d1: "10.202.10.10", d2: "10.202.10.11" },
    DnsPreset { name: "Begzar", cc: "IR", d1: "185.55.226.26", d2: "185.55.225.25" },
    DnsPreset { name: "Pishgaman", cc: "IR", d1: "5.202.100.100", d2: "5.202.100.101" },
    DnsPreset { name: "Asiatech", cc: "IR", d1: "194.36.174.161", d2: "178.22.122.100" },
    DnsPreset { name: "Cloudflare", cc: "AU", d1: "1.1.1.1", d2: "1.0.0.1" },
    DnsPreset { name: "Cloudflare Malware", cc: "AU", d1: "1.1.1.2", d2: "1.0.0.2" },
    DnsPreset { name: "Google Public DNS", cc: "US", d1: "8.8.8.8", d2: "8.8.4.4" },
    DnsPreset { name: "Quad9", cc: "CH", d1: "9.9.9.9", d2: "149.112.112.112" },
    DnsPreset { name: "OpenDNS", cc: "US", d1: "208.67.222.222", d2: "208.67.220.220" },
    DnsPreset { name: "AdGuard DNS", cc: "CY", d1: "94.140.14.14", d2: "94.140.15.15" },
    DnsPreset { name: "CleanBrowsing", cc: "US", d1: "185.228.168.9", d2: "185.228.169.9" },
    DnsPreset { name: "ControlD", cc: "CA", d1: "76.76.2.0", d2: "76.76.10.0" },
    DnsPreset { name: "NextDNS", cc: "US", d1: "45.90.28.0", d2: "45.90.30.0" },
    DnsPreset { name: "Mullvad DNS", cc: "SE", d1: "194.242.2.2", d2: "193.19.108.2" },
    DnsPreset { name: "DNS.WATCH", cc: "DE", d1: "84.200.69.80", d2: "84.200.70.40" },
    DnsPreset { name: "Yandex DNS", cc: "RU", d1: "77.88.8.8", d2: "77.88.8.1" },
    DnsPreset { name: "Comodo Secure", cc: "US", d1: "8.26.56.26", d2: "8.20.247.20" },
    DnsPreset { name: "Level3", cc: "US", d1: "209.244.0.3", d2: "209.244.0.4" },
    DnsPreset { name: "Norton ConnectSafe", cc: "US", d1: "199.85.126.10", d2: "199.85.127.10" },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionItem {
    pub url: String,
    pub title: String,
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<i64>,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub auto_update_hours: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedConfigsFile {
    pub configs: Vec<StoredConfig>,
    #[serde(default)]
    pub subscriptions: Vec<SubscriptionItem>,
    pub selected_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScannerTab {
    #[default]
    Sni,
    DnsResolver,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSettings {
    pub theme: String,
    pub accent: String,
    pub proxy_mode: ProxyMode,
    pub start_hidden: bool,
    pub auto_connect: bool,
    pub minimize_to_tray: bool,
    pub game_mode: bool,
    pub auto_reconnect: bool,
    pub sniffing: bool,
    pub lan_sharing: bool,
    pub http_proxy_enabled: bool,
    pub auto_sub: bool,
    pub socks_port: String,
    pub http_port: String,
    pub sub_hours: String,
    pub sni_spoof_on: bool,
    pub sni_host: String,
    pub tls_fragment_on: bool,
    pub frag_length: String,
    pub frag_interval: String,
    #[serde(default)]
    pub preferred_core: Option<EngineId>,
    #[serde(default)]
    pub close_behavior: CloseBehavior,
    #[serde(default)]
    pub lang: LangChoice,
    #[serde(default = "default_tun_stack")]
    pub tun_stack: String,
    #[serde(default = "default_tun_mtu")]
    pub tun_mtu: String,
    #[serde(default = "default_log_level")]
    pub core_log_level: String,
    #[serde(default)]
    pub sni_fake_domain: String,
    #[serde(default = "default_frag_packets")]
    pub frag_packets: String,
    #[serde(default)]
    pub saved_dns: Vec<SavedDnsProfile>,
    #[serde(default)]
    pub dns_tunnel_preset: DnsTunnelPreset,
    #[serde(default)]
    pub dns_tunnel_resolvers: Vec<String>,
    #[serde(default)]
    pub welcome_seen: bool,
    #[serde(default = "default_sni_profiles")]
    pub sni_profiles: Vec<SniSpoofProfile>,
    #[serde(default = "default_active_sni_profile")]
    pub active_sni_profile_id: String,
}

fn default_sni_profiles() -> Vec<SniSpoofProfile> {
    vec![SniSpoofProfile::default()]
}
fn default_active_sni_profile() -> String {
    "default".into()
}

fn default_tun_stack() -> String { "mixed".into() }
fn default_tun_mtu() -> String { "1500".into() }
fn default_log_level() -> String { "warning".into() }
fn default_frag_packets() -> String { "tlshello".into() }

impl Default for SavedSettings {
    fn default() -> Self {
        Self {
            theme: "betrnet".into(),
            accent: "green".into(),
            proxy_mode: ProxyMode::Set,
            start_hidden: false,
            auto_connect: false,
            minimize_to_tray: true,
            game_mode: false,
            auto_reconnect: true,
            sniffing: true,
            lan_sharing: false,
            http_proxy_enabled: false,
            auto_sub: true,
            socks_port: "10808".into(),
            http_port: "10809".into(),
            sub_hours: "6".into(),
            sni_spoof_on: false,
            sni_host: "www.speedtest.net".into(),
            tls_fragment_on: false,
            frag_length: "100-200".into(),
            frag_interval: "10-20".into(),
            preferred_core: None,
            close_behavior: CloseBehavior::Ask,
            lang: LangChoice::En,
            tun_stack: "mixed".into(),
            tun_mtu: "1500".into(),
            core_log_level: "warning".into(),
            sni_fake_domain: String::new(),
            frag_packets: "tlshello".into(),
            saved_dns: Vec::new(),
            dns_tunnel_preset: DnsTunnelPreset::Default,
            dns_tunnel_resolvers: Vec::new(),
            welcome_seen: false,
            sni_profiles: default_sni_profiles(),
            active_sni_profile_id: default_active_sni_profile(),
        }
    }
}

pub struct App {
    pub core: CoreRuntime,
    pub _tray: Option<tray_icon::TrayIcon>,
    pub main_window_id: Option<window::Id>,
    pub main_window_visible: bool,
    pub tray_window_id: Option<window::Id>,
    pub tray_page: TrayPage,
    pub tray_search: String,
    pub tray_opened_at: Option<Instant>,
    pub theme: ThemeName,
    pub accent: AccentName,
    pub tab: Tab,
    pub vpn_tab: VpnSubTab,
    pub settings_section: Option<SettingsSection>,
    pub settings_query: String,

    // Close dialog & reset confirm & clipboard feedback & toast
    pub close_dialog_open: bool,
    pub reset_confirm_open: bool,
    pub welcome_open: bool,
    pub copied_key: Option<String>,
    pub copied_ticks: u8,
    pub toast_msg: Option<(String, bool)>,
    pub toast_ticks: u8,

    // Live connection state
    pub power: PowerState,
    pub conn_error: Option<String>,
    pub endpoints: Option<ChainEndpoints>,
    pub proxy_mode: ProxyMode,
    pub proxy_menu_open: bool,
    pub tun: bool,
    pub ip_masked: bool,
    pub public_ip: Option<PublicIp>,
    pub connect_ticks: u8,
    pub reconnect_attempts: u8,
    pub traffic: TrafficStats,
    pub prev_traffic: Option<(TrafficStats, Instant)>,
    pub down_bps: f64,
    pub up_bps: f64,

    // Smooth expansion animation (0.0 = portrait 464px, 1.0 = landscape 880px)
    pub server_picker_open: bool,
    pub sidebar_was_picker: bool,
    pub width_anim: f32,
    pub width_anim_start: Option<Instant>,
    pub width_anim_from: f32,
    pub width_anim_to: f32,

    // Configs & Subscriptions & Add menu
    pub configs: Vec<StoredConfig>,
    pub subscriptions: Vec<SubscriptionItem>,
    pub manual_collapsed: bool,
    pub selected_config_id: Option<String>,
    pub selected_config_ids: HashSet<String>,
    pub paste_input: String,
    pub show_add_menu: bool,
    pub show_add_panel: bool,
    pub show_protocol_picker: bool,
    pub server_search: String,
    pub server_search_open: bool,
    pub picker_group: Option<String>, // None = all, Some("") = manual, Some(url) = sub
    pub editing_config_id: Option<String>,
    pub editing_config_is_sub: bool,
    pub manual_proto: Option<(Protocol, &'static str)>,
    pub draft_name: String,
    pub draft_addr: String,
    pub draft_port: String,
    pub draft_pass: String,
    pub draft_sni: String,
    pub draft_network: String,
    pub draft_path: String,
    pub draft_tls: String,
    pub draft_flow: String,
    pub draft_pbk: String,
    pub draft_sid: String,
    pub draft_fp: String,
    pub draft_allow_insecure: bool,
    pub draft_resolvers: String,
    pub draft_record_type: String,
    pub draft_schedule: String,
    pub draft_qname_len: String,
    pub open_sub_menu_url: Option<String>,
    pub open_sub_update_menu: Option<SubUpdateMenuTarget>,
    pub qr_modal: Option<(String, String, crate::qr::QrMatrix)>,
    pub editing_sub_url: Option<String>,
    pub editing_sub_title: String,
    pub editing_sub_draft: String,
    pub editing_sub_hours: String,
    pub import_busy: bool,
    pub import_feedback: Option<String>,
    pub testing_all: bool,
    pub ping_queue: Vec<String>,
    pub pinging_ids: HashSet<String>,
    pub ping_done: usize,
    pub ping_total: usize,
    pub ping_ticks: u8,
    pub ping_run_id: u64,

    // Methods & modifiers & core manager
    pub sni_spoof_on: bool,
    pub sni_host: String,
    pub sni_fake_domain: String,
    pub sni_profiles: Vec<SniSpoofProfile>,
    pub active_sni_profile_id: String,
    pub sni_editing_id: String,
    pub sni_draft_name: String,
    pub sni_draft_listen_host: String,
    pub sni_draft_listen_port: String,
    pub sni_draft_connect_ip: String,
    pub sni_draft_connect_port: String,
    pub sni_draft_fake_sni: String,
    pub sni_runtime: Option<Arc<SniSpoofRuntime>>,
    pub sni_listener_busy: bool,
    // Scanner sub-tab & SNI Scanner
    pub scanner_tab: ScannerTab,
    pub sni_scan_input: String,
    pub sni_scan_verify_http: bool,
    pub sni_scan_builtin_cf: bool,
    pub sni_scanning: bool,
    pub sni_scan_results: Vec<SniScanResult>,
    pub tls_fragment_on: bool,
    pub frag_packets: String,
    pub frag_length: String,
    pub frag_interval: String,
    pub preferred_core: Option<EngineId>,
    pub zurvan_fallback_to_xray: bool,
    pub core_busy: Option<EngineId>,
    pub core_notice: Option<String>,
    pub core_statuses: HashMap<EngineId, CoreStatus>,
    pub core_latest: HashMap<EngineId, Result<String, String>>,
    pub core_checking_updates: bool,

    // DNS
    pub dns_scope: &'static str,
    pub dns_d1: String,
    pub dns_d2: String,
    pub dns_active: Vec<String>,
    pub dns_busy: bool,
    pub dns_testing: bool,
    pub dns_manual_result: Option<(Option<u32>, u8)>,
    pub dns_preset_pings: HashMap<&'static str, Option<u32>>,
    pub dns_tunnel_preset: DnsTunnelPreset,
    pub dns_tunnel_resolvers: Vec<String>,
    pub resolver_scanning: bool,
    pub resolver_results: Vec<ResolverScanResult>,
    pub resolver_custom_input: String,
    pub resolver_scan_source: ResolverScanSource,
    pub dns_notice: Option<String>,
    pub saved_dns: Vec<SavedDnsProfile>,
    pub show_add_dns: bool,
    pub draft_dns_name: String,
    pub draft_dns_d1: String,
    pub draft_dns_d2: String,

    // Speed test
    pub speed_provider: SpeedProviderChoice,
    pub speed_phase: SpeedPhase,
    pub speed_run_id: u64,
    pub speed_result: Option<SpeedResult>,
    pub speed_error: Option<String>,
    pub speed_live_phase: Option<SpeedLivePhase>,
    pub speed_live_value: f64,
    pub speed_display_value: f32,
    pub speed_dl_samples: Vec<f32>,
    pub speed_ul_samples: Vec<f32>,
    pub speed_anim_tick: u64,

    // Settings flags & ports
    pub lang: LangChoice,
    pub close_behavior: CloseBehavior,
    pub tun_stack: String,
    pub tun_mtu: String,
    pub core_log_level: String,
    pub sub_tick_secs: u64,
    pub start_with_windows: bool,
    pub start_hidden: bool,
    pub auto_connect: bool,
    pub minimize_to_tray: bool,
    pub game_mode: bool,
    pub auto_reconnect: bool,
    pub sniffing: bool,
    pub lan_sharing: bool,
    pub http_proxy_enabled: bool,
    pub auto_sub: bool,
    pub socks_port: String,
    pub http_port: String,
    pub draft_socks_port: String,
    pub draft_http_port: String,
    pub sub_hours: String,

    // Logs
    pub logs_open: bool,
    pub logs: Vec<LogLine>,

    // App Auto-Updater
    pub update_state: UpdateState,
    pub update_modal_open: bool,

    // Companion Browser Extension
    pub detected_browsers: Vec<crate::net::extension_installer::DetectedBrowser>,
    pub ext_installing: Option<String>,
    pub ext_status: Option<(bool, String)>,

    pub logo: image::Handle,
}

impl App {
    pub fn new(core: CoreRuntime, tray: Option<tray_icon::TrayIcon>) -> Self {
        let saved_cfgs: SavedConfigsFile = storage::load(CONFIGS_FILE).unwrap_or_default();
        let saved_settings: SavedSettings = storage::load(SETTINGS_FILE).unwrap_or_default();
        let autostart = crate::sys::autostart::is_enabled().unwrap_or(false);
        let initial_logs = core.logs.snapshot();

        let theme = ThemeName::from_str(&saved_settings.theme);
        let accent = AccentName::from_str(&saved_settings.accent);

        Self {
            core,
            _tray: tray,
            theme,
            accent,
            tab: Tab::Home,
            main_window_id: None,
            main_window_visible: false,
            tray_window_id: None,
            tray_page: TrayPage::Main,
            tray_search: String::new(),
            tray_opened_at: None,
            vpn_tab: VpnSubTab::Connections,
            settings_section: Some(SettingsSection::Appearance),
            settings_query: String::new(),

            close_dialog_open: false,
            reset_confirm_open: false,
            welcome_open: !saved_settings.welcome_seen,
            copied_key: None,
            copied_ticks: 0,
            toast_msg: None,
            toast_ticks: 0,

            power: PowerState::Off,
            conn_error: None,
            endpoints: None,
            proxy_mode: saved_settings.proxy_mode,
            proxy_menu_open: false,
            tun: false,
            ip_masked: true,
            public_ip: None,
            connect_ticks: 0,
            reconnect_attempts: 0,
            traffic: TrafficStats::default(),
            prev_traffic: None,
            down_bps: 0.0,
            up_bps: 0.0,

            server_picker_open: false,
            sidebar_was_picker: false,
            width_anim: 0.0,
            width_anim_start: None,
            width_anim_from: 0.0,
            width_anim_to: 0.0,

            configs: saved_cfgs.configs,
            subscriptions: saved_cfgs.subscriptions,
            manual_collapsed: false,
            selected_config_id: saved_cfgs.selected_id,
            selected_config_ids: HashSet::new(),
            paste_input: String::new(),
            show_add_menu: false,
            show_add_panel: false,
            show_protocol_picker: false,
            server_search: String::new(),
            server_search_open: false,
            picker_group: None,
            editing_config_id: None,
            editing_config_is_sub: false,
            manual_proto: None,
            draft_name: String::new(),
            draft_addr: String::new(),
            draft_port: "443".into(),
            draft_pass: String::new(),
            draft_sni: String::new(),
            draft_network: "raw".into(),
            draft_path: "/".into(),
            draft_tls: "tls".into(),
            draft_flow: "none".into(),
            draft_pbk: String::new(),
            draft_sid: String::new(),
            draft_fp: "chrome".into(),
            draft_allow_insecure: false,
            draft_resolvers: String::new(),
            draft_record_type: "TXT".into(),
            draft_schedule: "round-robin".into(),
            draft_qname_len: String::new(),
            open_sub_menu_url: None,
            open_sub_update_menu: None,
            qr_modal: None,
            editing_sub_url: None,
            editing_sub_title: String::new(),
            editing_sub_draft: String::new(),
            editing_sub_hours: String::new(),
            import_busy: false,
            import_feedback: None,
            testing_all: false,
            ping_queue: Vec::new(),
            pinging_ids: HashSet::new(),
            ping_done: 0,
            ping_total: 0,
            ping_ticks: 0,
            ping_run_id: 0,

            sni_spoof_on: saved_settings.sni_spoof_on,
            sni_host: saved_settings.sni_host,
            sni_fake_domain: saved_settings.sni_fake_domain,
            sni_profiles: if saved_settings.sni_profiles.is_empty() {
                default_sni_profiles()
            } else {
                saved_settings.sni_profiles.clone()
            },
            active_sni_profile_id: saved_settings.active_sni_profile_id.clone(),
            sni_editing_id: saved_settings
                .sni_profiles
                .iter()
                .find(|p| p.id == saved_settings.active_sni_profile_id)
                .or_else(|| saved_settings.sni_profiles.first())
                .map(|p| p.id.clone())
                .unwrap_or_else(|| "default".into()),
            sni_draft_name: saved_settings
                .sni_profiles
                .iter()
                .find(|p| p.id == saved_settings.active_sni_profile_id)
                .or_else(|| saved_settings.sni_profiles.first())
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "default".into()),
            sni_draft_listen_host: saved_settings
                .sni_profiles
                .iter()
                .find(|p| p.id == saved_settings.active_sni_profile_id)
                .or_else(|| saved_settings.sni_profiles.first())
                .map(|p| p.listen_host.clone())
                .unwrap_or_else(|| "127.0.0.1".into()),
            sni_draft_listen_port: saved_settings
                .sni_profiles
                .iter()
                .find(|p| p.id == saved_settings.active_sni_profile_id)
                .or_else(|| saved_settings.sni_profiles.first())
                .map(|p| p.listen_port.to_string())
                .unwrap_or_else(|| "40443".into()),
            sni_draft_connect_ip: saved_settings
                .sni_profiles
                .iter()
                .find(|p| p.id == saved_settings.active_sni_profile_id)
                .or_else(|| saved_settings.sni_profiles.first())
                .map(|p| p.connect_ip.clone())
                .unwrap_or_else(|| "162.159.135.42".into()),
            sni_draft_connect_port: saved_settings
                .sni_profiles
                .iter()
                .find(|p| p.id == saved_settings.active_sni_profile_id)
                .or_else(|| saved_settings.sni_profiles.first())
                .map(|p| p.connect_port.to_string())
                .unwrap_or_else(|| "443".into()),
            sni_draft_fake_sni: saved_settings
                .sni_profiles
                .iter()
                .find(|p| p.id == saved_settings.active_sni_profile_id)
                .or_else(|| saved_settings.sni_profiles.first())
                .map(|p| p.fake_sni.clone())
                .unwrap_or_else(|| "www.hcaptcha.com".into()),
            sni_runtime: None,
            sni_listener_busy: false,
            scanner_tab: ScannerTab::Sni,
            sni_scan_input: "www.cloudflare.com\nwww.hcaptcha.com\ndiscord.com".into(),
            sni_scan_verify_http: false,
            sni_scan_builtin_cf: true,
            sni_scanning: false,
            sni_scan_results: Vec::new(),
            tls_fragment_on: saved_settings.tls_fragment_on,
            frag_packets: saved_settings.frag_packets,
            frag_length: saved_settings.frag_length,
            frag_interval: saved_settings.frag_interval,
            preferred_core: saved_settings.preferred_core,
            zurvan_fallback_to_xray: false,
            core_busy: None,
            core_notice: None,
            core_statuses: HashMap::new(),
            core_latest: HashMap::new(),
            core_checking_updates: false,

            dns_scope: "همه",
            dns_d1: String::new(),
            dns_d2: String::new(),
            dns_active: Vec::new(),
            dns_busy: false,
            dns_testing: false,
            dns_manual_result: None,
            dns_preset_pings: HashMap::new(),
            dns_tunnel_preset: saved_settings.dns_tunnel_preset,
            dns_tunnel_resolvers: saved_settings.dns_tunnel_resolvers,
            resolver_scanning: false,
            resolver_results: Vec::new(),
            resolver_custom_input: String::new(),
            resolver_scan_source: ResolverScanSource::Curated,
            dns_notice: None,
            saved_dns: saved_settings.saved_dns,
            show_add_dns: false,
            draft_dns_name: String::new(),
            draft_dns_d1: String::new(),
            draft_dns_d2: String::new(),

            speed_provider: SpeedProviderChoice::Cloudflare,
            speed_phase: SpeedPhase::Idle,
            speed_run_id: 0,
            speed_result: None,
            speed_error: None,
            speed_live_phase: None,
            speed_live_value: 0.0,
            speed_display_value: 0.0,
            speed_dl_samples: Vec::new(),
            speed_ul_samples: Vec::new(),
            speed_anim_tick: 0,

            lang: saved_settings.lang,
            close_behavior: saved_settings.close_behavior,
            tun_stack: saved_settings.tun_stack,
            tun_mtu: saved_settings.tun_mtu,
            core_log_level: saved_settings.core_log_level,
            sub_tick_secs: 0,

            start_with_windows: autostart,
            start_hidden: saved_settings.start_hidden,
            auto_connect: saved_settings.auto_connect,
            minimize_to_tray: saved_settings.minimize_to_tray,
            game_mode: saved_settings.game_mode,
            auto_reconnect: saved_settings.auto_reconnect,
            sniffing: saved_settings.sniffing,
            lan_sharing: saved_settings.lan_sharing,
            http_proxy_enabled: saved_settings.http_proxy_enabled,
            auto_sub: saved_settings.auto_sub,
            socks_port: saved_settings.socks_port.clone(),
            http_port: saved_settings.http_port.clone(),
            draft_socks_port: saved_settings.socks_port,
            draft_http_port: saved_settings.http_port,
            sub_hours: saved_settings.sub_hours,

            logs_open: false,
            logs: initial_logs,

            update_state: UpdateState::Idle,
            update_modal_open: false,

            detected_browsers: crate::net::extension_installer::detect_installed_browsers(),
            ext_installing: None,
            ext_status: None,

            logo: image::Handle::from_bytes(LOGO_BYTES),
        }
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast_msg = Some((msg.into(), is_error));
        self.toast_ticks = 3;
    }

    pub fn wants_landscape(&self) -> bool {
        self.server_picker_open || self.tab == Tab::Configs
    }

    pub fn is_width_animating(&self) -> bool {
        let target = if self.wants_landscape() { 1.0 } else { 0.0 };
        (self.width_anim - target).abs() > 0.002
    }

    pub fn selected_config(&self) -> Option<&StoredConfig> {
        self.selected_config_id
            .as_deref()
            .and_then(|id| self.configs.iter().find(|c| c.id == id))
            .or_else(|| self.configs.first())
    }

    pub fn save_configs(&self) {
        let data = SavedConfigsFile {
            configs: self.configs.clone(),
            subscriptions: self.subscriptions.clone(),
            selected_id: self.selected_config_id.clone(),
        };
        let _ = storage::save(CONFIGS_FILE, &data);
    }

    pub fn save_settings(&self) {
        let data = SavedSettings {
            theme: self.theme.as_str().into(),
            accent: self.accent.as_str().into(),
            proxy_mode: self.proxy_mode,
            start_hidden: self.start_hidden,
            auto_connect: self.auto_connect,
            minimize_to_tray: self.minimize_to_tray,
            game_mode: self.game_mode,
            auto_reconnect: self.auto_reconnect,
            sniffing: self.sniffing,
            lan_sharing: self.lan_sharing,
            http_proxy_enabled: self.http_proxy_enabled,
            auto_sub: self.auto_sub,
            socks_port: self.socks_port.clone(),
            http_port: self.http_port.clone(),
            sub_hours: self.sub_hours.clone(),
            sni_spoof_on: self.sni_spoof_on,
            sni_host: self.sni_host.clone(),
            tls_fragment_on: self.tls_fragment_on,
            frag_length: self.frag_length.clone(),
            frag_interval: self.frag_interval.clone(),
            preferred_core: self.preferred_core,
            close_behavior: self.close_behavior,
            lang: self.lang,
            tun_stack: self.tun_stack.clone(),
            tun_mtu: self.tun_mtu.clone(),
            core_log_level: self.core_log_level.clone(),
            sni_fake_domain: self.sni_fake_domain.clone(),
            frag_packets: self.frag_packets.clone(),
            saved_dns: self.saved_dns.clone(),
            dns_tunnel_preset: self.dns_tunnel_preset,
            dns_tunnel_resolvers: self.dns_tunnel_resolvers.clone(),
            welcome_seen: !self.welcome_open,
            sni_profiles: self.sni_profiles.clone(),
            active_sni_profile_id: self.active_sni_profile_id.clone(),
        };
        let _ = storage::save(SETTINGS_FILE, &data);
    }

    pub fn active_sni_profile(&self) -> SniSpoofProfile {
        self.sni_profiles
            .iter()
            .find(|p| p.id == self.active_sni_profile_id)
            .or_else(|| self.sni_profiles.first())
            .cloned()
            .unwrap_or_default()
    }

    pub fn load_sni_draft(&mut self, profile: &SniSpoofProfile) {
        self.sni_editing_id = profile.id.clone();
        self.sni_draft_name = profile.name.clone();
        self.sni_draft_listen_host = profile.listen_host.clone();
        self.sni_draft_listen_port = profile.listen_port.to_string();
        self.sni_draft_connect_ip = profile.connect_ip.clone();
        self.sni_draft_connect_port = profile.connect_port.to_string();
        self.sni_draft_fake_sni = profile.fake_sni.clone();
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    // Window & Tray & Close dialog
    WindowOpened(window::Id),
    WindowEvent(window::Id, window::Event),
    TrayEscape,
    TrayOpenMainWindow,
    TraySetPage(TrayPage),
    TraySearchChanged(String),
    TrayApplyDns(String, String),
    DragWindow,
    MinimizeWindow,
    RequestClose,
    CancelCloseDialog,
    HideToTray,
    QuitApp,
    ShutdownDone,
    TrayPollTick,
    TrayCommand(crate::tray::TrayCmd),

    // Navigation & animation
    SelectTab(Tab),
    SelectVpnTab(VpnSubTab),
    OpenSettingsSection(Option<SettingsSection>),
    ToggleSettingsSection(SettingsSection),
    SettingsQueryChanged(String),
    ToggleServerPicker(bool),
    WidthAnimTick,
    ToggleLogs(bool),
    ClearLogs,
    CopyLogs,
    CopyText(String, String), // (key, value)

    // Home / Real Connection
    TogglePower,
    ConnectFinished(Result<ChainEndpoints, String>),
    DisconnectFinished(Result<(), String>),
    CoreExited(EngineId),
    ToggleProxyMenu,
    SetProxyMode(ProxyMode),
    ProxyResult(Result<Option<ChainEndpoints>, String>),
    ToggleTun,
    TunResult(Result<ChainEndpoints, String>),
    TunElevateResult(Result<(), String>),
    ToggleIpMask,
    PublicIpFetched(Option<PublicIp>),
    PingSelected,
    PingOneDone(String, i32),
    StatsTick,
    StatsFetched(Option<TrafficStats>),

    // Configs, Subscriptions & Manual 20-Protocol Creator
    ToggleAddMenu,
    CloseAddMenu,
    ToggleSubMenu(Option<String>),
    OpenSubUpdateMenu(Option<SubUpdateMenuTarget>),
    CopySubLink(String),
    ShowSubQr(String, String),
    CloseSubQr,
    ImportFromClipboard,
    ImportFromFile,
    FileImportPicked(Option<String>),
    OpenSubPaste,
    ToggleProtocolPicker,
    CloseProtocolPicker,
    ToggleManualGroup,
    ToggleSubGroup(String),
    RefreshSubscription(String),
    RefreshSubscriptionMode(String, SubUpdateMode),
    RefreshAllSubscriptions,
    RefreshAllSubscriptionsMode(SubUpdateMode),
    RemoveSubscription(String),
    ShortcutCopyConfigs,
    ShortcutPasteConfigs,
    ShortcutPingConfigs,
    ShortcutSelectAllConfigs,
    ShortcutDeleteSelectedConfigs,
    ClearMultiSelect,
    CloseActivePopup,
    RemoveManualConfigs,
    StartEditSubUrl(String),
    EditSubTitleChanged(String),
    EditSubDraftChanged(String),
    EditSubHoursChanged(String),
    SaveSubUrl,
    CancelEditSubUrl,
    ToggleServerSearch,
    ServerSearchChanged(String),
    SetPickerGroup(Option<String>),
    ConnectBestRoute,
    PickManualProtocol(Protocol, &'static str),
    EditConfig(String),
    CancelManualDraft,
    DraftNameChanged(String),
    DraftAddrChanged(String),
    DraftPortChanged(String),
    DraftPassChanged(String),
    DraftSniChanged(String),
    DraftNetworkChanged(String),
    DraftPathChanged(String),
    DraftTlsChanged(String),
    DraftFlowChanged(String),
    DraftPbkChanged(String),
    DraftSidChanged(String),
    DraftFpChanged(String),
    ToggleDraftAllowInsecure,
    DraftResolversChanged(String),
    DraftRecordTypeChanged(String),
    DraftScheduleChanged(String),
    DraftQnameLenChanged(String),
    SaveManualDraft,
    PasteInputChanged(String),
    ImportPaste,
    SubscriptionFetched(Result<(SubscriptionItem, Vec<StoredConfig>), String>),
    SubscriptionsBatchFetched(Vec<Result<(SubscriptionItem, Vec<StoredConfig>), String>>),
    SelectConfig(String),
    PingConfig(String),
    RemoveConfig(String),
    TestAllConfigs,
    TestGroupConfigs(Option<String>),
    TestChunkDone(u64, Vec<(String, i32)>),

    // Methods & Core Manager
    ToggleSniSpoof,
    SniHostChanged(String),
    SniFakeDomainChanged(String),
    ToggleTlsFragment,
    FragPacketsChanged(String),
    FragLengthChanged(String),
    FragIntervalChanged(String),
    SetPreferredCore(Option<EngineId>),
    RefreshCoreStatuses,
    CoreStatusesLoaded(HashMap<EngineId, CoreStatus>),
    CheckCoreUpdates,
    CoreUpdatesChecked(Vec<(EngineId, Result<String, String>)>),
    InstallCore(EngineId, bool), // (id, update)
    VerifyCore(EngineId),
    CoreActionDone(EngineId, Result<String, String>),

    // Real DNS
    SetDnsScope(&'static str),
    SelectDnsPreset(&'static str, &'static str),
    DnsD1Changed(String),
    DnsD2Changed(String),
    ApplyDns,
    ClearDns,
    RestoreDns,
    FlushDns,
    DnsLoaded(Vec<String>),
    DnsFinished(Result<(Vec<String>, String), String>),
    TestManualDns,
    TestManualDnsDone(Option<u32>, u8),
    TestAllDnsPresets,
    TestAllDnsPresetsDone(Vec<(&'static str, Option<u32>)>),
    ApplyFastestDns,
    ToggleAddDnsForm,
    DraftDnsNameChanged(String),
    DraftDnsD1Changed(String),
    DraftDnsD2Changed(String),
    SaveDnsProfile,
    DeleteDnsProfile(String),
    ApplySavedDnsProfile(String),
    ScanTunnelResolvers,
    TunnelResolversScanned(Vec<ResolverScanResult>),
    ResolverCustomInputChanged(String),
    ApplyTunnelPreset(DnsTunnelPreset),
    ToggleTunnelResolver(String),

    // Real Speed test
    SetSpeedProvider(SpeedProviderChoice),
    ToggleSpeedTest,
    CancelSpeedTest,
    SpeedProgressUpdate(u64, SpeedProgress),
    SpeedFinished(u64, Result<SpeedResult, String>),
    SpeedAnimTick,

    // Settings
    SetTheme(ThemeName),
    SetAccent(AccentName),
    SetLang(LangChoice),
    CompleteWelcome,
    SetCloseBehavior(CloseBehavior),
    SetTunStack(String),
    TunMtuChanged(String),
    SetCoreLogLevel(String),
    ResetPortsDefault,
    ToggleStartWithWindows,
    ToggleStartHidden,
    ToggleAutoConnect,
    ToggleMinimizeToTray,
    ToggleGameMode,
    ToggleAutoReconnect,
    ToggleSniffing,
    ToggleLanSharing,
    LanResult(Result<Vec<String>, String>),
    ToggleHttpProxy,
    ToggleAutoSub,
    SocksPortChanged(String),
    HttpPortChanged(String),
    SavePorts,
    SubHoursChanged(String),
    OpenUrl(&'static str),
    OpenUrlString(String),
    CheckForUpdates,
    UpdateChecked(Result<UpdateCheckOutcome, String>),
    OpenUpdateModal,
    CloseUpdateModal,
    DownloadAndInstallUpdate,
    UpdateDownloadProgress(u64, u64),
    UpdateDownloaded(Result<(std::path::PathBuf, UpdateAsset), String>),
    InstallBrowserExtension(usize),
    BrowserExtensionInstalled(Result<(String, std::path::PathBuf), String>),
    OpenExtensionFolder(bool),
    RequestResetSettings,
    CancelResetSettings,
    ResetSettings,

    // SNI Spoof Profiles (WinDivert) & SNI Scanner
    SelectScannerTab(ScannerTab),
    SelectSniProfile(String),
    NewSniProfile,
    SniDraftNameChanged(String),
    SniDraftListenHostChanged(String),
    SniDraftListenPortChanged(String),
    SniDraftConnectIpChanged(String),
    SniDraftConnectPortChanged(String),
    SniDraftFakeSniChanged(String),
    SaveSniProfile,
    SetActiveSniProfile,
    DeleteSniProfile,
    ToggleSniListener,
    SniListenerStarted(Result<Arc<SniSpoofRuntime>, String>),
    OpenSniScannerFromSettings,
    OpenSniSpoofTab,
    SetResolverScanSource(ResolverScanSource),
    SniScanInputChanged(String),
    ToggleSniScanVerifyHttp,
    ToggleSniScanBuiltinCf,
    ClearSniScan,
    StartSniScan,
    SniScanDone(Vec<SniScanResult>),
    ApplySniScanTarget(String, String), // (hostname, ip)
    AutoPickBestSniTarget,
}

pub fn proxy_mode_label_fa(mode: ProxyMode) -> &'static str {
    match mode {
        ProxyMode::Set => "ست پروکسی",
        ProxyMode::Clear => "پاک‌سازی",
        ProxyMode::Noset => "بدون ست",
    }
}

pub fn format_bytes(bytes: u64) -> (String, &'static str) {
    if bytes < 1024 {
        return (bytes.to_string(), "B");
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut v = bytes as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    (format!("{v:.1}"), units[i])
}

pub fn format_rate(bps: f64) -> (String, &'static str) {
    if bps <= 0.1 {
        return ("-".into(), "");
    }
    let (v, u) = format_bytes(bps.round() as u64);
    let unit = match u {
        "B" => "B/s",
        "KB" => "KB/s",
        "MB" => "MB/s",
        "GB" => "GB/s",
        _ => "TB/s",
    };
    (v, unit)
}
