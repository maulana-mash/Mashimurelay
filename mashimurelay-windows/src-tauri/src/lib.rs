use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::Manager;

const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 15 * 1024 * 1024;
const HTTP_IO_TIMEOUT: Duration = Duration::from_secs(15);
const ALLOWED_SAVE_EXTENSIONS: &[&str] = &["smrl", "srelay", "json", "txt"];

static CLI_ARG_CONSUMED: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize, Debug)]
pub struct OpenFileResponse {
    pub file_name: String,
    pub file_path: String,
    pub content: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct SystemAppInfo {
    pub name: String,
    pub version: String,
    pub os: String,
    pub arch: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SubmissionRecord {
    pub student_name: String,
    pub presensi_no: String,
    pub filename: String,
    pub file_path: String,
    pub timestamp: String,
    pub content: String,
    #[serde(default)]
    pub revision: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ClassroomServerInfo {
    pub ip: String,
    pub port: u16,
    pub url: String,
    pub task_name: String,
    pub save_dir: String,
    #[serde(default)]
    pub exam_mode: bool,
    #[serde(default)]
    pub has_jobsheet: bool,
    #[serde(default)]
    pub jobsheet_name: Option<String>,
    #[serde(default)]
    pub has_modules: bool,
    #[serde(default)]
    pub modules_count: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ClassroomStatusResponse {
    pub running: bool,
    pub server_info: Option<ClassroomServerInfo>,
    pub submissions: Vec<SubmissionRecord>,
    pub exam_mode: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct FirewallStatusResponse {
    pub status: String, // "allowed" | "blocked" | "partial" | "unconfigured" | "unknown"
    pub exe_path: String,
    pub detail: String,
}

pub struct AppClassroomState {
    pub running: Arc<AtomicBool>,
    pub session_token: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    pub server_info: Arc<Mutex<Option<ClassroomServerInfo>>>,
    pub task_json: Arc<Mutex<String>>,
    pub submissions: Arc<Mutex<Vec<SubmissionRecord>>>,
    pub save_dir: Arc<Mutex<String>>,
    pub active_port: Arc<Mutex<u16>>,
    pub exam_mode: Arc<AtomicBool>,
    pub jobsheet_bytes: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    pub jobsheet_filename: Arc<Mutex<Option<String>>>,
    pub modules_json: Arc<Mutex<Option<String>>>,
    pub modules_count: Arc<Mutex<usize>>,
}

fn is_virtual_adapter_name(alias: &str) -> bool {
    let lower = alias.to_ascii_lowercase();
    const VIRTUAL_MARKERS: &[&str] = &[
        "vethernet",
        "wsl",
        "hyper-v",
        "vmware",
        "virtualbox",
        "vbox",
        "docker",
        "tailscale",
        "zerotier",
        "wireguard",
        "warp",
        "openvpn",
        "nordlynx",
        "tap-windows",
        "radmin",
        "hamachi",
        "loopback",
        "bluetooth",
        "pdanet",
    ];
    VIRTUAL_MARKERS.iter().any(|m| lower.contains(m))
}

fn is_private_rfc1918(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168)
}

fn is_cgnat_or_special(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (a == 100 && (64..=127).contains(&b))
}

fn select_best_ipv4(candidates: &[(String, String)]) -> Option<String> {
    let mut best: Option<(u8, String)> = None;

    for (alias, raw_ip) in candidates {
        let Ok(ip) = raw_ip.trim().parse::<Ipv4Addr>() else {
            continue;
        };
        if is_cgnat_or_special(ip) || is_virtual_adapter_name(alias) {
            continue;
        }
        let [a, b, c, _] = ip.octets();
        let lower_alias = alias.to_ascii_lowercase();

        let priority = if a == 192 && b == 168 && c == 137 {
            // Prioritas 1: Windows 10/11 Mobile Hotspot
            1
        } else if is_private_rfc1918(ip)
            && (lower_alias.contains("wi-fi")
                || lower_alias.contains("wifi")
                || lower_alias.contains("wlan")
                || lower_alias.contains("wireless"))
        {
            // Prioritas 2: Adapter Wi-Fi fisik (termasuk router lab offline MikroTik 192.168.88.x)
            2
        } else if is_private_rfc1918(ip) {
            // Prioritas 3: Ethernet / LAN fisik privat RFC1918
            3
        } else {
            // Prioritas 4: IPv4 non-virtual lainnya
            4
        };

        if best.as_ref().map(|(p, _)| priority < *p).unwrap_or(true) {
            best = Some((priority, ip.to_string()));
        }
    }

    best.map(|(_, ip)| ip)
}

#[cfg(target_os = "windows")]
fn enumerate_windows_ipv4_adapters() -> Vec<(String, String)> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let Ok(output) = std::process::Command::new("netsh")
        .args(["interface", "ipv4", "show", "ipaddresses"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let mut results = Vec::new();
    let mut current_alias = String::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Header baris antarmuka, mis: "Interface 14: Wi-Fi" atau "Antarmuka 14: Wi-Fi"
        if let Some(colon_idx) = trimmed.find(':') {
            let prefix = &trimmed[..colon_idx];
            if prefix.split_whitespace().count() == 2
                && prefix
                    .split_whitespace()
                    .nth(1)
                    .map(|n| n.chars().all(|c| c.is_ascii_digit()))
                    .unwrap_or(false)
            {
                current_alias = trimmed[colon_idx + 1..].trim().to_string();
                continue;
            }
        }
        if !current_alias.is_empty() {
            if let Some(last_tok) = trimmed.split_whitespace().last() {
                if last_tok.parse::<Ipv4Addr>().is_ok() {
                    results.push((current_alias.clone(), last_tok.to_string()));
                }
            }
        }
    }

    results
}

#[cfg(not(target_os = "windows"))]
fn enumerate_windows_ipv4_adapters() -> Vec<(String, String)> {
    Vec::new()
}

fn get_local_ip() -> String {
    let adapters = enumerate_windows_ipv4_adapters();
    if let Some(ip) = select_best_ipv4(&adapters) {
        return ip;
    }

    let targets = [
        "192.168.137.1:80", // Windows 10/11 Mobile Hotspot
        "192.168.43.1:80",  // Android Hotspot
        "172.20.10.1:80",   // iOS Hotspot
        "192.168.88.1:80",  // MikroTik RouterOS Lab Default
        "192.168.2.1:80",   // Offline Lab Router Subnet 2
        "192.168.1.1:80",   // Standard Router Subnet 1
        "192.168.0.1:80",   // Standard Router Subnet 0
        "192.168.11.1:80",  // School/Lab Wi-Fi Subnet 11
        "192.168.100.1:80", // Fiber/ONT Subnet 100
        "10.0.0.1:80",      // Enterprise LAN 10.x
        "8.8.8.8:80",       // Public DNS 1
        "1.1.1.1:80",       // Public DNS 2
    ];

    for target in targets {
        if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
            if socket.connect(target).is_ok() {
                if let Ok(addr) = socket.local_addr() {
                    if let std::net::IpAddr::V4(v4) = addr.ip() {
                        if !is_cgnat_or_special(v4) {
                            return v4.to_string();
                        }
                    }
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

fn sanitize_filename_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_underscore = false;
    for c in input.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' {
            out.push(c);
            prev_underscore = false;
        } else if (c == '_' || c.is_whitespace()) && !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    out.trim_matches('_').to_string()
}

fn build_submission_filename(presensi_no: &str, student_name: &str) -> String {
    let clean_p = sanitize_filename_segment(presensi_no);
    let clean_n = sanitize_filename_segment(student_name);
    match (clean_p.is_empty(), clean_n.is_empty()) {
        (false, false) => format!("{}_{}.smrl", clean_p, clean_n),
        (true, false) => format!("{}.smrl", clean_n),
        (false, true) => format!("Siswa_{}.smrl", clean_p),
        (true, true) => "Tugas_Siswa.smrl".to_string(),
    }
}

fn sanitize_jobsheet_filename(raw: &str) -> String {
    let base = raw.rsplit(|c| c == '/' || c == '\\').next().unwrap_or("jobsheet.pdf");
    let cleaned: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '))
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.');
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(".pdf") {
        "jobsheet.pdf".to_string()
    } else if trimmed.to_ascii_lowercase().ends_with(".pdf") {
        trimmed.to_string()
    } else {
        format!("{}.pdf", trimmed)
    }
}

fn normalize_presensi(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return String::new();
    }
    let stripped = trimmed.trim_start_matches('0');
    if stripped.is_empty() {
        "0".to_string()
    } else {
        stripped.to_ascii_lowercase()
    }
}

fn normalize_student_name(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn find_existing_submission(
    subs: &[SubmissionRecord],
    presensi_no: &str,
    student_name: &str,
    is_exam: bool,
) -> Option<usize> {
    let norm_p = normalize_presensi(presensi_no);
    let norm_n = normalize_student_name(student_name);

    subs.iter().position(|r| {
        let p_match = !norm_p.is_empty() && normalize_presensi(&r.presensi_no) == norm_p;
        let n_match = !norm_n.is_empty() && normalize_student_name(&r.student_name) == norm_n;
        if is_exam {
            p_match || n_match
        } else if !norm_p.is_empty() && !norm_n.is_empty() {
            p_match && n_match
        } else if !norm_p.is_empty() {
            p_match
        } else if !norm_n.is_empty() {
            n_match
        } else {
            false
        }
    })
}

fn sanitize_save_extension(ext: &str) -> &'static str {
    let normalized = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    ALLOWED_SAVE_EXTENSIONS
        .iter()
        .copied()
        .find(|allowed| *allowed == normalized)
        .unwrap_or("smrl")
}

#[cfg(target_os = "windows")]
fn current_local_time_string() -> String {
    #[repr(C)]
    struct SystemTimeWin {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }

    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
    }

    let mut st = SystemTimeWin {
        w_year: 0,
        w_month: 0,
        w_day_of_week: 0,
        w_day: 0,
        w_hour: 0,
        w_minute: 0,
        w_second: 0,
        w_milliseconds: 0,
    };
    unsafe {
        GetLocalTime(&mut st);
    }
    format!("{:02}:{:02}:{:02}", st.w_hour, st.w_minute, st.w_second)
}

#[cfg(not(target_os = "windows"))]
fn current_local_time_string() -> String {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    format!(
        "{:02}:{:02}:{:02}",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60
    )
}

fn get_default_save_dir(task_name: &str) -> std::path::PathBuf {
    let mut base = if let Ok(doc) = std::env::var("USERPROFILE") {
        std::path::PathBuf::from(doc).join("Documents")
    } else {
        std::path::PathBuf::from(".")
    };
    base.push("Mashimurelay");
    base.push("Tugas_Siswa");
    let safe_name = sanitize_filename_segment(task_name);
    base.push(if safe_name.is_empty() {
        "Tugas_Praktikum"
    } else {
        &safe_name
    });
    base
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    for i in 0..buf.len() {
        if i + 4 <= buf.len() && &buf[i..i + 4] == b"\r\n\r\n" {
            return Some((i, i + 4));
        }
        if i + 2 <= buf.len() && &buf[i..i + 2] == b"\n\n" {
            return Some((i, i + 2));
        }
    }
    None
}

fn write_json_response(
    stream: &mut TcpStream,
    status_line: &str,
    extra_headers: &str,
    body: &serde_json::Value,
) -> std::io::Result<()> {
    let body_str = body.to_string();
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
        status_line,
        extra_headers,
        body_str.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body_str.as_bytes())
}

#[allow(clippy::too_many_arguments)]
fn handle_http_client(
    stream: &mut TcpStream,
    task_json_ref: Arc<Mutex<String>>,
    submissions_ref: Arc<Mutex<Vec<SubmissionRecord>>>,
    save_dir_ref: Arc<Mutex<String>>,
    exam_mode_ref: Arc<AtomicBool>,
    jobsheet_bytes_ref: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    jobsheet_filename_ref: Arc<Mutex<Option<String>>>,
    modules_json_ref: Arc<Mutex<Option<String>>>,
    modules_count_ref: Arc<Mutex<usize>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let _ = stream.set_read_timeout(Some(HTTP_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HTTP_IO_TIMEOUT));

    let mut raw_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut header_bounds: Option<(usize, usize)> = None;
    let mut chunk = [0u8; 4096];

    while header_bounds.is_none() {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            if raw_buf.is_empty() {
                return Ok(());
            }
            write_json_response(
                stream,
                "400 Bad Request",
                "",
                &json!({"status": "error", "message": "Header HTTP tidak lengkap."}),
            )?;
            return Ok(());
        }
        raw_buf.extend_from_slice(&chunk[..n]);
        header_bounds = find_header_end(&raw_buf);
        if header_bounds.is_none() && raw_buf.len() > MAX_HTTP_HEADER_BYTES {
            write_json_response(
                stream,
                "431 Request Header Fields Too Large",
                "",
                &json!({"status": "error", "message": "Ukuran header HTTP melebihi batas 16 KB."}),
            )?;
            return Ok(());
        }
    }

    let (header_end, body_start) = header_bounds.unwrap();
    if header_end > MAX_HTTP_HEADER_BYTES {
        write_json_response(
            stream,
            "431 Request Header Fields Too Large",
            "",
            &json!({"status": "error", "message": "Ukuran header HTTP melebihi batas 16 KB."}),
        )?;
        return Ok(());
    }

    let header_str = String::from_utf8_lossy(&raw_buf[..header_end]);
    let mut lines = header_str.lines();
    let first_line = lines.next().unwrap_or("");
    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }

    let method = parts[0];
    let path = parts[1];
    let is_exam = exam_mode_ref.load(Ordering::SeqCst);

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Expose-Headers: X-Exam-Mode, X-Has-Jobsheet, X-Jobsheet-Name, X-Has-Modules, X-Modules-Count\r\nConnection: close\r\n\r\n";
        stream.write_all(resp.as_bytes())?;
        return Ok(());
    }

    if method == "GET" && (path == "/task.smrl" || path == "/") {
        let content = task_json_ref.lock().unwrap().clone();
        let content_bytes = content.as_bytes();
        let js_name_val = jobsheet_filename_ref
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_default();
        let has_js = jobsheet_bytes_ref.lock().unwrap().is_some();
        let mod_count = *modules_count_ref.lock().unwrap();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Expose-Headers: X-Exam-Mode, X-Has-Jobsheet, X-Jobsheet-Name, X-Has-Modules, X-Modules-Count\r\nX-Exam-Mode: {}\r\nX-Has-Jobsheet: {}\r\nX-Jobsheet-Name: {}\r\nX-Has-Modules: {}\r\nX-Modules-Count: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            is_exam,
            has_js,
            js_name_val,
            mod_count > 0,
            mod_count,
            content_bytes.len()
        );
        stream.write_all(resp.as_bytes())?;
        stream.write_all(content_bytes)?;
        return Ok(());
    }

    if method == "GET" && path == "/info" {
        let js_name_val = jobsheet_filename_ref
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_default();
        let has_js = jobsheet_bytes_ref.lock().unwrap().is_some();
        let mod_count = *modules_count_ref.lock().unwrap();
        let has_mods = mod_count > 0;
        let body = json!({
            "status": "ok",
            "exam_mode": is_exam,
            "has_jobsheet": has_js,
            "jobsheet_name": js_name_val,
            "has_modules": has_mods,
            "modules_count": mod_count
        });
        let extra = format!(
            "Access-Control-Expose-Headers: X-Exam-Mode, X-Has-Jobsheet, X-Jobsheet-Name, X-Has-Modules, X-Modules-Count\r\nX-Exam-Mode: {}\r\nX-Has-Jobsheet: {}\r\nX-Jobsheet-Name: {}\r\nX-Has-Modules: {}\r\nX-Modules-Count: {}\r\n",
            is_exam, has_js, js_name_val, has_mods, mod_count
        );
        write_json_response(stream, "200 OK", &extra, &body)?;
        return Ok(());
    }

    if method == "GET" && (path == "/modules.json" || path == "/modules") {
        let mods_opt = modules_json_ref.lock().unwrap().clone();
        let mod_count = *modules_count_ref.lock().unwrap();
        let body = mods_opt.unwrap_or_else(|| "[]".to_string());
        let body_bytes = body.as_bytes();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Expose-Headers: X-Has-Modules, X-Modules-Count\r\nX-Has-Modules: {}\r\nX-Modules-Count: {}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            mod_count > 0,
            mod_count,
            body_bytes.len()
        );
        stream.write_all(resp.as_bytes())?;
        stream.write_all(body_bytes)?;
        return Ok(());
    }

    if method == "GET" && (path == "/jobsheet.pdf" || path == "/jobsheet") {
        let js_bytes_opt = jobsheet_bytes_ref.lock().unwrap().clone();
        let js_name_opt = jobsheet_filename_ref.lock().unwrap().clone();
        match js_bytes_opt {
            Some(bytes) => {
                let filename = js_name_opt.unwrap_or_else(|| "jobsheet.pdf".to_string());
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: {}\r\nContent-Disposition: inline; filename=\"{}\"\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Expose-Headers: X-Exam-Mode, X-Has-Jobsheet, X-Jobsheet-Name\r\nX-Has-Jobsheet: true\r\nX-Jobsheet-Name: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    bytes.len(),
                    filename,
                    filename
                );
                stream.write_all(header.as_bytes())?;
                stream.write_all(&bytes)?;
                return Ok(());
            }
            None => {
                write_json_response(
                    stream,
                    "404 Not Found",
                    "Access-Control-Expose-Headers: X-Exam-Mode, X-Has-Jobsheet\r\nX-Has-Jobsheet: false\r\n",
                    &json!({"error": "Jobsheet tidak tersedia"}),
                )?;
                return Ok(());
            }
        }
    }

    if method == "POST" && path == "/submit" {
        let mut content_length: Option<usize> = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("content-length") {
                    if let Ok(val) = v.trim().parse::<usize>() {
                        content_length = Some(val);
                    }
                }
            }
        }

        let Some(expected_len) = content_length else {
            write_json_response(
                stream,
                "400 Bad Request",
                "",
                &json!({"status": "error", "message": "Header Content-Length tidak valid atau tidak ditemukan."}),
            )?;
            return Ok(());
        };

        if expected_len > MAX_HTTP_BODY_BYTES {
            write_json_response(
                stream,
                "413 Payload Too Large",
                "",
                &json!({"status": "error", "message": "Ukuran kiriman melebihi batas maksimum 15 MB."}),
            )?;
            return Ok(());
        }

        let mut body_bytes = raw_buf[body_start..].to_vec();
        if body_bytes.len() > expected_len {
            body_bytes.truncate(expected_len);
        }
        while body_bytes.len() < expected_len {
            let remaining = expected_len - body_bytes.len();
            let to_read = remaining.min(8192);
            let mut body_chunk = [0u8; 8192];
            let n = stream.read(&mut body_chunk[..to_read])?;
            if n == 0 {
                break;
            }
            body_bytes.extend_from_slice(&body_chunk[..n]);
        }

        if body_bytes.len() != expected_len {
            write_json_response(
                stream,
                "400 Bad Request",
                "",
                &json!({"status": "error", "message": "Data kiriman terpotong sebelum selesai diterima server."}),
            )?;
            return Ok(());
        }

        let Ok(payload) = serde_json::from_slice::<serde_json::Value>(&body_bytes) else {
            write_json_response(
                stream,
                "400 Bad Request",
                "",
                &json!({"status": "error", "message": "Format JSON kiriman tidak valid."}),
            )?;
            return Ok(());
        };

        let s_name = payload
            .get("student_name")
            .and_then(|v| v.as_str())
            .unwrap_or("Siswa")
            .trim()
            .to_string();
        let p_no = payload
            .get("presensi_no")
            .and_then(|v| v.as_str())
            .unwrap_or("-")
            .trim()
            .to_string();
        let s_content = payload
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        // Dekode PDF Base64 di luar kuncian Mutex agar tidak memblokir kiriman siswa lain
        let decoded_pdf = payload
            .get("pdf_base64")
            .and_then(|v| v.as_str())
            .filter(|b64| !b64.trim().is_empty())
            .and_then(|b64| base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok());

        // Kunci singkat #1: cek cepat Mode Ujian & tentukan nama berkas aman server-side
        let safe_filename = {
            let subs = submissions_ref.lock().unwrap();
            let existing_pos = find_existing_submission(&subs, &p_no, &s_name, is_exam);
            if is_exam && existing_pos.is_some() {
                drop(subs);
                write_json_response(
                    stream,
                    "403 Forbidden",
                    "",
                    &json!({
                        "status": "locked",
                        "message": "Mode Ujian aktif: Tugas Anda telah dikumpulkan sebelumnya dan telah dikunci. Pengumpulan ulang tidak diizinkan."
                    }),
                )?;
                return Ok(());
            }
            match existing_pos {
                Some(pos) => subs[pos].filename.clone(),
                None => build_submission_filename(&p_no, &s_name),
            }
        };

        // Tulis berkas .smrl & .pdf di luar kuncian Mutex submissions
        let save_dir = save_dir_ref.lock().unwrap().clone();
        if let Err(e) = fs::create_dir_all(&save_dir) {
            write_json_response(
                stream,
                "500 Internal Server Error",
                "",
                &json!({
                    "status": "error",
                    "message": format!("Gagal membuat folder penyimpanan tugas di laptop guru: {}", e)
                }),
            )?;
            return Ok(());
        }

        let file_path = std::path::PathBuf::from(&save_dir).join(&safe_filename);
        if let Err(e) = fs::write(&file_path, &s_content) {
            write_json_response(
                stream,
                "500 Internal Server Error",
                "",
                &json!({
                    "status": "error",
                    "message": format!("Gagal menyimpan berkas sirkuit ke disk laptop guru: {}", e)
                }),
            )?;
            return Ok(());
        }

        if let Some(pdf_bytes) = decoded_pdf {
            let pdf_filename = if let Some(stem) = safe_filename.strip_suffix(".smrl") {
                format!("{}.pdf", stem)
            } else {
                format!("{}.pdf", safe_filename)
            };
            let pdf_path = std::path::PathBuf::from(&save_dir).join(&pdf_filename);
            if let Err(e) = fs::write(&pdf_path, &pdf_bytes) {
                write_json_response(
                    stream,
                    "500 Internal Server Error",
                    "",
                    &json!({
                        "status": "error",
                        "message": format!("Gagal menyimpan laporan PDF ke disk laptop guru: {}", e)
                    }),
                )?;
                return Ok(());
            }
        }

        let time_str = current_local_time_string();

        // Kunci singkat #2: re-check Mode Ujian terhadap race double-tap & update daftar submissions
        let rev = {
            let mut subs = submissions_ref.lock().unwrap();
            let existing_pos = find_existing_submission(&subs, &p_no, &s_name, is_exam);
            if is_exam && existing_pos.is_some() {
                drop(subs);
                write_json_response(
                    stream,
                    "403 Forbidden",
                    "",
                    &json!({
                        "status": "locked",
                        "message": "Mode Ujian aktif: Tugas Anda telah dikumpulkan sebelumnya dan telah dikunci. Pengumpulan ulang tidak diizinkan."
                    }),
                )?;
                return Ok(());
            }

            let rev = match existing_pos {
                Some(pos) => subs[pos].revision + 1,
                None => 1,
            };

            let rec = SubmissionRecord {
                student_name: s_name,
                presensi_no: p_no,
                filename: safe_filename,
                file_path: file_path.to_string_lossy().to_string(),
                timestamp: time_str,
                content: s_content,
                revision: rev,
            };

            if let Some(pos) = existing_pos {
                subs[pos] = rec;
            } else {
                subs.push(rec);
            }
            rev
        };

        let msg = if is_exam {
            "Tugas berhasil dikumpulkan dan dikunci untuk penilaian ujian."
        } else if rev > 1 {
            "Tugas perbaikan (revisi) berhasil diterima guru."
        } else {
            "Tugas berhasil diterima guru."
        };

        write_json_response(
            stream,
            "200 OK",
            "",
            &json!({
                "status": "ok",
                "message": msg,
                "revision": rev,
                "exam_mode": is_exam
            }),
        )?;
        return Ok(());
    }

    let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot Found";
    stream.write_all(resp.as_bytes())?;
    Ok(())
}

fn apply_running_server_update(
    state: &AppClassroomState,
    task_name: &str,
    circuit_content: String,
    fresh_ip: String,
    has_js: bool,
    js_name: Option<String>,
    has_mods: bool,
    mod_count: usize,
) -> Option<ClassroomServerInfo> {
    *state.task_json.lock().unwrap() = circuit_content;
    let mut info = state.server_info.lock().unwrap().clone()?;

    info.ip = fresh_ip.clone();
    info.url = format!("http://{}:{}/task.smrl", fresh_ip, info.port);
    info.exam_mode = state.exam_mode.load(Ordering::SeqCst);
    info.has_jobsheet = has_js;
    info.jobsheet_name = js_name;
    info.has_modules = has_mods;
    info.modules_count = mod_count;

    if info.task_name != task_name {
        info.task_name = task_name.to_string();
        let target_dir = get_default_save_dir(task_name);
        let _ = fs::create_dir_all(&target_dir);
        let dir_str = target_dir.to_string_lossy().to_string();
        *state.save_dir.lock().unwrap() = dir_str.clone();
        info.save_dir = dir_str;
        state.submissions.lock().unwrap().clear();
    }

    *state.server_info.lock().unwrap() = Some(info.clone());
    Some(info)
}

fn shutdown_classroom_server(state: &AppClassroomState) {
    let was_running = state.running.swap(false, Ordering::SeqCst);
    if let Some(token) = state.session_token.lock().unwrap().take() {
        token.store(false, Ordering::SeqCst);
    }
    if was_running {
        let port = *state.active_port.lock().unwrap();
        let _ = TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            Duration::from_millis(300),
        );
        *state.server_info.lock().unwrap() = None;
    }
    *state.jobsheet_bytes.lock().unwrap() = None;
    *state.jobsheet_filename.lock().unwrap() = None;
    *state.modules_json.lock().unwrap() = None;
    *state.modules_count.lock().unwrap() = 0;
    state.submissions.lock().unwrap().clear();
}

#[tauri::command]
fn start_classroom_server(
    task_name: String,
    circuit_content: String,
    jobsheet_base64: Option<String>,
    jobsheet_filename: Option<String>,
    modules_json: Option<String>,
    state: tauri::State<AppClassroomState>,
) -> Result<ClassroomServerInfo, String> {
    let mut js_bytes: Option<Arc<Vec<u8>>> = None;
    let mut js_name: Option<String> = None;

    if let Some(ref b64) = jobsheet_base64 {
        if !b64.trim().is_empty() {
            let pure_b64 = match b64.find(',') {
                Some(idx) if b64[..idx].contains("base64") => &b64[idx + 1..],
                _ => b64.trim(),
            };
            if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(pure_b64) {
                if !decoded.is_empty() && decoded.len() <= 25 * 1024 * 1024 {
                    let raw_name = jobsheet_filename.as_deref().unwrap_or("jobsheet.pdf");
                    let safe_name = sanitize_jobsheet_filename(raw_name);
                    js_bytes = Some(Arc::new(decoded));
                    js_name = Some(safe_name);
                }
            }
        }
    }

    let mut clean_mods_json: Option<String> = None;
    let mut mod_count: usize = 0;
    if let Some(ref mj) = modules_json {
        let trimmed = mj.trim();
        if !trimmed.is_empty() {
            if let Ok(serde_json::Value::Array(arr)) =
                serde_json::from_str::<serde_json::Value>(trimmed)
            {
                if !arr.is_empty() {
                    mod_count = arr.len();
                    clean_mods_json = Some(trimmed.to_string());
                }
            }
        }
    }
    let has_mods = mod_count > 0;
    let has_js = js_bytes.is_some();

    *state.jobsheet_bytes.lock().unwrap() = js_bytes;
    *state.jobsheet_filename.lock().unwrap() = js_name.clone();
    *state.modules_json.lock().unwrap() = clean_mods_json;
    *state.modules_count.lock().unwrap() = mod_count;

    if state.running.load(Ordering::SeqCst) {
        let fresh_ip = get_local_ip();
        if let Some(info) = apply_running_server_update(
            &state,
            &task_name,
            circuit_content.clone(),
            fresh_ip,
            has_js,
            js_name.clone(),
            has_mods,
            mod_count,
        ) {
            return Ok(info);
        }
    }

    let ip = get_local_ip();
    let port_start = 8765;
    let mut listener_opt = None;
    let mut bound_port = port_start;

    for p in port_start..port_start + 20 {
        if let Ok(l) = TcpListener::bind(("0.0.0.0", p)) {
            listener_opt = Some(l);
            bound_port = p;
            break;
        }
    }

    let listener = match listener_opt {
        Some(l) => l,
        None => return Err("Tidak dapat membuka port jaringan (8765-8785)".to_string()),
    };

    let target_dir = get_default_save_dir(&task_name);
    let _ = fs::create_dir_all(&target_dir);
    let dir_str = target_dir.to_string_lossy().to_string();

    let server_url = format!("http://{}:{}/task.smrl", ip, bound_port);
    let is_exam = state.exam_mode.load(Ordering::SeqCst);
    let info = ClassroomServerInfo {
        ip: ip.clone(),
        port: bound_port,
        url: server_url,
        task_name: task_name.clone(),
        save_dir: dir_str.clone(),
        exam_mode: is_exam,
        has_jobsheet: has_js,
        jobsheet_name: js_name,
        has_modules: has_mods,
        modules_count: mod_count,
    };

    // Token hidup/mati unik khusus sesi ini agar tidak terjadi race dengan sesi sebelumnya
    let session_running = Arc::new(AtomicBool::new(true));
    if let Some(old_token) = state
        .session_token
        .lock()
        .unwrap()
        .replace(session_running.clone())
    {
        old_token.store(false, Ordering::SeqCst);
    }

    *state.task_json.lock().unwrap() = circuit_content;
    *state.save_dir.lock().unwrap() = dir_str;
    *state.server_info.lock().unwrap() = Some(info.clone());
    *state.active_port.lock().unwrap() = bound_port;
    state.submissions.lock().unwrap().clear();
    state.running.store(true, Ordering::SeqCst);

    let task_json_ref = state.task_json.clone();
    let submissions_ref = state.submissions.clone();
    let save_dir_ref = state.save_dir.clone();
    let exam_mode_ref = state.exam_mode.clone();
    let jobsheet_bytes_ref = state.jobsheet_bytes.clone();
    let jobsheet_filename_ref = state.jobsheet_filename.clone();
    let modules_json_ref = state.modules_json.clone();
    let modules_count_ref = state.modules_count.clone();

    thread::spawn(move || {
        let _ = listener.set_nonblocking(false);
        while session_running.load(Ordering::SeqCst) {
            if let Ok((mut stream, _)) = listener.accept() {
                if !session_running.load(Ordering::SeqCst) {
                    break;
                }
                let t_json = task_json_ref.clone();
                let subs = submissions_ref.clone();
                let s_dir = save_dir_ref.clone();
                let e_mode = exam_mode_ref.clone();
                let js_b = jobsheet_bytes_ref.clone();
                let js_f = jobsheet_filename_ref.clone();
                let m_json = modules_json_ref.clone();
                let m_cnt = modules_count_ref.clone();

                thread::spawn(move || {
                    let _ = handle_http_client(
                        &mut stream,
                        t_json,
                        subs,
                        s_dir,
                        e_mode,
                        js_b,
                        js_f,
                        m_json,
                        m_cnt,
                    );
                });
            }
        }
    });

    Ok(info)
}

#[tauri::command]
fn stop_classroom_server(state: tauri::State<AppClassroomState>) -> Result<(), String> {
    shutdown_classroom_server(&state);
    Ok(())
}

#[tauri::command]
fn get_classroom_status(
    state: tauri::State<AppClassroomState>,
) -> Result<ClassroomStatusResponse, String> {
    let running = state.running.load(Ordering::SeqCst);
    let server_info = state.server_info.lock().unwrap().clone();
    let submissions = state.submissions.lock().unwrap().clone();
    let exam_mode = state.exam_mode.load(Ordering::SeqCst);
    Ok(ClassroomStatusResponse {
        running,
        server_info,
        submissions,
        exam_mode,
    })
}

#[tauri::command]
fn set_classroom_exam_mode(
    exam_mode: bool,
    state: tauri::State<AppClassroomState>,
) -> Result<bool, String> {
    state.exam_mode.store(exam_mode, Ordering::SeqCst);
    if let Some(info) = state.server_info.lock().unwrap().as_mut() {
        info.exam_mode = exam_mode;
    }
    Ok(exam_mode)
}

#[tauri::command]
fn open_classroom_folder(state: tauri::State<AppClassroomState>) -> Result<(), String> {
    let dir = state.save_dir.lock().unwrap().clone();
    if !dir.is_empty() {
        let p = std::path::Path::new(&dir);
        let _ = std::fs::create_dir_all(p);
        let _ = std::process::Command::new("explorer").arg(p).spawn();
    }
    Ok(())
}

#[tauri::command]
fn select_classroom_folder(
    state: tauri::State<AppClassroomState>,
) -> Result<Option<String>, String> {
    let current_dir = state.save_dir.lock().unwrap().clone();
    let mut dialog = rfd::FileDialog::new().set_title("Pilih Folder Pengumpulan Tugas Siswa");
    if !current_dir.is_empty() {
        let p = std::path::Path::new(&current_dir);
        if p.exists() {
            dialog = dialog.set_directory(p);
        }
    }

    if let Some(path) = dialog.pick_folder() {
        let path_str = path.to_string_lossy().to_string();
        *state.save_dir.lock().unwrap() = path_str.clone();
        if let Some(info) = state.server_info.lock().unwrap().as_mut() {
            info.save_dir = path_str.clone();
        }
        Ok(Some(path_str))
    } else {
        Ok(None)
    }
}

#[tauri::command]
fn get_app_info() -> SystemAppInfo {
    SystemAppInfo {
        name: "Mashimurelay".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
    }
}

#[tauri::command]
fn save_circuit_file(
    default_filename: String,
    content: String,
    extension: String,
    filter_description: String,
) -> Result<Option<String>, String> {
    let safe_ext = sanitize_save_extension(&extension);
    let dialog = rfd::FileDialog::new()
        .set_file_name(&default_filename)
        .add_filter(&filter_description, &[safe_ext]);

    if let Some(path) = dialog.save_file() {
        fs::write(&path, content).map_err(|e| format!("Gagal menyimpan file: {}", e))?;
        Ok(Some(path.to_string_lossy().to_string()))
    } else {
        Ok(None)
    }
}

#[tauri::command]
fn open_circuit_file(
    filter_description: String,
    extensions: Vec<String>,
) -> Result<Option<OpenFileResponse>, String> {
    let ext_slices: Vec<&str> = extensions.iter().map(|s| s.as_str()).collect();
    let dialog = rfd::FileDialog::new().add_filter(&filter_description, &ext_slices);

    if let Some(path) = dialog.pick_file() {
        let content =
            fs::read_to_string(&path).map_err(|e| format!("Gagal membaca file: {}", e))?;
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "circuit.smrl".to_string());
        Ok(Some(OpenFileResponse {
            file_name,
            file_path: path.to_string_lossy().to_string(),
            content,
        }))
    } else {
        Ok(None)
    }
}

#[tauri::command]
fn save_image_file(default_filename: String, base64_png: String) -> Result<Option<String>, String> {
    let dialog = rfd::FileDialog::new()
        .set_file_name(&default_filename)
        .add_filter("Gambar Skematik PNG (*.png)", &["png"]);

    if let Some(path) = dialog.save_file() {
        let pure_b64 = if let Some(idx) = base64_png.find(',') {
            &base64_png[idx + 1..]
        } else {
            &base64_png
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(pure_b64.trim())
            .map_err(|e| format!("Format Base64 tidak valid: {}", e))?;
        fs::write(&path, bytes).map_err(|e| format!("Gagal menyimpan gambar: {}", e))?;
        Ok(Some(path.to_string_lossy().to_string()))
    } else {
        Ok(None)
    }
}

#[tauri::command]
fn get_cli_file_arg() -> Option<OpenFileResponse> {
    if CLI_ARG_CONSUMED.swap(true, Ordering::SeqCst) {
        return None;
    }

    for arg in std::env::args().skip(1) {
        if arg.starts_with('-') {
            continue;
        }
        let p = std::path::Path::new(&arg);
        if p.exists() && p.is_file() {
            if let Ok(content) = fs::read_to_string(p) {
                let file_name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "circuit.smrl".to_string());
                return Some(OpenFileResponse {
                    file_name,
                    file_path: arg,
                    content,
                });
            }
        }
    }
    None
}

#[tauri::command]
fn force_close_app(window: tauri::Window, state: tauri::State<AppClassroomState>) {
    shutdown_classroom_server(&state);
    let _ = window.destroy();
}

fn current_exe_clean_path() -> String {
    let raw = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

#[cfg(target_os = "windows")]
fn check_firewall_status_sync() -> FirewallStatusResponse {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let exe_path = current_exe_clean_path();
    if exe_path.is_empty() {
        return FirewallStatusResponse {
            status: "unknown".to_string(),
            exe_path,
            detail: "Lokasi berkas aplikasi tidak terdeteksi.".to_string(),
        };
    }

    let ps_script = concat!(
        "$hasBlock = $false; $hasPriv = $false; $hasPub = $false; $hasDom = $false; ",
        "try { ",
        "  if (-not (Get-Command Get-NetFirewallApplicationFilter -ErrorAction SilentlyContinue)) { Write-Output 'UNKNOWN'; exit 0 } ",
        "  $filters = @(Get-NetFirewallApplicationFilter -Program $env:MASHIMU_EXE_PATH -ErrorAction SilentlyContinue); ",
        "  foreach ($f in $filters) { ",
        "    $r = $f | Get-NetFirewallRule -ErrorAction SilentlyContinue; ",
        "    if ($r -and $r.Enabled -eq 'True' -and $r.Direction -eq 'Inbound') { ",
        "      $pf = $r | Get-NetFirewallPortFilter -ErrorAction SilentlyContinue; ",
        "      $proto = if ($pf) { $pf.Protocol.ToString() } else { 'Any' }; ",
        "      if ($proto -eq 'TCP' -or $proto -eq 'Any') { ",
        "        $prof = $r.Profile.ToString(); ",
        "        if ($r.Action -eq 'Block') { $hasBlock = $true } ",
        "        elseif ($r.Action -eq 'Allow') { ",
        "          if ($prof -match 'Any' -or $prof -match 'Private') { $hasPriv = $true } ",
        "          if ($prof -match 'Any' -or $prof -match 'Public') { $hasPub = $true } ",
        "          if ($prof -match 'Any' -or $prof -match 'Domain') { $hasDom = $true } ",
        "        } ",
        "      } ",
        "    } ",
        "  }; ",
        "  if ($hasBlock) { Write-Output 'BLOCKED' } ",
        "  elseif ($hasPriv -and $hasPub -and $hasDom) { Write-Output 'ALLOWED' } ",
        "  elseif ($hasPriv -or $hasPub -or $hasDom) { Write-Output 'PARTIAL' } ",
        "  else { Write-Output 'UNCONFIGURED' } ",
        "} catch { Write-Output 'UNKNOWN' }"
    );

    let output = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            ps_script,
        ])
        .env("MASHIMU_EXE_PATH", &exe_path)
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let code = match output {
        Ok(out) => String::from_utf8_lossy(&out.stdout)
            .trim()
            .to_ascii_uppercase(),
        Err(_) => "UNKNOWN".to_string(),
    };

    match code.as_str() {
        "BLOCKED" => FirewallStatusResponse {
            status: "blocked".to_string(),
            exe_path,
            detail: "Akses Hotspot terblokir Windows Firewall (kemungkinan sebelumnya menekan Batal). HP siswa tidak dapat terhubung sebelum izin dibuka.".to_string(),
        },
        "ALLOWED" => FirewallStatusResponse {
            status: "allowed".to_string(),
            exe_path,
            detail: "Whitelist Windows Firewall aktif (Domain, Private & Public). HP siswa siap terhubung.".to_string(),
        },
        "PARTIAL" => FirewallStatusResponse {
            status: "partial".to_string(),
            exe_path,
            detail: "Izin Firewall baru aktif di sebagian profil jaringan. Pasang whitelist penuh (Domain, Private & Public) agar koneksi Hotspot selalu lancar.".to_string(),
        },
        "UNCONFIGURED" => FirewallStatusResponse {
            status: "unconfigured".to_string(),
            exe_path,
            detail: "Whitelist Windows Firewall belum terpasang untuk berkas ini (versi Portable). Klik tombol di samping agar koneksi siswa bebas hambatan.".to_string(),
        },
        _ => FirewallStatusResponse {
            status: "unknown".to_string(),
            exe_path,
            detail: "Tidak dapat membaca status Windows Firewall secara otomatis.".to_string(),
        },
    }
}

#[cfg(not(target_os = "windows"))]
fn check_firewall_status_sync() -> FirewallStatusResponse {
    FirewallStatusResponse {
        status: "allowed".to_string(),
        exe_path: current_exe_clean_path(),
        detail: "Firewall Windows tidak berlaku pada sistem ini.".to_string(),
    }
}

#[tauri::command]
async fn check_classroom_firewall_status() -> Result<FirewallStatusResponse, String> {
    tauri::async_runtime::spawn_blocking(check_firewall_status_sync)
        .await
        .map_err(|e| format!("Gagal memeriksa firewall: {}", e))
}

#[cfg(target_os = "windows")]
fn allow_classroom_firewall_sync() -> Result<FirewallStatusResponse, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let exe_path = current_exe_clean_path();
    if exe_path.is_empty() {
        return Err("Lokasi aplikasi Mashimurelay tidak ditemukan.".to_string());
    }

    let escaped_exe = exe_path.replace('\'', "''");
    let script_body = format!(
        "$filters = @(Get-NetFirewallApplicationFilter -Program '{exe}' -ErrorAction SilentlyContinue)\r\n\
         foreach ($f in $filters) {{\r\n\
           $r = $f | Get-NetFirewallRule -ErrorAction SilentlyContinue\r\n\
           if ($r -and $r.Direction -eq 'Inbound' -and ($r.Action -eq 'Block' -or $r.DisplayName -eq 'Mashimurelay Hotspot Kelas')) {{\r\n\
             Remove-NetFirewallRule -Name $r.Name -ErrorAction SilentlyContinue\r\n\
           }}\r\n\
         }}\r\n\
         New-NetFirewallRule -DisplayName 'Mashimurelay Hotspot Kelas' -Direction Inbound -Action Allow -Program '{exe}' -Protocol TCP -LocalPort 8765-8785 -Profile Domain,Private,Public -Enabled True -Description 'Mengizinkan koneksi offline LAN Hotspot Kelas Mashimurelay (port 8765-8785)' -ErrorAction Stop | Out-Null\r\n",
        exe = escaped_exe
    );

    let temp_script =
        std::env::temp_dir().join(format!("mashimurelay_fw_{}.ps1", std::process::id()));
    fs::write(&temp_script, script_body)
        .map_err(|e| format!("Gagal menyiapkan skrip firewall: {}", e))?;

    let escaped_script = temp_script.to_string_lossy().replace('\'', "''");
    let elevate_cmd = format!(
        "try {{ $p = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-WindowStyle','Hidden','-File','{script}') -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode }} catch {{ exit 1223 }}",
        script = escaped_script
    );

    let status = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &elevate_cmd,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    let _ = fs::remove_file(&temp_script);

    match status {
        Ok(s) if s.code() == Some(1223) => {
            Err("Konfirmasi izin Administrator (UAC) dibatalkan oleh pengguna.".to_string())
        }
        Ok(s) if s.success() => Ok(check_firewall_status_sync()),
        Ok(s) => Err(format!("Konfigurasi Windows Firewall gagal (kode {:?}).", s.code())),
        Err(e) => Err(format!("Gagal menjalankan konfigurasi Firewall: {}", e)),
    }
}

#[cfg(not(target_os = "windows"))]
fn allow_classroom_firewall_sync() -> Result<FirewallStatusResponse, String> {
    Ok(check_firewall_status_sync())
}

#[tauri::command]
async fn allow_classroom_firewall() -> Result<FirewallStatusResponse, String> {
    tauri::async_runtime::spawn_blocking(allow_classroom_firewall_sync)
        .await
        .map_err(|e| format!("Gagal memproses firewall: {}", e))?
}

pub fn run() {
    let classroom_state = AppClassroomState {
        running: Arc::new(AtomicBool::new(false)),
        session_token: Arc::new(Mutex::new(None)),
        server_info: Arc::new(Mutex::new(None)),
        task_json: Arc::new(Mutex::new(String::new())),
        submissions: Arc::new(Mutex::new(Vec::new())),
        save_dir: Arc::new(Mutex::new(String::new())),
        active_port: Arc::new(Mutex::new(8765)),
        exam_mode: Arc::new(AtomicBool::new(false)),
        jobsheet_bytes: Arc::new(Mutex::new(None)),
        jobsheet_filename: Arc::new(Mutex::new(None)),
        modules_json: Arc::new(Mutex::new(None)),
        modules_count: Arc::new(Mutex::new(0)),
    };

    let last_close_request: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));

    tauri::Builder::default()
        .manage(classroom_state)
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let mut guard = last_close_request.lock().unwrap();
                let should_force_close = guard
                    .map(|prev| prev.elapsed() <= Duration::from_secs(2))
                    .unwrap_or(false);

                if should_force_close {
                    *guard = None;
                    drop(guard);
                    if let Some(state) = window.try_state::<AppClassroomState>() {
                        shutdown_classroom_server(&state);
                    }
                    // Izinkan jendela ditutup langsung (fallback anti-macet 2x klik [X])
                } else {
                    *guard = Some(Instant::now());
                    drop(guard);
                    api.prevent_close();
                    let _ = tauri::Emitter::emit(window, "mashimu-close-requested", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            save_circuit_file,
            open_circuit_file,
            save_image_file,
            get_cli_file_arg,
            start_classroom_server,
            stop_classroom_server,
            get_classroom_status,
            set_classroom_exam_mode,
            open_classroom_folder,
            select_classroom_folder,
            check_classroom_firewall_status,
            allow_classroom_firewall,
            force_close_app
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_state(save_dir: &std::path::Path, exam_mode: bool) -> AppClassroomState {
        AppClassroomState {
            running: Arc::new(AtomicBool::new(true)),
            session_token: Arc::new(Mutex::new(Some(Arc::new(AtomicBool::new(true))))),
            server_info: Arc::new(Mutex::new(Some(ClassroomServerInfo {
                ip: "127.0.0.1".to_string(),
                port: 8765,
                url: "http://127.0.0.1:8765/task.smrl".to_string(),
                task_name: "Tugas_Awal".to_string(),
                save_dir: save_dir.to_string_lossy().to_string(),
                exam_mode,
                has_jobsheet: false,
                jobsheet_name: None,
                has_modules: false,
                modules_count: 0,
            }))),
            task_json: Arc::new(Mutex::new("{\"data\":[]}".to_string())),
            submissions: Arc::new(Mutex::new(Vec::new())),
            save_dir: Arc::new(Mutex::new(save_dir.to_string_lossy().to_string())),
            active_port: Arc::new(Mutex::new(8765)),
            exam_mode: Arc::new(AtomicBool::new(exam_mode)),
            jobsheet_bytes: Arc::new(Mutex::new(None)),
            jobsheet_filename: Arc::new(Mutex::new(None)),
            modules_json: Arc::new(Mutex::new(None)),
            modules_count: Arc::new(Mutex::new(0)),
        }
    }

    fn run_single_http_request(state: &AppClassroomState, chunks: &[&[u8]]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().unwrap();

        let t_json = state.task_json.clone();
        let subs = state.submissions.clone();
        let s_dir = state.save_dir.clone();
        let e_mode = state.exam_mode.clone();
        let js_b = state.jobsheet_bytes.clone();
        let js_f = state.jobsheet_filename.clone();
        let m_json = state.modules_json.clone();
        let m_cnt = state.modules_count.clone();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = handle_http_client(
                &mut stream,
                t_json,
                subs,
                s_dir,
                e_mode,
                js_b,
                js_f,
                m_json,
                m_cnt,
            );
        });

        let mut client = TcpStream::connect(addr).expect("connect");
        for c in chunks {
            client.write_all(c).expect("write chunk");
            client.flush().ok();
            thread::sleep(Duration::from_millis(5));
        }

        let mut resp = String::new();
        client.read_to_string(&mut resp).expect("read response");
        server.join().expect("server thread");
        resp
    }

    fn make_temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mashimu_test_{}_{}",
            label,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_http_split_headers_and_body_packets() {
        let dir = make_temp_dir("split_http");
        let state = make_test_state(&dir, false);
        let body = json!({
            "student_name": "Budi Santoso",
            "presensi_no": "05",
            "filename": "DOL.smrl",
            "content": "{\"data\":[1,2,3]}"
        })
        .to_string();

        let h1 = b"POST /submit HTTP/1.1\r\nHost: localhost\r\n";
        let h2 = format!("Content-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len());
        let split_at = body.len() / 2;
        let b1 = &body.as_bytes()[..split_at];
        let b2 = &body.as_bytes()[split_at..];

        let resp = run_single_http_request(&state, &[h1, h2.as_bytes(), b1, b2]);
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "unexpected resp: {}", resp);
        assert!(dir.join("05_Budi_Santoso.smrl").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_http_rejects_oversized_payload_413() {
        let dir = make_temp_dir("oversized_413");
        let state = make_test_state(&dir, false);
        let req = b"POST /submit HTTP/1.1\r\nHost: localhost\r\nContent-Length: 20000000\r\n\r\n{}";

        let resp = run_single_http_request(&state, &[req]);
        assert!(
            resp.starts_with("HTTP/1.1 413 Payload Too Large"),
            "expected 413, got: {}",
            resp
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_submission_filename_sanitization_prevents_traversal() {
        assert_eq!(
            build_submission_filename("..\\07", "Ahmad: /Fauzi*"),
            "07_Ahmad_Fauzi.smrl"
        );
        assert_eq!(build_submission_filename("", ""), "Tugas_Siswa.smrl");
        assert_eq!(sanitize_jobsheet_filename("C:\\dir\\Modul \"1\" \r\n.pdf"), "Modul 1 .pdf");
        assert_eq!(sanitize_save_extension("bat"), "smrl");
        assert_eq!(sanitize_save_extension(".TXT"), "txt");

        let dir = make_temp_dir("traversal");
        let state = make_test_state(&dir, false);
        let body = json!({
            "student_name": "Siti: Aminah",
            "presensi_no": "12",
            "filename": "..\\..\\Windows\\evil.smrl",
            "content": "{\"ok\":true}"
        })
        .to_string();
        let req = format!(
            "POST /submit HTTP/1.1\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );

        let resp = run_single_http_request(&state, &[req.as_bytes()]);
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "resp: {}", resp);
        assert!(dir.join("12_Siti_Aminah.smrl").exists());
        assert!(!dir.parent().unwrap().join("evil.smrl").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_exam_mode_rejects_normalized_duplicates_403() {
        let dir = make_temp_dir("exam_lock");
        let state = make_test_state(&dir, true);

        let make_req = |presensi: &str, name: &str| {
            let body = json!({
                "student_name": name,
                "presensi_no": presensi,
                "content": "{\"data\":[]}"
            })
            .to_string();
            format!(
                "POST /submit HTTP/1.1\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            )
        };

        // Pengumpulan pertama diterima
        let r1 = run_single_http_request(&state, &[make_req("07", "Ahmad Fauzi").as_bytes()]);
        assert!(r1.starts_with("HTTP/1.1 200 OK"), "r1: {}", r1);

        // Variasi presensi "7" tanpa nol di depan -> ditolak 403
        let r2 = run_single_http_request(&state, &[make_req("7", "Nama Lain").as_bytes()]);
        assert!(r2.starts_with("HTTP/1.1 403 Forbidden"), "r2: {}", r2);

        // Variasi huruf kecil & spasi berlebih pada nama -> ditolak 403
        let r3 = run_single_http_request(&state, &[make_req("99", "  ahmad   fauzi ").as_bytes()]);
        assert!(r3.starts_with("HTTP/1.1 403 Forbidden"), "r3: {}", r3);

        // Pastikan presensi "0" tetap dinormalisasi sebagai "0" (bukan string kosong)
        assert_eq!(normalize_presensi("0"), "0");
        assert_eq!(normalize_presensi("000"), "0");
        assert_eq!(normalize_presensi("07"), "7");

        // Beralih ke Mode Praktikum: revisi dengan "7" + "ahmad fauzi" menaikkan revision ke 2
        state.exam_mode.store(false, Ordering::SeqCst);
        let r4 = run_single_http_request(&state, &[make_req("7", "ahmad fauzi").as_bytes()]);
        assert!(r4.starts_with("HTTP/1.1 200 OK"), "r4: {}", r4);
        assert!(r4.contains("\"revision\":2"), "r4 should have revision 2: {}", r4);
        assert_eq!(state.submissions.lock().unwrap().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_running_server_session_resets_when_task_name_changes() {
        let dir = make_temp_dir("session_reset");
        let state = make_test_state(&dir, true);
        state.submissions.lock().unwrap().push(SubmissionRecord {
            student_name: "Siswa Lama".to_string(),
            presensi_no: "01".to_string(),
            filename: "01_Siswa_Lama.smrl".to_string(),
            file_path: dir.join("01_Siswa_Lama.smrl").to_string_lossy().to_string(),
            timestamp: "08:00:00".to_string(),
            content: "{}".to_string(),
            revision: 1,
        });

        let updated = apply_running_server_update(
            &state,
            "Tugas_2_Star_Delta",
            "{\"data\":[9]}".to_string(),
            "192.168.137.1".to_string(),
            false,
            None,
            false,
            0,
        )
        .expect("should return updated info");

        assert_eq!(updated.ip, "192.168.137.1");
        assert_eq!(updated.url, "http://192.168.137.1:8765/task.smrl");
        assert_eq!(updated.task_name, "Tugas_2_Star_Delta");
        assert!(updated.save_dir.ends_with("Tugas_2_Star_Delta"));
        assert!(state.submissions.lock().unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_select_best_ipv4_prefers_hotspot_and_offline_mikrotik() {
        let offline_lab = vec![
            ("vEthernet (WSL)".to_string(), "172.25.16.1".to_string()),
            ("Tailscale".to_string(), "100.80.12.5".to_string()),
            ("Wi-Fi".to_string(), "192.168.88.24".to_string()),
        ];
        assert_eq!(
            select_best_ipv4(&offline_lab).as_deref(),
            Some("192.168.88.24")
        );

        let with_hotspot = vec![
            ("Wi-Fi".to_string(), "10.20.30.40".to_string()),
            ("Local Area Connection* 10".to_string(), "192.168.137.1".to_string()),
        ];
        assert_eq!(
            select_best_ipv4(&with_hotspot).as_deref(),
            Some("192.168.137.1")
        );
    }
}
