//! Native Windows SNI-Spoofing engine (ported from `patterniha/SNI-Spoofing`).
//!
//! Runs a local TCP listener (`listen_host:listen_port`, e.g. `127.0.0.1:40443`)
//! that forwards incoming TLS/VLESS/VMess streams to `connect_ip:connect_port`
//! while using WinDivert (`WinDivert.dll` + `WinDivert64.sys`) to inject a decoy
//! TLS ClientHello containing `fake_sni` with an out-of-window TCP sequence number
//! (`wrong_seq` method). The DPI middlebox sees `fake_sni` and whitelists the flow;
//! the real server silently drops the out-of-window packet and completes the real
//! TLS handshake cleanly.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpSocket};
use tokio::sync::Notify;

use crate::engine::logbus::{LogBus, LogLevel};

/// A user-managed SNI Spoof profile (mirrors SpoofGUI's profile model).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SniSpoofProfile {
    pub id: String,
    pub name: String,
    pub listen_host: String,
    pub listen_port: u16,
    pub connect_ip: String,
    pub connect_port: u16,
    pub fake_sni: String,
}

impl Default for SniSpoofProfile {
    fn default() -> Self {
        Self {
            id: "default".into(),
            name: "default".into(),
            listen_host: "127.0.0.1".into(),
            listen_port: 40443,
            connect_ip: "162.159.135.42".into(),
            connect_port: 443,
            fake_sni: "www.hcaptcha.com".into(),
        }
    }
}

/// Build a realistic TLS 1.2/1.3 ClientHello carrying `fake_sni` in the SNI extension.
pub fn build_fake_client_hello(fake_sni: &str) -> Vec<u8> {
    let sni_bytes = fake_sni.trim().as_bytes();
    let sni_len = sni_bytes.len() as u16;

    // SNI extension (type 0x0000)
    let mut sni_ext = Vec::with_capacity(9 + sni_bytes.len());
    sni_ext.extend_from_slice(&0x0000u16.to_be_bytes()); // ext type: server_name
    sni_ext.extend_from_slice(&(sni_len + 5).to_be_bytes()); // ext len
    sni_ext.extend_from_slice(&(sni_len + 3).to_be_bytes()); // server_name_list len
    sni_ext.push(0x00); // host_name type
    sni_ext.extend_from_slice(&sni_len.to_be_bytes());
    sni_ext.extend_from_slice(sni_bytes);

    // Minimal realistic extensions (SNI + supported_groups + ec_point_formats + alpn + supported_versions)
    let mut exts = Vec::new();
    exts.extend_from_slice(&sni_ext);
    // ec_point_formats (0x000b)
    exts.extend_from_slice(&[0x00, 0x0b, 0x00, 0x02, 0x01, 0x00]);
    // supported_groups (0x000a): x25519, secp256r1
    exts.extend_from_slice(&[0x00, 0x0a, 0x00, 0x06, 0x00, 0x04, 0x00, 0x1d, 0x00, 0x17]);
    // signature_algorithms (0x000d)
    exts.extend_from_slice(&[
        0x00, 0x0d, 0x00, 0x0c, 0x00, 0x0a, 0x04, 0x03, 0x08, 0x04, 0x04, 0x01, 0x05, 0x03, 0x08,
        0x05,
    ]);
    // ALPN (0x0010): http/1.1
    exts.extend_from_slice(&[
        0x00, 0x10, 0x00, 0x0b, 0x00, 0x09, 0x08, b'h', b't', b't', b'p', b'/', b'1', b'.', b'1',
    ]);
    // Pure TLS 1.2 (do NOT advertise TLS 1.3 without key_share, otherwise Cloudflare returns missing_extension alert)
    exts.extend_from_slice(&[0x00, 0x2b, 0x00, 0x03, 0x02, 0x03, 0x03]);

    // ClientHello body
    let mut body = Vec::with_capacity(128 + exts.len());
    body.extend_from_slice(&[0x03, 0x03]); // TLS 1.2 legacy version
    // 32 random bytes
    let r1 = uuid::Uuid::new_v4();
    let r2 = uuid::Uuid::new_v4();
    body.extend_from_slice(r1.as_bytes());
    body.extend_from_slice(r2.as_bytes());
    body.push(0x20); // 32-byte session id
    let s1 = uuid::Uuid::new_v4();
    let s2 = uuid::Uuid::new_v4();
    body.extend_from_slice(s1.as_bytes());
    body.extend_from_slice(s2.as_bytes());
    // Cipher suites (Chrome-like)
    let suites: &[u8] = &[
        0x13, 0x01, 0x13, 0x02, 0x13, 0x03, 0xc0, 0x2b, 0xc0, 0x2f, 0xcc, 0xa9, 0xcc, 0xa8, 0xc0,
        0x13, 0xc0, 0x14,
    ];
    body.extend_from_slice(&(suites.len() as u16).to_be_bytes());
    body.extend_from_slice(suites);
    body.extend_from_slice(&[0x01, 0x00]); // compression: null
    body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
    body.extend_from_slice(&exts);

    // Handshake header (type 0x01 = ClientHello, 3-byte length)
    let body_len = body.len();
    let mut hs = Vec::with_capacity(4 + body_len);
    hs.push(0x01);
    hs.push(((body_len >> 16) & 0xff) as u8);
    hs.push(((body_len >> 8) & 0xff) as u8);
    hs.push((body_len & 0xff) as u8);
    hs.extend_from_slice(&body);

    // TLS Record header (0x16 Handshake, 0x03 0x01 TLS 1.0 record version, 2-byte len)
    let mut rec = Vec::with_capacity(5 + hs.len());
    rec.extend_from_slice(&[0x16, 0x03, 0x01]);
    rec.extend_from_slice(&(hs.len() as u16).to_be_bytes());
    rec.extend_from_slice(&hs);
    rec
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FlowKey {
    src_ip: Ipv4Addr,
    src_port: u16,
    dst_ip: Ipv4Addr,
    dst_port: u16,
}

struct FlowState {
    syn_seq: Option<u32>,
    syn_ack_seq: Option<u32>,
    fake_sent: bool,
    monitor: bool,
    done: Arc<Notify>,
}

/// Handle to a running SNI-Spoofing local listener + WinDivert injector.
#[derive(Debug)]
pub struct SniSpoofRuntime {
    stop: Arc<AtomicBool>,
    pub profile: SniSpoofProfile,
    #[cfg(windows)]
    wd_handle: Arc<Mutex<Option<isize>>>,
}

impl SniSpoofRuntime {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        #[cfg(windows)]
        {
            if let Ok(mut guard) = self.wd_handle.lock() {
                if let Some(h) = guard.take() {
                    wd_close_raw(h);
                }
            }
        }
    }

    pub fn is_running(&self) -> bool {
        !self.stop.load(Ordering::SeqCst)
    }
}

impl Drop for SniSpoofRuntime {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Locate `WinDivert.dll` next to the executable's `resources/cores/windivert/` folder.
pub fn find_windivert_dll() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("resources").join("cores").join("windivert").join("WinDivert.dll"));
            candidates.push(dir.join("WinDivert.dll"));
        }
    }
    candidates.push(
        crate::storage::data_dir()
            .join("cores")
            .join("windivert")
            .join("WinDivert.dll"),
    );
    candidates.into_iter().find(|p| p.is_file())
}

/// Discover the default local IPv4 address used to reach `target`.
fn detect_local_ipv4(target: Ipv4Addr, port: u16) -> Option<Ipv4Addr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect(SocketAddrV4::new(target, port)).ok()?;
    match sock.local_addr().ok()? {
        SocketAddr::V4(v4) => Some(*v4.ip()),
        _ => None,
    }
}

/// Start the SNI-Spoofing local TCP listener + WinDivert injector for `profile`.
pub async fn start(
    profile: SniSpoofProfile,
    logs: LogBus,
) -> Result<Arc<SniSpoofRuntime>, String> {
    let connect_ip: Ipv4Addr = profile
        .connect_ip
        .trim()
        .parse()
        .map_err(|_| format!("آی‌پی مقصد نامعتبر است: {}", profile.connect_ip))?;
    if profile.fake_sni.trim().is_empty() {
        return Err("دامنه Fake SNI نمی‌تواند خالی باشد.".into());
    }
    let listen_addr = format!("{}:{}", profile.listen_host.trim(), profile.listen_port);
    let listener = TcpListener::bind(&listen_addr)
        .await
        .map_err(|e| format!("پورت محلی {listen_addr} قابل باز شدن نیست: {e}"))?;

    let local_ip = detect_local_ipv4(connect_ip, profile.connect_port)
        .ok_or_else(|| "تشخیص IP محلی کارت شبکه ممکن نشد.".to_string())?;

    let stop = Arc::new(AtomicBool::new(false));
    let flows: Arc<Mutex<HashMap<FlowKey, Arc<Mutex<FlowState>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let fake_hello = Arc::new(build_fake_client_hello(&profile.fake_sni));

    #[cfg(windows)]
    let wd_handle: Arc<Mutex<Option<isize>>> = Arc::new(Mutex::new(None));

    #[cfg(windows)]
    {
        let dll_path = find_windivert_dll().ok_or_else(|| {
            "فایل WinDivert.dll پیدا نشد (resources/cores/windivert/WinDivert.dll).".to_string()
        })?;
        let filter = format!(
            "tcp and ((ip.DstAddr == {connect_ip} and tcp.DstPort == {}) or (ip.SrcAddr == {connect_ip} and tcp.SrcPort == {}))",
            profile.connect_port, profile.connect_port
        );
        let wd = WinDivertDyn::load(&dll_path)?;
        let handle = wd.open(&filter)?;
        *wd_handle.lock().unwrap() = Some(handle);

        let stop_wd = stop.clone();
        let flows_wd = flows.clone();
        let fake_wd = fake_hello.clone();
        let logs_wd = logs.clone();
        std::thread::spawn(move || {
            run_windivert_loop(wd, handle, stop_wd, flows_wd, fake_wd, logs_wd);
        });
    }

    let rt = Arc::new(SniSpoofRuntime {
        stop: stop.clone(),
        profile: profile.clone(),
        #[cfg(windows)]
        wd_handle,
    });

    logs.app(
        LogLevel::Info,
        format!(
            "SNI Spoof فعال شد: {listen_addr} ← {}:{} (Fake SNI: {})",
            profile.connect_ip, profile.connect_port, profile.fake_sni
        ),
    );

    let stop_accept = stop.clone();
    let flows_accept = flows.clone();
    let connect_port = profile.connect_port;
    tokio::spawn(async move {
        loop {
            if stop_accept.load(Ordering::SeqCst) {
                break;
            }
            let accepted = tokio::select! {
                res = listener.accept() => res,
                _ = tokio::time::sleep(Duration::from_millis(250)) => continue,
            };
            let Ok((mut client_sock, _)) = accepted else {
                continue;
            };
            let flows_conn = flows_accept.clone();
            tokio::spawn(async move {
                let _ = handle_client(
                    &mut client_sock,
                    local_ip,
                    connect_ip,
                    connect_port,
                    flows_conn,
                )
                .await;
            });
        }
    });

    Ok(rt)
}

async fn handle_client(
    client_sock: &mut tokio::net::TcpStream,
    local_ip: Ipv4Addr,
    connect_ip: Ipv4Addr,
    connect_port: u16,
    flows: Arc<Mutex<HashMap<FlowKey, Arc<Mutex<FlowState>>>>>,
) -> std::io::Result<()> {
    let _ = client_sock.set_nodelay(true);
    let sock = TcpSocket::new_v4()?;
    sock.bind(SocketAddr::V4(SocketAddrV4::new(local_ip, 0)))?;
    let src_port = sock.local_addr()?.port();

    let key = FlowKey {
        src_ip: local_ip,
        src_port,
        dst_ip: connect_ip,
        dst_port: connect_port,
    };
    let done = Arc::new(Notify::new());
    let state = Arc::new(Mutex::new(FlowState {
        syn_seq: None,
        syn_ack_seq: None,
        fake_sent: false,
        monitor: true,
        done: done.clone(),
    }));
    flows.lock().unwrap().insert(key, state.clone());

    let remote_res = tokio::time::timeout(
        Duration::from_secs(6),
        sock.connect(SocketAddr::V4(SocketAddrV4::new(connect_ip, connect_port))),
    )
    .await;

    let mut remote_sock = match remote_res {
        Ok(Ok(s)) => s,
        _ => {
            flows.lock().unwrap().remove(&key);
            return Ok(());
        }
    };
    let _ = remote_sock.set_nodelay(true);

    // Wait up to 1.8s for WinDivert to inject the fake ClientHello and see the server's ACK.
    let _ = tokio::time::timeout(Duration::from_millis(1800), done.notified()).await;
    if let Ok(mut st) = state.lock() {
        st.monitor = false;
    }
    flows.lock().unwrap().remove(&key);

    let _ = copy_bidirectional(client_sock, &mut remote_sock).await;
    Ok(())
}

// ---------------------------------------------------------------------------
// Dynamic WinDivert 2.2 FFI (Windows only, zero build-time link dependency)
// ---------------------------------------------------------------------------

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy)]
struct WinDivertAddress {
    timestamp: i64,
    layer_event_flags: u64, // layer:8, event:8, sniffed/outbound/loopback/impostor/ipv6/csum flags
    data: [u8; 64],
}

#[cfg(windows)]
impl WinDivertAddress {
    fn zeroed() -> Self {
        Self {
            timestamp: 0,
            layer_event_flags: 0,
            data: [0u8; 64],
        }
    }

    /// In WinDivert 2.2, bit 17 of `layer_event_flags` is `Outbound` (bit 0..7=Layer, 8..15=Event, 16=Sniffed, 17=Outbound).
    fn is_outbound(&self) -> bool {
        (self.layer_event_flags & (1u64 << 17)) != 0
    }
}

#[cfg(windows)]
type FnWinDivertOpen = unsafe extern "C" fn(*const i8, i32, i16, u64) -> isize;
#[cfg(windows)]
type FnWinDivertRecv =
    unsafe extern "C" fn(isize, *mut u8, u32, *mut u32, *mut WinDivertAddress) -> i32;
#[cfg(windows)]
type FnWinDivertSend =
    unsafe extern "C" fn(isize, *const u8, u32, *mut u32, *const WinDivertAddress) -> i32;
#[cfg(windows)]
type FnWinDivertCalcChecksums =
    unsafe extern "C" fn(*mut u8, u32, *mut WinDivertAddress, u64) -> i32;
#[cfg(windows)]
type FnWinDivertClose = unsafe extern "C" fn(isize) -> i32;

#[cfg(windows)]
static WD_CLOSE_FN: once_cell::sync::OnceCell<FnWinDivertClose> = once_cell::sync::OnceCell::new();

#[cfg(windows)]
fn wd_close_raw(handle: isize) {
    if let Some(f) = WD_CLOSE_FN.get() {
        unsafe {
            let _ = f(handle);
        }
    }
}

#[cfg(windows)]
struct WinDivertDyn {
    open_fn: FnWinDivertOpen,
    recv_fn: FnWinDivertRecv,
    send_fn: FnWinDivertSend,
    checksum_fn: FnWinDivertCalcChecksums,
    close_fn: FnWinDivertClose,
}

#[cfg(windows)]
unsafe impl Send for WinDivertDyn {}

#[cfg(windows)]
impl WinDivertDyn {
    fn load(dll_path: &PathBuf) -> Result<Self, String> {
        #[link(name = "kernel32")]
        extern "system" {
            fn LoadLibraryW(lp_lib_file_name: *const u16) -> isize;
            fn GetProcAddress(h_module: isize, lp_proc_name: *const u8) -> *const std::ffi::c_void;
        }
        let wide: Vec<u16> = dll_path
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let hmod = unsafe { LoadLibraryW(wide.as_ptr()) };
        if hmod == 0 {
            return Err(format!("بارگذاری WinDivert.dll ناموفق بود ({}).", dll_path.display()));
        }
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let ptr = unsafe { GetProcAddress(hmod, concat!($name, "\0").as_ptr()) };
                if ptr.is_null() {
                    return Err(format!("تابع {} در WinDivert.dll پیدا نشد.", $name));
                }
                unsafe { std::mem::transmute::<*const std::ffi::c_void, $ty>(ptr) }
            }};
        }
        let open_fn = sym!("WinDivertOpen", FnWinDivertOpen);
        let recv_fn = sym!("WinDivertRecv", FnWinDivertRecv);
        let send_fn = sym!("WinDivertSend", FnWinDivertSend);
        let checksum_fn = sym!("WinDivertHelperCalcChecksums", FnWinDivertCalcChecksums);
        let close_fn = sym!("WinDivertClose", FnWinDivertClose);
        let _ = WD_CLOSE_FN.set(close_fn);
        Ok(Self {
            open_fn,
            recv_fn,
            send_fn,
            checksum_fn,
            close_fn,
        })
    }

    fn open(&self, filter: &str) -> Result<isize, String> {
        let cstr = std::ffi::CString::new(filter).map_err(|e| e.to_string())?;
        let handle = unsafe { (self.open_fn)(cstr.as_ptr(), 0, 0, 0) };
        if handle == -1 || handle == 0 {
            return Err(format!(
                "باز کردن درایور WinDivert ناموفق بود (اجرا با دسترسی Administrator لازم است): {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(handle)
    }

    fn send(&self, handle: isize, pkt: &mut [u8], addr: &mut WinDivertAddress, recalc: bool) {
        let mut sent = 0u32;
        unsafe {
            if recalc {
                let _ = (self.checksum_fn)(pkt.as_mut_ptr(), pkt.len() as u32, addr, 0);
            }
            let _ = (self.send_fn)(handle, pkt.as_ptr(), pkt.len() as u32, &mut sent, addr);
        }
    }
}

#[cfg(windows)]
fn run_windivert_loop(
    wd: WinDivertDyn,
    handle: isize,
    stop: Arc<AtomicBool>,
    flows: Arc<Mutex<HashMap<FlowKey, Arc<Mutex<FlowState>>>>>,
    fake_hello: Arc<Vec<u8>>,
    logs: LogBus,
) {
    let mut buf = vec![0u8; 65536];
    let mut addr = WinDivertAddress::zeroed();
    let mut recv_len = 0u32;

    while !stop.load(Ordering::SeqCst) {
        let ok = unsafe {
            (wd.recv_fn)(
                handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut recv_len,
                &mut addr,
            )
        };
        if ok == 0 {
            if !stop.load(Ordering::SeqCst) {
                logs.app(LogLevel::Warn, "SNI Spoof: حلقه WinDivert متوقف شد.");
            }
            break;
        }
        let pkt_len = recv_len as usize;
        if pkt_len < 40 {
            wd.send(handle, &mut buf[..pkt_len], &mut addr, false);
            continue;
        }

        // Parse IPv4 header
        let ver = buf[0] >> 4;
        if ver != 4 {
            wd.send(handle, &mut buf[..pkt_len], &mut addr, false);
            continue;
        }
        let ihl = ((buf[0] & 0x0f) as usize) * 4;
        if ihl < 20 || pkt_len < ihl + 20 || buf[9] != 6 {
            wd.send(handle, &mut buf[..pkt_len], &mut addr, false);
            continue;
        }
        let src_ip = Ipv4Addr::new(buf[12], buf[13], buf[14], buf[15]);
        let dst_ip = Ipv4Addr::new(buf[16], buf[17], buf[18], buf[19]);
        let tcp = &buf[ihl..pkt_len];
        let src_port = u16::from_be_bytes([tcp[0], tcp[1]]);
        let dst_port = u16::from_be_bytes([tcp[2], tcp[3]]);
        let seq_num = u32::from_be_bytes([tcp[4], tcp[5], tcp[6], tcp[7]]);
        let ack_num = u32::from_be_bytes([tcp[8], tcp[9], tcp[10], tcp[11]]);
        let tcp_hdr_len = ((tcp[12] >> 4) as usize) * 4;
        let flags = tcp[13];
        let is_syn = (flags & 0x02) != 0;
        let is_ack = (flags & 0x10) != 0;
        let is_rst = (flags & 0x04) != 0;
        let is_fin = (flags & 0x01) != 0;
        let payload_len = pkt_len.saturating_sub(ihl + tcp_hdr_len);

        let outbound = addr.is_outbound();
        let key = if outbound {
            FlowKey {
                src_ip,
                src_port,
                dst_ip,
                dst_port,
            }
        } else {
            FlowKey {
                src_ip: dst_ip,
                src_port: dst_port,
                dst_ip: src_ip,
                dst_port: src_port,
            }
        };

        let flow_arc = flows.lock().unwrap().get(&key).cloned();
        let Some(flow_arc) = flow_arc else {
            wd.send(handle, &mut buf[..pkt_len], &mut addr, false);
            continue;
        };

        let mut should_forward = true;
        let mut inject_fake: Option<(Vec<u8>, WinDivertAddress)> = None;

        if let Ok(mut st) = flow_arc.lock() {
            if st.monitor {
                if outbound {
                    if is_syn && !is_ack && !is_rst && !is_fin && payload_len == 0 {
                        st.syn_seq = Some(seq_num);
                    } else if is_ack && !is_syn && !is_rst && !is_fin && payload_len == 0 {
                        if let (Some(syn_s), Some(sa_s)) = (st.syn_seq, st.syn_ack_seq) {
                            if seq_num == syn_s.wrapping_add(1) && ack_num == sa_s.wrapping_add(1) {
                                // Craft out-of-window fake TLS ClientHello (`wrong_seq` method)
                                let mut fake_pkt = Vec::with_capacity(ihl + tcp_hdr_len + fake_hello.len());
                                fake_pkt.extend_from_slice(&buf[..ihl + tcp_hdr_len]);
                                fake_pkt.extend_from_slice(&fake_hello);
                                let new_total = fake_pkt.len() as u16;
                                fake_pkt[2..4].copy_from_slice(&new_total.to_be_bytes());
                                let ident = u16::from_be_bytes([fake_pkt[4], fake_pkt[5]]).wrapping_add(1);
                                fake_pkt[4..6].copy_from_slice(&ident.to_be_bytes());
                                let fake_seq = syn_s
                                    .wrapping_add(1)
                                    .wrapping_sub(fake_hello.len() as u32);
                                fake_pkt[ihl + 4..ihl + 8].copy_from_slice(&fake_seq.to_be_bytes());
                                fake_pkt[ihl + 13] |= 0x18; // PSH + ACK
                                st.fake_sent = true;
                                inject_fake = Some((fake_pkt, addr));
                            }
                        }
                    }
                } else {
                    if is_syn && is_ack && !is_rst && !is_fin && payload_len == 0 {
                        st.syn_ack_seq = Some(seq_num);
                    } else if is_ack && !is_syn && !is_rst && !is_fin && payload_len == 0 && st.fake_sent {
                        if let (Some(syn_s), Some(sa_s)) = (st.syn_seq, st.syn_ack_seq) {
                            if seq_num == sa_s.wrapping_add(1) && ack_num == syn_s.wrapping_add(1) {
                                // Server rejected out-of-window fake ClientHello with a dup-ACK!
                                // Drop this ACK and release the real TLS handshake.
                                st.monitor = false;
                                st.done.notify_one();
                                should_forward = false;
                            }
                        }
                    }
                }
            }
        }

        if should_forward {
            wd.send(handle, &mut buf[..pkt_len], &mut addr, false);
        }
        if let Some((mut fake_pkt, mut fake_addr)) = inject_fake {
            std::thread::sleep(Duration::from_millis(1));
            wd.send(handle, &mut fake_pkt, &mut fake_addr, true);
        }
    }

    unsafe {
        let _ = (wd.close_fn)(handle);
    }
}
