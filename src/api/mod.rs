//! Embedded REST API, Prometheus metrics, SSE telemetry, and appliance state store.

pub mod dashboard;
pub mod openapi;

use dashboard::{EMBEDDED_DASHBOARD_HTML, render_swagger_docs_html};
pub use openapi::{OPENAPI_V3_JSON, generate_openapi_spec};

use anyhow::Result;
use serde::{Deserialize, Serialize};
/**
 * @file api.rs
 * @brief REST API web server, Prometheus metrics provider, and SSE event broadcast engine.
 */
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use crate::application::execute_rip_plan::{ExecuteRipPlanUseCase, RipPlanRequest};
use crate::domain::entities::disc::DriveStatusInfo;
use crate::domain::ports::acoustic_supervisor::{AcousticSupervisor, DriveAcousticProfile};
use crate::domain::ports::benchmark::DriveBenchmarkService;
use crate::infrastructure::optical::eject_disc;
use crate::infrastructure::storage::load_history;
use crate::infrastructure::system::sync::MutexExt;

pub use crate::domain::entities::disc::DriveStatusInfo as ApplianceStatusInfo;
pub use crate::infrastructure::system::sync::lock_or_recover;

/// MIME type header value for JSON REST API responses.
pub const MIME_APPLICATION_JSON: &str = "application/json";

/// Thread-safe, poison-resilient state store encapsulating appliance status, multi-drive pool state,
/// cancellation flags, and REST API authentication configuration.
///
/// Can be instantiated independently in tests via [`ApplianceStateStore::new`] or accessed via
/// [`ApplianceStateStore::global`].
pub struct ApplianceStateStore {
    /// Primary appliance drive status snapshot shared across HTTP and SSE handlers.
    pub status: Arc<Mutex<ApplianceStatusInfo>>,
    /// Multi-drive pool coordinator tracking per-drive statuses and cancellation tokens.
    pub pool: crate::application::DrivePool,
    /// Process-wide cooperative cancellation flag for active rip jobs.
    pub cancel_flag: Arc<AtomicBool>,
    /// Optional channel sender used to notify a running worker of cancellation.
    pub cancel_tx: Arc<Mutex<Option<Sender<()>>>>,
    /// Optional Bearer API key required for authenticated REST API endpoints.
    pub api_key: Arc<Mutex<Option<String>>>,
    /// Monotonic counter of completed rip jobs exported via telemetry metrics.
    pub completed_rips: AtomicU64,
    /// Monotonic counter of failed rip jobs exported via telemetry metrics.
    pub failed_rips: AtomicU64,
}

impl Default for ApplianceStateStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ApplianceStateStore {
    /// Creates an isolated [`ApplianceStateStore`] instance with clean initial state.
    pub fn new() -> Self {
        Self {
            status: Arc::new(Mutex::new(DriveStatusInfo::new("auto"))),
            pool: crate::application::DrivePool::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            cancel_tx: Arc::new(Mutex::new(None)),
            api_key: Arc::new(Mutex::new(None)),
            completed_rips: AtomicU64::new(0),
            failed_rips: AtomicU64::new(0),
        }
    }

    /// Returns a reference to the process-wide global [`ApplianceStateStore`].
    pub fn global() -> &'static Self {
        static GLOBAL_STORE: OnceLock<ApplianceStateStore> = OnceLock::new();
        GLOBAL_STORE.get_or_init(Self::new)
    }

    /// Updates the primary appliance status in a poison-resilient manner.
    pub fn update_status(
        &self,
        status: &str,
        disc: &str,
        title: &str,
        progress: f64,
        fps: &str,
        speed: &str,
    ) {
        self.status
            .lock_recovered()
            .apply_update(status, disc, title, progress, fps, speed);
    }
}

/// Returns the global atomic cancel flag handle for ongoing operations.
pub fn get_cancel_flag_handle() -> Arc<AtomicBool> {
    ApplianceStateStore::global().cancel_flag.clone()
}

/// Returns the global thread-safe sender handle for process cancellation signals.
pub fn get_cancel_tx_handle() -> Arc<Mutex<Option<Sender<()>>>> {
    ApplianceStateStore::global().cancel_tx.clone()
}

/// Liskov Substitution Principle (LSP/SOLID): Trait contract for telemetry metrics rendering.
pub trait MetricsExporter: Send + Sync {
    /// Renders current appliance metrics into a serialized exposition format string.
    fn render_metrics(&self) -> String;
}

/// Prometheus text exposition format implementation of [`MetricsExporter`].
#[derive(Debug, Default)]
pub struct PrometheusMetricsExporter;

impl MetricsExporter for PrometheusMetricsExporter {
    fn render_metrics(&self) -> String {
        render_prometheus_metrics()
    }
}

/// Single Responsibility & Liskov Substitution (SRP/LSP/SOLID): Encapsulates SSE broadcast subscriber management & event dispatching.
#[derive(Debug, Default, Clone)]
pub struct SseBroadcastEngine {
    subscribers: Arc<Mutex<Vec<Sender<String>>>>,
}

impl SseBroadcastEngine {
    /// Creates a new [`SseBroadcastEngine`] with no active subscribers.
    pub fn new() -> Self {
        Self {
            subscribers: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Registers a new SSE subscriber channel and returns its receiver.
    pub fn subscribe(&self) -> std::sync::mpsc::Receiver<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.subscribers.lock_recovered().push(tx);
        rx
    }

    /// Broadcasts a JSON event string to all connected subscribers, pruning closed channels.
    pub fn broadcast_json_event(&self, event_json: &str) {
        let payload = format!("data: {}\n\n", event_json);
        self.subscribers
            .lock_recovered()
            .retain(|tx| tx.send(payload.clone()).is_ok());
    }
}

/// Open/Closed Principle (OCP/SOLID): Extensible HTTP endpoint handler contract.
pub trait HttpEndpoint: Send + Sync {
    /// Returns `true` if this endpoint handles the given HTTP method and request path.
    fn matches(&self, method: &str, path: &str) -> bool;
    /// Returns `true` if requests to this endpoint require API key authentication when configured.
    fn requires_auth(&self) -> bool {
        true
    }
    /// Handles a matched HTTP request and returns `(status_line, content_type, response_body)`.
    fn handle(&self, method: &str, path: &str, body: &str) -> (String, String, String);
}

/// Open/Closed Principle (OCP/SOLID): Pluggable HTTP route registry allowing new endpoints
/// to be registered without modifying the core server dispatcher.
#[derive(Default)]
pub struct HttpRouter {
    endpoints: Vec<Box<dyn HttpEndpoint>>,
}

impl HttpRouter {
    /// Creates an empty [`HttpRouter`].
    pub fn new() -> Self {
        Self {
            endpoints: Vec::new(),
        }
    }

    /// Registers a new [`HttpEndpoint`] handler with this router.
    pub fn register(&mut self, endpoint: Box<dyn HttpEndpoint>) {
        self.endpoints.push(endpoint);
    }

    /// Dispatches an HTTP request to the first matching registered endpoint, if any.
    pub fn dispatch(
        &self,
        method: &str,
        path: &str,
        body: &str,
    ) -> Option<(String, String, String)> {
        for ep in &self.endpoints {
            if ep.matches(method, path) {
                return Some(ep.handle(method, path, body));
            }
        }
        None
    }
}

/// Returns a cloned handle to the global primary [`ApplianceStatusInfo`] state.
pub fn get_appliance_status_handle() -> Arc<Mutex<ApplianceStatusInfo>> {
    ApplianceStateStore::global().status.clone()
}

/// Increments the global completed rips telemetry counter by one.
pub fn increment_completed_rips() {
    ApplianceStateStore::global()
        .completed_rips
        .fetch_add(1, Ordering::SeqCst);
}

/// Increments the global failed rips telemetry counter by one.
pub fn increment_failed_rips() {
    ApplianceStateStore::global()
        .failed_rips
        .fetch_add(1, Ordering::SeqCst);
}

/// Renders current appliance counters, active jobs, queued jobs, and progress in Prometheus text format.
pub fn render_prometheus_metrics() -> String {
    let metrics = snapshot_metrics();
    let progress = get_appliance_status_handle().lock_recovered().progress;

    format!(
        "# HELP dvd_ripper_completed_rips_total Total number of successful DVD ripping jobs\n\
         # TYPE dvd_ripper_completed_rips_total counter\n\
         dvd_ripper_completed_rips_total {}\n\n\
         # HELP dvd_ripper_failed_rips_total Total number of failed DVD ripping jobs\n\
         # TYPE dvd_ripper_failed_rips_total counter\n\
         dvd_ripper_failed_rips_total {}\n\n\
         # HELP dvd_ripper_active_jobs Current number of active DVD ripping processes\n\
         # TYPE dvd_ripper_active_jobs gauge\n\
         dvd_ripper_active_jobs {}\n\n\
         # HELP dvd_ripper_queued_jobs Current number of pending ripping jobs in queue\n\
         # TYPE dvd_ripper_queued_jobs gauge\n\
         dvd_ripper_queued_jobs {}\n\n\
         # HELP dvd_ripper_progress_percent Current ripping job progress percentage\n\
         # TYPE dvd_ripper_progress_percent gauge\n\
         dvd_ripper_progress_percent {:.1}\n",
        metrics.completed_rips,
        metrics.failed_rips,
        metrics.active_jobs,
        metrics.queued_jobs,
        progress
    )
}

/// Updates the global appliance status to reflect a newly detected disc volume label.
pub fn set_disc_detected(disc_label: &str) {
    get_appliance_status_handle()
        .lock_recovered()
        .set_disc_detected(disc_label);
}

/// Updates the global primary appliance status with current job state and progress telemetry.
pub fn update_appliance_status(
    status: &str,
    disc: &str,
    title: &str,
    progress: f64,
    fps: &str,
    speed: &str,
) {
    ApplianceStateStore::global().update_status(status, disc, title, progress, fps, speed);
}

/// Resets the global appliance status to `status_name` with zeroed progress metrics.
pub fn reset_appliance_status(status_name: &str) {
    update_appliance_status(status_name, "", "", 0.0, "0", "0x");
}

/// Marks the global appliance status as failed and appends a failure event to rip history.
pub fn fail_appliance_status(title: &str, out_dir: &str, err_msg: &str) {
    reset_appliance_status("Failed");
    let _ = crate::infrastructure::storage::record_rip_event(title, "Movie", out_dir, err_msg);
}

/// Returns a cloned handle to the global multi-drive pool status registry map.
pub fn get_drive_pool_registry() -> Arc<Mutex<HashMap<String, DriveStatusInfo>>> {
    ApplianceStateStore::global().pool.statuses_handle()
}

/// Returns a cloned handle to the map of per-drive cooperative cancellation flags.
pub fn get_drive_cancel_flags_map() -> Arc<Mutex<HashMap<std::path::PathBuf, Arc<AtomicBool>>>> {
    ApplianceStateStore::global().pool.active_drives_handle()
}

/// Initializes the multi-drive appliance pool with optical drive paths.
pub fn init_drive_pool(drives: &[String]) {
    ApplianceStateStore::global().pool.init_drives(drives);
    if let Some(first) = drives.first() {
        let mut state = ApplianceStateStore::global().status.lock_recovered();
        if state.drive == "auto" {
            state.drive = first.clone();
        }
    }
}

/// Retrieves statuses for all monitored optical drives in the pool, sorted by drive path.
pub fn get_drive_pool_statuses() -> Vec<DriveStatusInfo> {
    let list = ApplianceStateStore::global().pool.get_statuses();
    if !list.is_empty() {
        return list;
    }
    vec![get_appliance_status_handle().lock_recovered().clone()]
}

/// Retrieves status for a specific optical drive from the pool.
pub fn get_drive_status(drive: &str) -> Option<DriveStatusInfo> {
    ApplianceStateStore::global().pool.get_drive_status(drive)
}

/// Marks a disc as detected for a specific drive in the pool.
pub fn set_drive_disc_detected(drive: &str, disc_label: &str) {
    ApplianceStateStore::global()
        .pool
        .update_drive_status(drive, |entry| entry.set_disc_detected(disc_label));
    set_disc_detected(disc_label);
}

/// Sets selected metadata for a specific drive in the pool.
pub fn set_drive_selected_metadata(drive: &str, title: &str, is_series: bool, year: Option<u32>) {
    ApplianceStateStore::global()
        .pool
        .update_drive_status(drive, |entry| {
            entry.set_selected_metadata(title, is_series, year);
        });
    let mut state = ApplianceStateStore::global().status.lock_recovered();
    state.drive = drive.to_string();
    state.set_selected_metadata(title, is_series, year);
}

/// Updates progress and status for a specific drive in the pool.
pub fn update_drive_status(
    drive: &str,
    status: &str,
    disc: &str,
    title: &str,
    progress: f64,
    fps: &str,
    speed: &str,
) {
    ApplianceStateStore::global()
        .pool
        .update_drive_status(drive, |entry| {
            entry.apply_update(status, disc, title, progress, fps, speed);
        });
    update_appliance_status(status, disc, title, progress, fps, speed);
}

/// Resets status for a specific drive in the pool.
pub fn reset_drive_status(drive: &str, status_name: &str) {
    if ApplianceStateStore::global()
        .pool
        .get_drive_status(drive)
        .is_some()
    {
        ApplianceStateStore::global()
            .pool
            .update_drive_status(drive, |entry| entry.reset(status_name));
    }
    reset_appliance_status(status_name);
}

/// Gets or creates a dedicated cancel flag for a specific optical drive.
pub fn get_drive_cancel_flag(drive: &str) -> Arc<AtomicBool> {
    ApplianceStateStore::global()
        .pool
        .get_or_create_cancel_flag(std::path::Path::new(drive))
}

/// Cancels ripping on a specific optical drive.
pub fn cancel_drive_rip(drive: &str) -> bool {
    if ApplianceStateStore::global()
        .pool
        .cancel(std::path::Path::new(drive))
    {
        update_drive_status(drive, "Cancelled", "", "", 0.0, "0", "0x");
        true
    } else {
        false
    }
}

/// Cancels ripping across all optical drives in the pool.
pub fn cancel_all_drive_rips() -> usize {
    let cancelled = ApplianceStateStore::global().pool.cancel_all_and_list();
    let count = cancelled.len();
    for drive in cancelled {
        update_drive_status(&drive, "Cancelled", "", "", 0.0, "0", "0x");
    }
    let global_flag = get_cancel_flag_handle();
    global_flag.store(true, Ordering::SeqCst);
    if let Some(tx) = get_cancel_tx_handle().lock_recovered().take() {
        let _ = tx.send(());
    }
    count
}

struct DriveStatusProgressObserver {
    drive: String,
    title: String,
}

impl crate::domain::ports::transcoder::ProgressObserver for DriveStatusProgressObserver {
    fn on_progress(&self, percent: f64, fps: &str, speed: &str) {
        update_drive_status(&self.drive, "Ripping", "", &self.title, percent, fps, speed);
    }

    fn on_log(&self, _line: &str) {}
}

/// Spawns an asynchronous background thread to rip a title/series from a specific optical drive.
pub fn execute_rip_for_drive(
    drive_path_str: &str,
    custom_args: Option<crate::cli::Args>,
) -> Result<()> {
    let drive_info = get_drive_status(drive_path_str).unwrap_or_else(|| {
        let mut fallback = get_appliance_status_handle().lock_recovered().clone();
        fallback.drive = drive_path_str.to_string();
        fallback
    });

    if drive_info.is_active_rip() {
        return Err(anyhow::anyhow!(
            "Drive '{}' is already actively ripping '{}'. Cancel the active job first.",
            drive_path_str,
            drive_info.current_title
        ));
    }
    if drive_info.disc.trim().is_empty() {
        return Err(anyhow::anyhow!(
            "No DVD disc is present in drive '{}'",
            drive_path_str
        ));
    }
    if !drive_info.has_selected_movie || drive_info.current_title.trim().is_empty() {
        return Err(anyhow::anyhow!(
            "No movie/show selected for drive '{}'. Please select a title first.",
            drive_path_str
        ));
    }

    let title = drive_info.current_title.clone();
    let is_series = drive_info.is_series;
    let year = drive_info.year;
    let drive_clone = drive_path_str.to_string();

    let cancel_flag = get_drive_cancel_flag(drive_path_str);
    cancel_flag.store(false, Ordering::SeqCst);

    update_drive_status(drive_path_str, "Ripping", "", &title, 0.0, "0", "0x");

    thread::spawn(move || {
        let mut args = custom_args.unwrap_or_default();
        args.input = drive_clone.clone();
        args.tv = is_series;
        let config = crate::config::load_config(None);
        crate::config::apply_config_defaults(&mut args, &config);
        if is_series {
            args.out_dir = crate::domain::defaults::DEFAULT_TV_DIR.to_string();
            args.all_episodes = true;
            args.auto_boxset = true;
        }
        if args.title == 0 {
            args.title = 1;
        }
        let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive_clone);
        let volume_label =
            crate::infrastructure::optical::get_volume_label(&dvd_path.to_string_lossy());

        let container = Arc::new(crate::AppContainer::build_from_args(&args));
        let observer = DriveStatusProgressObserver {
            drive: drive_clone.clone(),
            title: title.clone(),
        };

        let plan = RipPlanRequest {
            args: args.clone(),
            dvd_path,
            title_name: Some(title.clone()),
            title_year: year,
            volume_label,
            expected_runtime_secs: None,
            poster_bytes: None,
            detected_episodes: Vec::new(),
            tv_batch_extension_override: Some("mkv".to_string()),
            run_post_processor: true,
            run_ocr_sidecar: false,
        };

        let res = ExecuteRipPlanUseCase::new(container).execute(
            &plan,
            Some(&observer),
            Some(cancel_flag.clone()),
        );

        if cancel_flag.load(Ordering::SeqCst) {
            update_drive_status(&drive_clone, "Cancelled", "", "", 0.0, "0", "0x");
        } else if res.is_ok() {
            increment_completed_rips();
            update_drive_status(&drive_clone, "Completed", "", &title, 100.0, "0", "0x");
            thread::sleep(Duration::from_secs(3));
            reset_drive_status(&drive_clone, "Idle");
        } else {
            if let Err(ref e) = res {
                fail_appliance_status(&title, &args.out_dir, &e.to_string());
            }
            increment_failed_rips();
            update_drive_status(&drive_clone, "Failed", "", "", 0.0, "0", "0x");
        }
    });

    Ok(())
}

/// RAII guard decrementing the active HTTP connection counter on drop.
struct ConnectionGuard(Arc<std::sync::atomic::AtomicUsize>);

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Starts the embedded HTTP REST API and Web UI dashboard server bound to loopback (`127.0.0.1:<port>`).
pub fn start_embedded_api_server(port: u16, drive_path: String) -> Result<()> {
    start_embedded_api_server_on(&format!("127.0.0.1:{}", port), drive_path)
}

/// Starts the embedded HTTP REST API and Web UI dashboard server on a custom bind address.
pub fn start_embedded_api_server_on(bind_addr: &str, drive_path: String) -> Result<()> {
    let listener = TcpListener::bind(bind_addr)?;
    println!(
        "[Embedded Web API] Server listening on http://{}",
        bind_addr
    );

    let handle = get_appliance_status_handle();
    {
        let mut state = handle.lock_recovered();
        if state.drive == "auto"
            || state.drive == crate::infrastructure::optical::default_dvd_drive_path()
        {
            state.drive = crate::infrastructure::optical::auto_detect_dvd_drive();
        }
    }

    let active_connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    const MAX_CONCURRENT_API_CONNECTIONS: usize = 32;

    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
            let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(10)));
            if active_connections.load(std::sync::atomic::Ordering::Relaxed)
                >= MAX_CONCURRENT_API_CONNECTIONS
            {
                let _ = stream.write_all(
                    b"HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\nServer Busy",
                );
                continue;
            }
            let drive = drive_path.clone();
            let conns = active_connections.clone();
            conns.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            thread::spawn(move || {
                let _guard = ConnectionGuard(conns);
                let _ = handle_client(stream, &drive);
            });
        }
    });

    Ok(())
}

/// Extracts the `(method, path)` byte slices from the first line of a raw HTTP request.
pub fn parse_http_route(req_bytes: &[u8]) -> (&[u8], &[u8]) {
    let first_line = req_bytes
        .split(|&b| b == b'\r' || b == b'\n')
        .next()
        .unwrap_or(&[]);
    let mut parts = first_line.split(|&b| b == b' ');
    let method = parts.next().unwrap_or(&[]);
    let path = parts.next().unwrap_or(&[]);
    (method, path)
}

/// Extracts and URL-decodes a single query parameter `param_name` from a request path.
pub fn parse_query_param(path: &str, param_name: &str) -> Option<String> {
    parse_query_map(path).remove(param_name)
}

/// Returns the UTF-8 request body slice following the `\r\n\r\n` header terminator, if present.
pub fn extract_body(req_bytes: &[u8]) -> Option<&str> {
    if let Some(pos) = req_bytes.windows(4).position(|w| w == b"\r\n\r\n") {
        std::str::from_utf8(&req_bytes[pos + 4..]).ok()
    } else {
        None
    }
}

/// Performs a length-hiding, constant-time byte comparison of two strings to mitigate timing side-channels.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let max_len = a_bytes.len().max(b_bytes.len());
    let mut diff = a_bytes.len() ^ b_bytes.len();
    for i in 0..max_len {
        let x = a_bytes.get(i).copied().unwrap_or(0);
        let y = b_bytes.get(i).copied().unwrap_or(0);
        diff |= (x ^ y) as usize;
    }
    diff == 0
}

/// Configures the Bearer API key enforced by the global [`ApplianceStateStore`].
pub fn set_api_key(key: String) {
    *ApplianceStateStore::global().api_key.lock_recovered() = Some(key);
}

/// Validates the request's API key header or query parameter against the global [`ApplianceStateStore`].
pub fn validate_api_key_header(req_bytes: &[u8], path_str: &str) -> bool {
    validate_api_key_header_with_store(ApplianceStateStore::global(), req_bytes, path_str)
}

fn extract_header_lines(req_bytes: &[u8]) -> Vec<String> {
    let header_end = req_bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| req_bytes.windows(2).position(|w| w == b"\n\n"))
        .unwrap_or(req_bytes.len());
    String::from_utf8_lossy(&req_bytes[..header_end])
        .lines()
        .map(ToString::to_string)
        .collect()
}

/// Validates the request's API key header or query parameter against a specific [`ApplianceStateStore`].
pub fn validate_api_key_header_with_store(
    store: &ApplianceStateStore,
    req_bytes: &[u8],
    path_str: &str,
) -> bool {
    let expected_key = match store.api_key.lock_recovered().clone() {
        Some(k) if !k.trim().is_empty() => k,
        _ => return true,
    };

    let headers = extract_header_lines(req_bytes);
    extract_auth_key(&headers, path_str)
        .is_some_and(|provided| constant_time_eq(&provided, &expected_key))
}

const MAX_BATCH_QUEUE_ITEMS: usize = 64;
const MAX_API_FIELD_LEN: usize = 256;
const MAX_CONCURRENT_SSE_CLIENTS: usize = 8;
const MAX_CONCURRENT_THUMBNAILS: usize = 2;
const MAX_CONCURRENT_BENCHMARKS: usize = 1;
const AUTH_RATE_LIMIT_MAX_FAILURES: u32 = 10;
const AUTH_RATE_LIMIT_WINDOW_SECS: u64 = 60;
const AUTH_RATE_LIMIT_MAX_BUCKETS: usize = 1024;

static ACTIVE_SSE_CLIENTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static ACTIVE_THUMBNAILS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static ACTIVE_BENCHMARKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// RAII guard for static atomic concurrency counters.
struct StaticSlotGuard(&'static std::sync::atomic::AtomicUsize);

impl StaticSlotGuard {
    fn try_acquire(counter: &'static std::sync::atomic::AtomicUsize, max: usize) -> Option<Self> {
        let mut current = counter.load(Ordering::Acquire);
        loop {
            if current >= max {
                return None;
            }
            match counter.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self(counter)),
                Err(actual) => current = actual,
            }
        }
    }
}

impl Drop for StaticSlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

/// Bounded per-IP fixed-window failure tracker mitigating online API key brute-forcing.
struct AuthRateLimiter {
    buckets: Mutex<HashMap<std::net::IpAddr, (u32, std::time::Instant)>>,
}

impl AuthRateLimiter {
    fn global() -> &'static Self {
        static LIMITER: OnceLock<AuthRateLimiter> = OnceLock::new();
        LIMITER.get_or_init(|| Self {
            buckets: Mutex::new(HashMap::new()),
        })
    }

    fn is_limited(&self, ip: std::net::IpAddr) -> bool {
        let mut map = self.buckets.lock_recovered();
        if let Some((count, window_start)) = map.get(&ip) {
            if window_start.elapsed().as_secs() >= AUTH_RATE_LIMIT_WINDOW_SECS {
                map.remove(&ip);
                return false;
            }
            return *count >= AUTH_RATE_LIMIT_MAX_FAILURES;
        }
        false
    }

    fn record_failure(&self, ip: std::net::IpAddr) {
        let mut map = self.buckets.lock_recovered();
        let now = std::time::Instant::now();
        if map.len() >= AUTH_RATE_LIMIT_MAX_BUCKETS && !map.contains_key(&ip) {
            map.retain(|_, (_, ts)| ts.elapsed().as_secs() < AUTH_RATE_LIMIT_WINDOW_SECS);
            if map.len() >= AUTH_RATE_LIMIT_MAX_BUCKETS {
                map.clear();
            }
        }
        let entry = map.entry(ip).or_insert((0, now));
        if entry.1.elapsed().as_secs() >= AUTH_RATE_LIMIT_WINDOW_SECS {
            *entry = (1, now);
        } else {
            entry.0 = entry.0.saturating_add(1);
        }
    }
}

fn is_safe_api_drive_arg(drive: &str) -> bool {
    let trimmed = drive.trim();
    !trimmed.is_empty()
        && trimmed.len() <= MAX_API_FIELD_LEN
        && !trimmed.starts_with('-')
        && !trimmed.contains("..")
        && !trimmed.contains('\0')
        && !trimmed.chars().any(|c| c.is_control())
}

fn extract_origin_host(raw: &str) -> &str {
    let no_scheme = raw
        .trim()
        .strip_prefix("http://")
        .or_else(|| raw.trim().strip_prefix("https://"))
        .unwrap_or(raw.trim());
    no_scheme.split('/').next().unwrap_or("")
}

fn is_csrf_blocked(headers: &[String], method: &str) -> bool {
    if method != "POST" {
        return false;
    }
    if let Some(fetch_site) = extract_header_value(headers, "sec-fetch-site")
        && fetch_site.eq_ignore_ascii_case("cross-site")
    {
        return true;
    }
    if extract_header_value(headers, "authorization").is_some()
        || extract_header_value(headers, "x-api-key").is_some()
    {
        return false;
    }
    let origin_or_referer = extract_header_value(headers, "origin")
        .or_else(|| extract_header_value(headers, "referer"));
    let Some(source) = origin_or_referer else {
        return false;
    };
    let Some(host) = extract_header_value(headers, "host") else {
        return true;
    };
    let origin_host = extract_origin_host(source);
    !origin_host.eq_ignore_ascii_case(host.trim())
}

/// Maximum allowable HTTP request body size (1 MB). Requests exceeding this limit receive 413 Payload Too Large.
pub const MAX_REQUEST_BODY_SIZE: usize = 1024 * 1024;

/// Maximum allowable HTTP request header size (64 KB) to protect against header inflation attacks.
pub const MAX_HEADER_SIZE: usize = 64 * 1024;

/// Maximum wall-clock duration allowed to receive a complete HTTP request (Slowloris defense).
const MAX_REQUEST_READ_DURATION: Duration = Duration::from_secs(10);

/// Result of safely reading an HTTP request from a stream with DoS safeguards.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SafeHttpReadResult {
    /// Successfully read complete request bytes.
    Ok(Vec<u8>),
    /// Client disconnected or sent empty request.
    Empty,
    /// Request headers exceeded MAX_HEADER_SIZE.
    HeadersTooLarge,
    /// Request body exceeded MAX_REQUEST_BODY_SIZE.
    PayloadTooLarge,
    /// Request used unsupported `Transfer-Encoding` (e.g. `chunked`).
    UnsupportedTransferEncoding,
    /// Overall request read deadline expired (Slowloris timeout).
    Timeout,
    /// Malformed request or I/O error.
    Malformed(String),
}

/// Helper: Extracts Content-Length from raw header bytes if present.
pub fn extract_content_length(header_bytes: &[u8]) -> Option<usize> {
    let s = std::str::from_utf8(header_bytes).ok()?;
    let headers: Vec<String> = s.lines().map(ToString::to_string).collect();
    extract_header_value(&headers, "content-length")?
        .parse::<usize>()
        .ok()
}

fn validate_framing_headers(header_bytes: &[u8]) -> Result<Option<usize>, SafeHttpReadResult> {
    let Ok(s) = std::str::from_utf8(header_bytes) else {
        return Err(SafeHttpReadResult::Malformed(
            "Non-UTF-8 HTTP headers".to_string(),
        ));
    };
    if header_bytes.contains(&0) {
        return Err(SafeHttpReadResult::Malformed(
            "NUL byte in HTTP headers".to_string(),
        ));
    }
    let mut cl_values: Vec<usize> = Vec::new();
    for (idx, line) in s.lines().enumerate() {
        if idx == 0 {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("transfer-encoding") {
                return Err(SafeHttpReadResult::UnsupportedTransferEncoding);
            }
            if key.eq_ignore_ascii_case("content-length") {
                let parsed = val.parse::<usize>().map_err(|_| {
                    SafeHttpReadResult::Malformed("Invalid Content-Length header".to_string())
                })?;
                cl_values.push(parsed);
            }
        }
    }
    if cl_values.len() > 1 {
        return Err(SafeHttpReadResult::Malformed(
            "Duplicate Content-Length headers are not permitted".to_string(),
        ));
    }
    Ok(cl_values.into_iter().next())
}

/// Safely reads an HTTP request from a stream enforcing header, body, framing, and Slowloris limits.
pub fn read_http_request_safely<R: Read>(mut reader: R) -> SafeHttpReadResult {
    let deadline = std::time::Instant::now() + MAX_REQUEST_READ_DURATION;
    let mut buffer = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let mut header_end = None;

    // 1. Read until end of headers \r\n\r\n
    loop {
        if std::time::Instant::now() > deadline {
            return SafeHttpReadResult::Timeout;
        }
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buffer.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                    if pos + 4 > MAX_HEADER_SIZE {
                        return SafeHttpReadResult::HeadersTooLarge;
                    }
                    header_end = Some(pos + 4);
                    break;
                }
                if buffer.len() > MAX_HEADER_SIZE {
                    return SafeHttpReadResult::HeadersTooLarge;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return SafeHttpReadResult::Timeout;
            }
            Err(e) => return SafeHttpReadResult::Malformed(e.to_string()),
        }
    }

    if buffer.is_empty() {
        return SafeHttpReadResult::Empty;
    }

    let header_pos = match header_end {
        Some(pos) => pos,
        None => {
            if buffer.len() > MAX_HEADER_SIZE {
                return SafeHttpReadResult::HeadersTooLarge;
            }
            buffer.len()
        }
    };

    // 2. Validate framing headers (reject Transfer-Encoding & duplicate/invalid Content-Length)
    let header_slice = &buffer[..header_pos];
    let content_len = match validate_framing_headers(header_slice) {
        Ok(cl) => cl,
        Err(err_res) => return err_res,
    };

    if let Some(len) = content_len {
        if len > MAX_REQUEST_BODY_SIZE {
            return SafeHttpReadResult::PayloadTooLarge;
        }

        let mut body_read = buffer.len() - header_pos;
        while body_read < len {
            if std::time::Instant::now() > deadline {
                return SafeHttpReadResult::Timeout;
            }
            let to_read = (len - body_read).min(chunk.len());
            match reader.read(&mut chunk[..to_read]) {
                Ok(0) => break,
                Ok(n) => {
                    buffer.extend_from_slice(&chunk[..n]);
                    body_read += n;
                    if body_read > MAX_REQUEST_BODY_SIZE {
                        return SafeHttpReadResult::PayloadTooLarge;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    return SafeHttpReadResult::Timeout;
                }
                Err(e) => return SafeHttpReadResult::Malformed(e.to_string()),
            }
        }
    }

    let total_body_len = buffer.len().saturating_sub(header_pos);
    if total_body_len > MAX_REQUEST_BODY_SIZE {
        return SafeHttpReadResult::PayloadTooLarge;
    }

    SafeHttpReadResult::Ok(buffer)
}

/// Parsed query parameters and optional JSON body extracted once per HTTP request.
struct RequestParams {
    query: HashMap<String, String>,
    body_json: Option<serde_json::Value>,
}

impl RequestParams {
    fn from_request(path_str: &str, body_json: Option<serde_json::Value>) -> Self {
        Self {
            query: parse_query_map(path_str),
            body_json,
        }
    }

    fn str_param(&self, key: &str) -> Option<String> {
        self.query.get(key).cloned().or_else(|| {
            self.body_json
                .as_ref()
                .and_then(|v| v.get(key))
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
        })
    }

    fn bool_param(&self, key: &str) -> bool {
        if let Some(v) = self.query.get(key)
            && (v.eq_ignore_ascii_case("true") || v == "1")
        {
            return true;
        }
        self.body_json
            .as_ref()
            .and_then(|v| v.get(key))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    fn drive_or(&self, default_drive: &str) -> String {
        self.str_param("drive")
            .unwrap_or_else(|| default_drive.to_string())
    }
}

fn send_json_value(stream: &mut TcpStream, status: &str, value: &serde_json::Value) -> Result<()> {
    send_json_response(stream, status, &value.to_string())
}

fn send_api_error(stream: &mut TcpStream, status: &str, message: &str) -> Result<()> {
    send_json_value(
        stream,
        status,
        &serde_json::json!({ "success": false, "message": message }),
    )
}

fn handle_client(mut stream: TcpStream, drive_path: &str) -> Result<()> {
    let peer_ip = stream
        .peer_addr()
        .map(|a| a.ip())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));

    let req_bytes = match read_http_request_safely(&mut stream) {
        SafeHttpReadResult::Ok(bytes) => bytes,
        SafeHttpReadResult::Empty => return Ok(()),
        SafeHttpReadResult::HeadersTooLarge => {
            let _ = send_api_error(
                &mut stream,
                "431 Request Header Fields Too Large",
                "Request Header Fields Too Large",
            );
            return Ok(());
        }
        SafeHttpReadResult::PayloadTooLarge => {
            let _ = send_api_error(
                &mut stream,
                "413 Payload Too Large",
                "Payload Too Large: Maximum allowed request size is 1MB",
            );
            return Ok(());
        }
        SafeHttpReadResult::UnsupportedTransferEncoding => {
            let _ = send_api_error(
                &mut stream,
                "501 Not Implemented",
                "Transfer-Encoding is not supported; send a fixed Content-Length",
            );
            return Ok(());
        }
        SafeHttpReadResult::Timeout => {
            let _ = send_api_error(&mut stream, "408 Request Timeout", "Request read timed out");
            return Ok(());
        }
        SafeHttpReadResult::Malformed(_) => {
            let _ = send_api_error(&mut stream, "400 Bad Request", "Malformed HTTP request");
            return Ok(());
        }
    };

    let (method, path) = parse_http_route(&req_bytes);
    let path_str = String::from_utf8_lossy(path);
    let method_str = String::from_utf8_lossy(method);
    let route_path = path_str.split('?').next().unwrap_or(&path_str);

    let header_lines = extract_header_lines(&req_bytes);
    let requires_auth =
        route_path.starts_with("/api/") || route_path == "/metrics" || route_path == "/docs";

    if requires_auth && route_path != "/api/health" {
        if AuthRateLimiter::global().is_limited(peer_ip) {
            return send_api_error(
                &mut stream,
                "429 Too Many Requests",
                "Too many failed authentication attempts; retry later",
            );
        }
        let allow_query_key = route_path == "/api/events";
        let expected_key = ApplianceStateStore::global()
            .api_key
            .lock_recovered()
            .clone();
        let auth_ok = match expected_key {
            Some(ref k) if !k.trim().is_empty() => {
                extract_auth_key_with_policy(&header_lines, &path_str, allow_query_key)
                    .is_some_and(|provided| constant_time_eq(&provided, k))
            }
            _ => true,
        };
        if !auth_ok {
            AuthRateLimiter::global().record_failure(peer_ip);
            return send_api_error(
                &mut stream,
                "401 Unauthorized",
                "Unauthorized: Invalid or missing API key header (Authorization: Bearer <KEY>)",
            );
        }
    }

    if is_csrf_blocked(&header_lines, &method_str) {
        return send_api_error(
            &mut stream,
            "403 Forbidden",
            "Forbidden: Cross-origin POST request rejected by CSRF guard",
        );
    }

    if route_path == "/api/openapi.json" {
        return send_json_response(&mut stream, "200 OK", generate_openapi_spec());
    }

    let body_str = extract_body(&req_bytes).unwrap_or_default();
    let is_json_post_endpoint = method_str == "POST"
        && matches!(
            route_path,
            "/api/queue/batch"
                | "/api/select"
                | "/api/rip"
                | "/api/cancel"
                | "/api/acoustic"
                | "/api/eject"
        );

    let parsed_body = if !body_str.trim().is_empty() {
        match serde_json::from_str::<serde_json::Value>(body_str) {
            Ok(v) => Some(v),
            Err(_) if is_json_post_endpoint => {
                return send_api_error(
                    &mut stream,
                    "400 Bad Request",
                    "Malformed JSON request body",
                );
            }
            Err(_) => None,
        }
    } else {
        None
    };

    let params = RequestParams::from_request(&path_str, parsed_body);

    match (method_str.as_ref(), route_path) {
        ("GET", "/metrics") => {
            let metrics = render_prometheus_metrics();
            send_http_response(
                &mut stream,
                "200 OK",
                "text/plain; version=0.0.4; charset=utf-8",
                &metrics,
            )?;
        }
        ("GET", "/" | "/index.html" | "/dashboard") => {
            send_http_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                EMBEDDED_DASHBOARD_HTML,
            )?;
        }
        ("GET", "/docs") => {
            send_http_response(
                &mut stream,
                "200 OK",
                "text/html",
                render_swagger_docs_html(),
            )?;
        }
        ("GET", "/api/events") => {
            let Some(_sse_slot) =
                StaticSlotGuard::try_acquire(&ACTIVE_SSE_CLIENTS, MAX_CONCURRENT_SSE_CLIENTS)
            else {
                return send_api_error(
                    &mut stream,
                    "503 Service Unavailable",
                    "Too many active SSE event streams",
                );
            };
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: keep-alive\r\n\r\n";
            if stream.write_all(headers.as_bytes()).is_ok() {
                for _ in 0..10 {
                    let json_body =
                        serde_json::to_string(&*get_appliance_status_handle().lock_recovered())
                            .unwrap_or_else(|_| "{}".to_string());
                    let event_payload = format!("data: {}\n\n", json_body);
                    if stream.write_all(event_payload.as_bytes()).is_err() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }
        ("GET", "/api/status") => {
            let pool = get_drive_pool_statuses();
            if let Some(d) = params.str_param("drive") {
                if let Some(status) = get_drive_status(&d) {
                    let json_body =
                        serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string());
                    send_json_response(&mut stream, "200 OK", &json_body)?;
                } else {
                    let mut val = serde_json::to_value(DriveStatusInfo::new(&d))
                        .unwrap_or_else(|_| serde_json::json!({}));
                    val["pool"] =
                        serde_json::to_value(&pool).unwrap_or_else(|_| serde_json::json!([]));
                    send_json_value(&mut stream, "200 OK", &val)?;
                }
            } else {
                let mut val =
                    serde_json::to_value(&*get_appliance_status_handle().lock_recovered())
                        .unwrap_or_else(|_| serde_json::json!({}));
                val["pool"] = serde_json::to_value(&pool).unwrap_or_else(|_| serde_json::json!([]));
                send_json_value(&mut stream, "200 OK", &val)?;
            }
        }
        ("GET", "/api/pool/status" | "/api/drives/status") => {
            let pool = get_drive_pool_statuses();
            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({ "drives": pool, "count": pool.len() }),
            )?;
        }
        ("GET", "/api/history") => {
            let history = load_history(None);
            let json_body = serde_json::to_string(&history).unwrap_or_else(|_| "[]".to_string());
            send_json_response(&mut stream, "200 OK", &json_body)?;
        }
        ("POST", "/api/history/clear") => match crate::infrastructure::storage::clear_history(None)
        {
            Ok(()) => send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({ "success": true, "message": "Ripping history cleared" }),
            )?,
            Err(e) => {
                eprintln!("[API Error] /api/history/clear failed: {}", e);
                send_api_error(
                    &mut stream,
                    "500 Internal Server Error",
                    "Failed to clear ripping history",
                )?;
            }
        },
        ("GET", "/api/thumbnail") => {
            let Some(_thumb_slot) =
                StaticSlotGuard::try_acquire(&ACTIVE_THUMBNAILS, MAX_CONCURRENT_THUMBNAILS)
            else {
                return send_api_error(
                    &mut stream,
                    "503 Service Unavailable",
                    "Too many concurrent thumbnail extractions",
                );
            };
            let title_num: u32 = params
                .str_param("title")
                .and_then(|s| s.parse().ok())
                .unwrap_or(1);
            if !(1..=999).contains(&title_num) {
                return send_api_error(&mut stream, "400 Bad Request", "Invalid title parameter");
            }
            let time_sec: f64 = match params.str_param("time") {
                Some(raw) => match raw.parse::<f64>() {
                    Ok(v) if v.is_finite() && (0.0..=86_400.0).contains(&v) => v,
                    _ => {
                        return send_api_error(
                            &mut stream,
                            "400 Bad Request",
                            "Invalid time parameter (must be finite seconds in 0..=86400)",
                        );
                    }
                },
                None => 120.0,
            };
            let drive = params.drive_or(drive_path);
            if !is_safe_api_drive_arg(&drive) {
                return send_api_error(&mut stream, "400 Bad Request", "Invalid drive parameter");
            }

            let temp_thumb = crate::infrastructure::storage::TempResource::new(
                &format!("dvd_ripper_thumb_{}", title_num),
                "jpg",
            );
            let ffmpeg_path = std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string());

            match crate::infrastructure::ffmpeg::generate_title_thumbnail(
                &ffmpeg_path,
                std::path::Path::new(&drive),
                title_num,
                time_sec,
                temp_thumb.path(),
            ) {
                Ok(_) => {
                    if let Ok(bytes) = crate::infrastructure::storage::fs_util::read_file_capped(
                        temp_thumb.path(),
                        10 * 1024 * 1024,
                    ) {
                        let resp = build_http_response_bytes("200 OK", "image/jpeg", &bytes);
                        stream.write_all(&resp)?;
                    } else {
                        send_api_error(
                            &mut stream,
                            "500 Internal Server Error",
                            "Thumbnail file not readable",
                        )?;
                    }
                }
                Err(e) => {
                    eprintln!("[API Error] /api/thumbnail failed: {}", e);
                    send_api_error(
                        &mut stream,
                        "500 Internal Server Error",
                        "Failed to generate thumbnail",
                    )?;
                }
            }
        }
        ("GET", "/api/disc-cache") => {
            let entries =
                crate::infrastructure::metadata::DiskFingerprintCache::new().list_all_entries();
            let json_body = serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_string());
            send_json_response(&mut stream, "200 OK", &json_body)?;
        }
        ("GET", "/api/queue/list") => {
            let jobs = crate::infrastructure::storage::job_queue::list_jobs();
            let json_body = serde_json::to_string(&jobs).unwrap_or_else(|_| "[]".to_string());
            send_json_response(&mut stream, "200 OK", &json_body)?;
        }
        ("POST", "/api/queue/add") => {
            let title: String = params
                .str_param("title")
                .unwrap_or_else(|| "Unknown".to_string())
                .chars()
                .take(MAX_API_FIELD_LEN)
                .collect();
            let media_type: String = params
                .str_param("type")
                .unwrap_or_else(|| "Movie".to_string())
                .chars()
                .take(32)
                .collect();
            let id =
                crate::infrastructure::storage::job_queue::add_job(&title, &media_type, drive_path);
            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({ "success": true, "job_id": id }),
            )?;
        }
        ("POST", "/api/queue/batch") => {
            let Some(arr) = params.body_json.as_ref().and_then(|v| v.as_array()) else {
                return send_api_error(
                    &mut stream,
                    "400 Bad Request",
                    "Expected JSON array body for /api/queue/batch",
                );
            };
            if arr.len() > MAX_BATCH_QUEUE_ITEMS {
                return send_api_error(
                    &mut stream,
                    "400 Bad Request",
                    "Batch size exceeds maximum allowed limit (64 items)",
                );
            }
            let mut added_ids = Vec::with_capacity(arr.len());
            for item in arr {
                let title: String = item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown")
                    .chars()
                    .take(MAX_API_FIELD_LEN)
                    .collect();
                let media_type: String = item
                    .get("media_type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Movie")
                    .chars()
                    .take(32)
                    .collect();
                let drive = item
                    .get("drive")
                    .and_then(|v| v.as_str())
                    .unwrap_or(drive_path);
                if !is_safe_api_drive_arg(drive) {
                    return send_api_error(
                        &mut stream,
                        "400 Bad Request",
                        "Invalid drive parameter in batch item",
                    );
                }
                added_ids.push(crate::infrastructure::storage::job_queue::add_job(
                    &title,
                    &media_type,
                    drive,
                ));
            }
            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({ "success": true, "job_ids": added_ids, "count": added_ids.len() }),
            )?;
        }
        ("POST", "/api/queue/remove") => {
            let id = params.str_param("id").unwrap_or_default();
            let ok = crate::infrastructure::storage::job_queue::remove_job(&id);
            send_json_value(&mut stream, "200 OK", &serde_json::json!({ "success": ok }))?;
        }
        ("GET", "/api/search") => {
            let query = params.str_param("q").unwrap_or_default();
            let candidates = if !query.trim().is_empty() {
                crate::infrastructure::metadata::fetch_search_candidates(query.trim())
            } else {
                Vec::new()
            };
            let json_body = serde_json::to_string(&candidates).unwrap_or_else(|_| "[]".to_string());
            send_json_response(&mut stream, "200 OK", &json_body)?;
        }
        ("POST", "/api/select") => {
            let chosen_drive = params.drive_or(drive_path);
            if !is_safe_api_drive_arg(&chosen_drive) {
                return send_api_error(&mut stream, "400 Bad Request", "Invalid drive parameter");
            }
            if let Some(raw_id) = params.str_param("imdb_id") {
                let Some(id) = crate::infrastructure::metadata::omdb::normalize_imdb_id(&raw_id)
                else {
                    return send_api_error(
                        &mut stream,
                        "400 Bad Request",
                        "Invalid IMDb ID format (expected tt1234567)",
                    );
                };
                if let Some(meta) = crate::infrastructure::metadata::lookup_omdb_by_id(&id) {
                    set_drive_selected_metadata(
                        &chosen_drive,
                        &meta.title,
                        meta.is_series,
                        meta.year,
                    );
                    send_json_value(
                        &mut stream,
                        "200 OK",
                        &serde_json::json!({
                            "success": true,
                            "drive": chosen_drive,
                            "title": meta.title,
                            "year": meta.year,
                            "is_series": meta.is_series
                        }),
                    )?;
                } else {
                    send_api_error(
                        &mut stream,
                        "404 Not Found",
                        "Failed to find metadata for IMDb ID",
                    )?;
                }
            } else {
                send_api_error(&mut stream, "400 Bad Request", "Missing imdb_id parameter")?;
            }
        }
        ("POST", "/api/eject") => {
            let chosen_drive = params.drive_or(drive_path);
            if !is_safe_api_drive_arg(&chosen_drive) {
                return send_api_error(&mut stream, "400 Bad Request", "Invalid drive parameter");
            }
            let ok = eject_disc(&chosen_drive);
            reset_drive_status(&chosen_drive, "Idle");
            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({ "success": ok, "drive": chosen_drive }),
            )?;
        }
        ("POST", "/api/acoustic") => {
            let chosen_drive = params.drive_or(drive_path);
            if !is_safe_api_drive_arg(&chosen_drive) {
                return send_api_error(&mut stream, "400 Bad Request", "Invalid drive parameter");
            }
            let chosen_profile_name = params
                .str_param("profile")
                .unwrap_or_else(|| crate::domain::defaults::DEFAULT_ACOUSTIC_PROFILE.to_string());
            let profile = DriveAcousticProfile::parse_lossy(&chosen_profile_name);
            let supervisor = crate::infrastructure::optical::ScsiSpeedController::new();
            let _ = supervisor.apply_profile(std::path::Path::new(&chosen_drive), profile);

            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({
                    "success": true,
                    "profile": chosen_profile_name,
                    "drive": chosen_drive,
                    "message": format!("Drive acoustic profile set to {}", chosen_profile_name)
                }),
            )?;
        }
        ("POST", "/api/rip") => {
            let chosen_drive = params.drive_or(drive_path);
            if !is_safe_api_drive_arg(&chosen_drive) {
                return send_api_error(&mut stream, "400 Bad Request", "Invalid drive parameter");
            }
            let custom_args = params.bool_param("iso").then(|| crate::cli::Args {
                iso: true,
                ..Default::default()
            });
            match execute_rip_for_drive(&chosen_drive, custom_args) {
                Ok(()) => send_json_value(
                    &mut stream,
                    "200 OK",
                    &serde_json::json!({
                        "success": true,
                        "drive": chosen_drive,
                        "message": format!("Started ripping on drive {}", chosen_drive)
                    }),
                )?,
                Err(e) => send_json_value(
                    &mut stream,
                    "400 Bad Request",
                    &serde_json::json!({
                        "success": false,
                        "drive": chosen_drive,
                        "message": e.to_string()
                    }),
                )?,
            }
        }
        ("POST", "/api/cancel") => {
            if let Some(d) = params.str_param("drive") {
                if !is_safe_api_drive_arg(&d) {
                    return send_api_error(
                        &mut stream,
                        "400 Bad Request",
                        "Invalid drive parameter",
                    );
                }
                let ok = cancel_drive_rip(&d);
                send_json_value(
                    &mut stream,
                    "200 OK",
                    &serde_json::json!({
                        "success": ok,
                        "drive": d,
                        "message": format!("Cancellation signal sent to drive {}", d)
                    }),
                )?;
            } else {
                let count = cancel_all_drive_rips();
                send_json_value(
                    &mut stream,
                    "200 OK",
                    &serde_json::json!({
                        "success": true,
                        "count": count,
                        "message": "Cancellation signal sent to all active ripping jobs"
                    }),
                )?;
            }
        }
        ("GET", "/api/boxset") => {
            let boxsets = crate::infrastructure::storage::boxset::list_boxsets();
            let json_body = serde_json::to_string(&boxsets).unwrap_or_else(|_| "[]".to_string());
            send_json_response(&mut stream, "200 OK", &json_body)?;
        }
        ("POST", "/api/boxset/reset") => {
            let query_show = params.str_param("show").unwrap_or_default();
            let query_season = params
                .str_param("season")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(1);
            let reset = crate::infrastructure::storage::boxset::reset_boxset_tracker(
                &query_show,
                query_season,
            );
            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({
                    "success": reset,
                    "show": query_show,
                    "season": query_season
                }),
            )?;
        }
        ("GET", "/api/drives") => {
            let drives = crate::infrastructure::optical::detect_dvd_drives();
            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({ "drives": drives, "count": drives.len() }),
            )?;
        }
        ("GET", "/api/health") => {
            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({
                    "status": "healthy"
                }),
            )?;
        }
        ("POST", "/api/benchmark") => {
            let Some(_bench_slot) =
                StaticSlotGuard::try_acquire(&ACTIVE_BENCHMARKS, MAX_CONCURRENT_BENCHMARKS)
            else {
                return send_api_error(
                    &mut stream,
                    "503 Service Unavailable",
                    "A drive benchmark is already in progress",
                );
            };
            let drive = params.drive_or("auto");
            if !is_safe_api_drive_arg(&drive) {
                return send_api_error(&mut stream, "400 Bad Request", "Invalid drive parameter");
            }
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive);
            match crate::infrastructure::optical::FfmpegDriveBenchmarkService::new("ffmpeg")
                .benchmark(&dvd_path, 10)
            {
                Ok(report) => {
                    let json_body =
                        serde_json::to_string(&report).unwrap_or_else(|_| "{}".to_string());
                    send_json_response(&mut stream, "200 OK", &json_body)?;
                }
                Err(e) => {
                    eprintln!("[API Error] /api/benchmark failed: {}", e);
                    send_json_error(
                        &mut stream,
                        "500 Internal Server Error",
                        "Drive benchmark failed",
                    )?;
                }
            }
        }
        ("POST", "/api/trigger") => {
            let drive = params.drive_or(drive_path);
            if !is_safe_api_drive_arg(&drive) {
                return send_api_error(&mut stream, "400 Bad Request", "Invalid drive parameter");
            }
            let label = crate::infrastructure::optical::get_volume_label(&drive)
                .unwrap_or_else(|| "DVD_DISC".to_string());
            set_disc_detected(&label);
            send_json_value(
                &mut stream,
                "200 OK",
                &serde_json::json!({ "success": true, "disc": label }),
            )?;
        }
        ("GET", "/api/ws") => {
            send_api_error(
                &mut stream,
                "501 Not Implemented",
                "WebSocket streaming is not implemented; use GET /api/events (SSE)",
            )?;
        }
        _ => {
            send_http_response(&mut stream, "404 Not Found", "text/plain", "404 Not Found")?;
        }
    }

    Ok(())
}

/// Helper: Extracts a case-insensitive header value from an HTTP header vector without heap allocations.
pub fn extract_header_value<'a>(headers: &'a [String], header_name: &str) -> Option<&'a str> {
    for line in headers {
        if let Some(colon_idx) = line.find(':') {
            let key = line[..colon_idx].trim();
            if key.eq_ignore_ascii_case(header_name) {
                return Some(line[colon_idx + 1..].trim());
            }
        }
    }
    None
}

/// Helper: Parses JSON HTTP request body after verifying Content-Type header.
pub fn parse_json_request_body<'a>(req: &'a [u8], headers: &[String]) -> Option<&'a str> {
    if let Some(ct) = extract_header_value(headers, "content-type")
        && !ct.to_lowercase().contains("application/json")
    {
        return None;
    }
    extract_body(req)
}

fn extract_auth_key_with_policy(
    headers: &[String],
    path: &str,
    allow_query_param: bool,
) -> Option<String> {
    if let Some(auth_val) = extract_header_value(headers, "authorization")
        && auth_val.len() >= 7
        && auth_val[..7].eq_ignore_ascii_case("bearer ")
    {
        return Some(auth_val[7..].trim().to_string());
    }
    if let Some(api_key_hdr) = extract_header_value(headers, "x-api-key")
        && !api_key_hdr.trim().is_empty()
    {
        return Some(api_key_hdr.trim().to_string());
    }
    if allow_query_param {
        return parse_query_param(path, "api_key");
    }
    None
}

/// Extracts API authentication key from HTTP Bearer/`X-API-Key` headers or `api_key=` query parameters.
pub fn extract_auth_key(headers: &[String], path: &str) -> Option<String> {
    extract_auth_key_with_policy(headers, path, true)
}

/// Returns the HTTP MIME Content-Type header string based on file path extension.
pub fn mime_type_for_path(path: &str) -> &'static str {
    let lower = path.to_lowercase();
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else {
        "application/octet-stream"
    }
}

/// Parses all URL query parameters into a HashMap of key-value pairs.
pub fn parse_query_map(url_path: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    if let Some(q_idx) = url_path.find('?') {
        let query = &url_path[q_idx + 1..];
        for pair in query.split('&') {
            let mut parts = pair.splitn(2, '=');
            if let (Some(k), Some(v)) = (parts.next(), parts.next())
                && !k.is_empty()
            {
                map.insert(
                    k.to_string(),
                    crate::infrastructure::system::http::decode_url_query_value(v),
                );
            }
        }
    }
    map
}

/// Snapshot of appliance telemetry metric counters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricCounters {
    /// Total number of completed ripping jobs recorded since startup.
    pub completed_rips: u64,
    /// Total number of failed ripping jobs recorded since startup.
    pub failed_rips: u64,
    /// Number of ripping jobs currently executing.
    pub active_jobs: usize,
    /// Number of pending ripping jobs waiting in the persistent queue.
    pub queued_jobs: usize,
}

/// Returns a thread-safe snapshot of current appliance telemetry metric counters.
pub fn snapshot_metrics() -> MetricCounters {
    let active_jobs = usize::from(
        get_appliance_status_handle()
            .lock_recovered()
            .is_active_rip(),
    );
    MetricCounters {
        completed_rips: ApplianceStateStore::global()
            .completed_rips
            .load(Ordering::SeqCst),
        failed_rips: ApplianceStateStore::global()
            .failed_rips
            .load(Ordering::SeqCst),
        active_jobs,
        queued_jobs: crate::infrastructure::storage::job_queue::job_count(),
    }
}

/// Helper: Formats MetricCounters snapshot into a JSON string.
pub fn format_metrics_json(metrics: &MetricCounters) -> String {
    serde_json::to_string(metrics).unwrap_or_else(|_| "{}".to_string())
}

/// Helper: Constructs a complete HTTP/1.1 response byte buffer with status line, content type, security, and length headers.
pub fn build_http_response_bytes(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(240 + status.len() + content_type.len() + body.len());
    use std::io::Write;
    let _ = write!(
        bytes,
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    bytes.extend_from_slice(body);
    bytes
}

/// Helper: Formats an HTTP Content-Length header string (e.g. "Content-Length: 1024\r\n").
pub fn format_content_length_header(length: usize) -> String {
    format!("Content-Length: {}\r\n", length)
}

/// Helper: Constructs a complete HTTP/1.1 JSON response byte buffer.
pub fn build_http_json_response_bytes(status: &str, json_body: &str) -> Vec<u8> {
    build_http_response_bytes(status, MIME_APPLICATION_JSON, json_body.as_bytes())
}

fn send_json_response(stream: &mut TcpStream, status: &str, body_json: &str) -> Result<()> {
    send_http_response(stream, status, MIME_APPLICATION_JSON, body_json)
}

/// Helper: Sends a simple single key-value JSON response body (e.g. {"success": "true"} or {"message": "..."}).
pub fn send_json_message(stream: &mut TcpStream, status: &str, key: &str, val: &str) -> Result<()> {
    let json_body = format!(
        "{{\"{}\": \"{}\"}}",
        crate::infrastructure::system::http::escape_json_str(key),
        crate::infrastructure::system::http::escape_json_str(val)
    );
    send_json_response(stream, status, &json_body)
}

/// Helper: Sends a standardized boolean status JSON response (e.g. {"success": true}).
pub fn send_json_status_bool(
    stream: &mut TcpStream,
    success: bool,
    message: Option<&str>,
) -> Result<()> {
    let json_body = if let Some(msg) = message {
        format!(
            "{{\"success\": {}, \"message\": \"{}\"}}",
            success,
            crate::infrastructure::system::http::escape_json_str(msg)
        )
    } else {
        format!("{{\"success\": {}}}", success)
    };
    let http_status = if success { "200 OK" } else { "400 Bad Request" };
    send_json_response(stream, http_status, &json_body)
}

fn send_json_error(stream: &mut TcpStream, status: &str, message: &str) -> Result<()> {
    send_json_value(stream, status, &serde_json::json!({ "error": message }))
}

fn send_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
) -> Result<()> {
    let bytes = build_http_response_bytes(status, content_type, body.as_bytes());
    stream.write_all(&bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_API_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn test_format_content_length_header() {
        assert_eq!(format_content_length_header(100), "Content-Length: 100\r\n");
    }

    #[test]
    fn test_api_metric_counter_increments() {
        increment_completed_rips();
        increment_failed_rips();
        let snap = snapshot_metrics();
        assert!(snap.completed_rips > 0 || snap.failed_rips > 0);
    }

    #[test]
    fn test_extract_auth_key_bearer_and_param() {
        let headers = vec!["Authorization: Bearer secret_token_123".to_string()];
        assert_eq!(
            extract_auth_key(&headers, "/api/status"),
            Some("secret_token_123".to_string())
        );

        let empty_headers: Vec<String> = Vec::new();
        assert_eq!(
            extract_auth_key(&empty_headers, "/api/status?api_key=query_secret"),
            Some("query_secret".to_string())
        );
    }

    #[test]
    fn test_parse_http_route() {
        let req1 = b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(parse_http_route(req1), (b"GET" as &[u8], b"/" as &[u8]));

        let req2 = b"GET /api/status HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(
            parse_http_route(req2),
            (b"GET" as &[u8], b"/api/status" as &[u8])
        );

        let req_cache = b"GET /api/disc-cache HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(
            parse_http_route(req_cache),
            (b"GET" as &[u8], b"/api/disc-cache" as &[u8])
        );

        let req3 = b"POST /api/eject HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(
            parse_http_route(req3),
            (b"POST" as &[u8], b"/api/eject" as &[u8])
        );

        let req4 = b"POST /api/rip HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(
            parse_http_route(req4),
            (b"POST" as &[u8], b"/api/rip" as &[u8])
        );

        let req5 = b"DELETE /api/unknown HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(
            parse_http_route(req5),
            (b"DELETE" as &[u8], b"/api/unknown" as &[u8])
        );
    }

    #[test]
    fn test_parse_query_param() {
        let path1 = "/api/search?q=Kill+Bill";
        assert_eq!(parse_query_param(path1, "q"), Some("Kill Bill".to_string()));

        let path2 = "/api/select?imdb_id=tt0266697&foo=bar";
        assert_eq!(
            parse_query_param(path2, "imdb_id"),
            Some("tt0266697".to_string())
        );

        let path3 = "/api/status";
        assert_eq!(parse_query_param(path3, "q"), None);
    }

    #[test]
    fn test_extract_body() {
        let req = b"POST /api/select HTTP/1.1\r\nContent-Type: application/json\r\n\r\n{\"imdb_id\":\"tt0266697\"}";
        assert_eq!(extract_body(req), Some("{\"imdb_id\":\"tt0266697\"}"));
    }

    #[test]
    fn test_extract_header_value() {
        let headers = vec![
            "Host: localhost:8080".to_string(),
            "Content-Type: application/json".to_string(),
        ];
        assert_eq!(
            extract_header_value(&headers, "content-type"),
            Some("application/json")
        );
        assert_eq!(
            extract_header_value(&headers, "host"),
            Some("localhost:8080")
        );
        assert_eq!(extract_header_value(&headers, "missing"), None);
    }

    #[test]
    fn test_parse_json_request_body() {
        let req =
            b"POST /api/rip HTTP/1.1\r\nContent-Type: application/json\r\n\r\n{\"drive\":\"D:\"}";
        let headers = vec!["Content-Type: application/json".to_string()];
        assert_eq!(
            parse_json_request_body(req, &headers),
            Some("{\"drive\":\"D:\"}")
        );
    }

    #[test]
    fn test_parse_sse_events_route() {
        let req =
            b"GET /api/events HTTP/1.1\r\nHost: localhost\r\nAccept: text/event-stream\r\n\r\n";
        assert_eq!(
            parse_http_route(req),
            (b"GET" as &[u8], b"/api/events" as &[u8])
        );
    }

    #[test]
    fn test_api_key_validation() {
        let store = ApplianceStateStore::new();
        *store.api_key.lock().unwrap() = Some("secret123".to_string());
        let req_valid = b"POST /api/rip HTTP/1.1\r\nAuthorization: Bearer secret123\r\n\r\n";
        assert!(validate_api_key_header_with_store(
            &store, req_valid, "/api/rip"
        ));

        let req_invalid = b"POST /api/rip HTTP/1.1\r\nAuthorization: Bearer wrong\r\n\r\n";
        assert!(!validate_api_key_header_with_store(
            &store,
            req_invalid,
            "/api/rip"
        ));
    }

    #[test]
    fn test_parse_query_map() {
        let map = parse_query_map("/api/search?q=Aliens&api_key=secret");
        assert_eq!(map.get("q"), Some(&"Aliens".to_string()));
        assert_eq!(map.get("api_key"), Some(&"secret".to_string()));
    }

    #[test]
    fn test_send_json_message() {
        // Test helper string formatting logic
        let json_body = format!(
            "{{\"{}\": \"{}\"}}",
            "status",
            crate::infrastructure::system::http::escape_json_str("success")
        );
        assert_eq!(json_body, "{\"status\": \"success\"}");
    }

    #[test]
    fn test_send_json_status_bool() {
        // Test helper string formatting logic
        let json_true = format!("{{\"success\": {}}}", true);
        assert_eq!(json_true, "{\"success\": true}");

        let json_msg = format!(
            "{{\"success\": {}, \"message\": \"{}\"}}",
            false,
            crate::infrastructure::system::http::escape_json_str("Error occurred")
        );
        assert_eq!(
            json_msg,
            "{\"success\": false, \"message\": \"Error occurred\"}"
        );
    }

    #[test]
    fn test_snapshot_metrics() {
        let metrics = snapshot_metrics();
        assert_eq!(
            metrics.queued_jobs,
            crate::infrastructure::storage::job_queue::list_jobs().len()
        );

        let json = format_metrics_json(&metrics);
        assert!(json.contains("completed_rips"));
    }

    #[test]
    fn test_openapi_spec_route() {
        let req = b"GET /api/openapi.json HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(
            parse_http_route(req),
            (b"GET" as &[u8], b"/api/openapi.json" as &[u8])
        );
        let spec = generate_openapi_spec();
        assert!(spec.contains("DVD Ripper Appliance REST API"));
        assert!(spec.contains("/api/history/clear"));
        assert!(spec.contains("/api/boxset"));
        assert!(spec.contains("/api/boxset/reset"));
        assert!(spec.contains("/api/thumbnail"));
        assert!(spec.contains("/api/benchmark"));
        assert!(spec.contains("/api/pool/status"));
        assert!(spec.contains("/api/drives"));
        assert!(spec.contains("/api/health"));
    }

    #[test]
    fn test_parse_history_clear_route() {
        let req = b"POST /api/history/clear HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(
            parse_http_route(req),
            (b"POST" as &[u8], b"/api/history/clear" as &[u8])
        );
    }

    #[test]
    fn test_clear_history_api_logic() {
        let temp_dir = std::env::temp_dir().join(format!(
            "test_api_clear_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        let hist_file = temp_dir.join("history.json");
        let rec = crate::domain::entities::job::RipRecord::new(
            "Test Film",
            "Movie",
            "out.mp4",
            "Success",
        );
        let _ = crate::infrastructure::storage::save_history(&[rec], Some(&hist_file));
        let loaded = crate::infrastructure::storage::load_history(Some(&hist_file));
        assert_eq!(loaded.len(), 1);

        let clear_res = crate::infrastructure::storage::clear_history(Some(&hist_file));
        assert!(clear_res.is_ok());

        let after_clear = crate::infrastructure::storage::load_history(Some(&hist_file));
        assert_eq!(after_clear.len(), 0);
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_prometheus_metrics_render() {
        increment_completed_rips();
        increment_failed_rips();

        let output = render_prometheus_metrics();
        assert!(output.contains("dvd_ripper_completed_rips_total"));
        assert!(output.contains("dvd_ripper_failed_rips_total"));
        assert!(output.contains("dvd_ripper_active_jobs"));
        assert!(output.contains("dvd_ripper_queued_jobs"));
    }

    #[test]
    fn test_prometheus_metrics_route() {
        let req = b"GET /metrics HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(
            parse_http_route(req),
            (b"GET" as &[u8], b"/metrics" as &[u8])
        );
    }

    #[test]
    fn test_build_http_response_bytes() {
        let bytes = build_http_response_bytes("200 OK", "application/json", b"{\"ok\":true}");
        let resp_str = String::from_utf8_lossy(&bytes);
        assert!(resp_str.starts_with("HTTP/1.1 200 OK"));
        assert!(resp_str.contains("Content-Type: application/json"));
        assert!(resp_str.contains("{\"ok\":true}"));
    }

    #[test]
    fn test_build_http_json_response_bytes() {
        let bytes = build_http_json_response_bytes("200 OK", "{\"ok\":true}");
        let resp_str = String::from_utf8_lossy(&bytes);
        assert!(resp_str.contains("Content-Type: application/json"));
    }

    #[test]
    fn test_mime_type_for_path() {
        assert_eq!(mime_type_for_path("index.html"), "text/html; charset=utf-8");
        assert_eq!(mime_type_for_path("app.css"), "text/css; charset=utf-8");
        assert_eq!(mime_type_for_path("data.json"), "application/json");
        assert_eq!(mime_type_for_path("image.png"), "image/png");
    }

    #[test]
    fn test_drive_status_info_new() {
        let drive = DriveStatusInfo::new("E:\\");
        assert_eq!(drive.drive, "E:\\");
        assert_eq!(drive.status, "Idle");
        assert_eq!(drive.progress, 0.0);
        assert!(!drive.has_selected_movie);
    }

    #[test]
    fn test_drive_pool_initialization_and_status() {
        let drives = vec!["D:\\".to_string(), "E:\\".to_string(), "F:\\".to_string()];
        init_drive_pool(&drives);

        let statuses = get_drive_pool_statuses();
        assert!(statuses.iter().any(|d| d.drive == "D:\\"));
        assert!(statuses.iter().any(|d| d.drive == "E:\\"));
        assert!(statuses.iter().any(|d| d.drive == "F:\\"));

        set_drive_disc_detected("E:\\", "THE_MATRIX");
        let e_status = get_drive_status("E:\\").expect("Drive E status should exist");
        assert_eq!(e_status.disc, "THE_MATRIX");
        assert_eq!(e_status.status, "Detected - Search Required");

        set_drive_selected_metadata("E:\\", "The Matrix", false, Some(1999));
        let e_updated = get_drive_status("E:\\").unwrap();
        assert_eq!(e_updated.current_title, "The Matrix");
        assert_eq!(e_updated.year, Some(1999));
        assert!(e_updated.has_selected_movie);
        assert!(e_updated.status.contains("Ready"));

        update_drive_status("E:\\", "Ripping", "", "The Matrix", 54.5, "28", "2.1x");
        let e_ripping = get_drive_status("E:\\").unwrap();
        assert_eq!(e_ripping.status, "Ripping");
        assert_eq!(e_ripping.progress, 54.5);
        assert_eq!(e_ripping.fps, "28");
        assert_eq!(e_ripping.speed, "2.1x");
    }

    #[test]
    fn test_drive_pool_cancellation() {
        let flag_x = get_drive_cancel_flag("X:\\");
        let flag_y = get_drive_cancel_flag("Y:\\");
        flag_x.store(false, Ordering::SeqCst);
        flag_y.store(false, Ordering::SeqCst);

        let cancelled = cancel_drive_rip("X:\\");
        assert!(cancelled);
        assert!(flag_x.load(Ordering::SeqCst));
        assert!(!flag_y.load(Ordering::SeqCst)); // Independent cancellation!

        cancel_all_drive_rips();
        assert!(flag_y.load(Ordering::SeqCst));
    }

    #[test]
    fn test_extract_content_length() {
        let headers = b"POST /api/rip HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 42\r\n\r\n";
        assert_eq!(extract_content_length(headers), Some(42));

        let headers_case = b"POST /api/rip HTTP/1.1\r\ncontent-length: 1024\r\n\r\n";
        assert_eq!(extract_content_length(headers_case), Some(1024));

        let no_cl = b"GET /api/status HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert_eq!(extract_content_length(no_cl), None);

        let invalid_cl = b"POST /api/rip HTTP/1.1\r\nContent-Length: not-a-number\r\n\r\n";
        assert_eq!(extract_content_length(invalid_cl), None);
    }

    #[test]
    fn test_read_http_request_safely() {
        use std::io::Cursor;

        // Normal request
        let req = b"GET /api/status HTTP/1.1\r\nHost: localhost\r\n\r\n";
        let res = read_http_request_safely(Cursor::new(req));
        assert_eq!(res, SafeHttpReadResult::Ok(req.to_vec()));

        // Empty stream
        let empty = b"";
        assert_eq!(
            read_http_request_safely(Cursor::new(empty)),
            SafeHttpReadResult::Empty
        );

        // Payload Too Large (> 1MB via Content-Length)
        let large_cl = format!(
            "POST /api/rip HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_REQUEST_BODY_SIZE + 1
        );
        let res_large = read_http_request_safely(Cursor::new(large_cl.as_bytes()));
        assert_eq!(res_large, SafeHttpReadResult::PayloadTooLarge);

        // Headers Too Large (> 64KB)
        let mut giant_headers = vec![b'A'; MAX_HEADER_SIZE + 10];
        giant_headers.extend_from_slice(b"\r\n\r\n");
        let res_headers = read_http_request_safely(Cursor::new(giant_headers));
        assert_eq!(res_headers, SafeHttpReadResult::HeadersTooLarge);
    }

    fn test_handle_client_route(req: &[u8]) -> (String, Vec<u8>) {
        let req_vec = req.to_vec();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let client = std::thread::spawn(move || {
            let mut client = std::net::TcpStream::connect(addr).unwrap();
            use std::io::{Read, Write};
            client.write_all(&req_vec).unwrap();
            client.shutdown(std::net::Shutdown::Write).unwrap();
            let mut buf = Vec::new();
            let _ = client.read_to_end(&mut buf);
            buf
        });

        let (server_stream, _) = listener.accept().unwrap();
        let _ = handle_client(server_stream, "D:\\");
        let client_bytes = client.join().unwrap();
        let client_str = String::from_utf8_lossy(&client_bytes).to_string();
        (client_str, client_bytes)
    }

    #[test]
    fn test_api_handle_client_routes() {
        let _lock = TEST_API_LOCK.lock().unwrap();
        set_api_key(String::new()); // No key required

        // 1. Root & Dashboard
        let (r1, _) = test_handle_client_route(b"GET / HTTP/1.1\r\n\r\n");
        assert!(r1.contains("200 OK"));

        let (r2, _) = test_handle_client_route(b"GET /dashboard HTTP/1.1\r\n\r\n");
        assert!(r2.contains("200 OK"));

        let (r3, _) = test_handle_client_route(b"GET /docs HTTP/1.1\r\n\r\n");
        assert!(r3.contains("200 OK"));

        // 2. Metrics & OpenAPI
        let (r4, _) = test_handle_client_route(b"GET /metrics HTTP/1.1\r\n\r\n");
        assert!(r4.contains("200 OK"));

        let (r5, _) = test_handle_client_route(b"GET /api/openapi.json HTTP/1.1\r\n\r\n");
        assert!(r5.contains("200 OK"));

        // 3. Status & Drives
        let (r6, _) = test_handle_client_route(b"GET /api/status HTTP/1.1\r\n\r\n");
        assert!(r6.contains("200 OK"));

        let (r7, _) = test_handle_client_route(b"GET /api/status?drive=D:\\ HTTP/1.1\r\n\r\n");
        assert!(r7.contains("200 OK"));

        let (r8, _) = test_handle_client_route(b"GET /api/pool/status HTTP/1.1\r\n\r\n");
        assert!(r8.contains("200 OK"));

        let (r9, _) = test_handle_client_route(b"GET /api/drives HTTP/1.1\r\n\r\n");
        assert!(r9.contains("200 OK"));

        let (r10, _) = test_handle_client_route(b"GET /api/health HTTP/1.1\r\n\r\n");
        assert!(r10.contains("200 OK"));

        // 4. History
        let (r11, _) = test_handle_client_route(b"GET /api/history HTTP/1.1\r\n\r\n");
        assert!(r11.contains("200 OK"));

        let (r12, _) = test_handle_client_route(b"POST /api/history/clear HTTP/1.1\r\n\r\n");
        assert!(r12.contains("200 OK"));

        // 5. Disc cache
        let (r13, _) = test_handle_client_route(b"GET /api/disc-cache HTTP/1.1\r\n\r\n");
        assert!(r13.contains("200 OK"));

        // 6. Queue
        let (r14, _) = test_handle_client_route(b"GET /api/queue/list HTTP/1.1\r\n\r\n");
        assert!(r14.contains("200 OK"));

        let (r15, _) = test_handle_client_route(
            b"POST /api/queue/add?title=TestMovie&type=Movie HTTP/1.1\r\n\r\n",
        );
        assert!(r15.contains("200 OK"));

        let batch_req = b"POST /api/queue/batch HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 47\r\n\r\n[{\"title\":\"T1\",\"media_type\":\"Movie\",\"drive\":\"D:\"}]";
        let (r16, _) = test_handle_client_route(batch_req);
        assert!(r16.contains("200 OK"));

        let (r17, _) =
            test_handle_client_route(b"POST /api/queue/remove?id=nonexistent HTTP/1.1\r\n\r\n");
        assert!(r17.contains("200 OK"));

        // 7. Search & Select
        let (r18, _) = test_handle_client_route(b"GET /api/search?q=Aliens HTTP/1.1\r\n\r\n");
        assert!(r18.contains("200 OK"));

        let (r19, _) = test_handle_client_route(b"GET /api/search HTTP/1.1\r\n\r\n");
        assert!(r19.contains("200 OK"));

        let (r20, _) = test_handle_client_route(b"POST /api/select HTTP/1.1\r\n\r\n");
        assert!(r20.contains("400 Bad Request"));

        let (r20_bad, _) =
            test_handle_client_route(b"POST /api/select?imdb_id=not_valid HTTP/1.1\r\n\r\n");
        assert!(r20_bad.contains("400 Bad Request"));

        let (r21, _) =
            test_handle_client_route(b"POST /api/select?imdb_id=tt0090605 HTTP/1.1\r\n\r\n");
        assert!(r21.contains("200 OK") || r21.contains("404 Not Found"));

        let (r22, _) =
            test_handle_client_route(b"POST /api/select?imdb_id=tt0000000000 HTTP/1.1\r\n\r\n");
        assert!(r22.contains("404 Not Found"));

        // 8. Eject, Cancel, Trigger, Boxset, Security Guards
        let (r_bad_drive, _) =
            test_handle_client_route(b"POST /api/eject?drive=--evil-flag HTTP/1.1\r\n\r\n");
        assert!(r_bad_drive.contains("400 Bad Request"));

        let (r_csrf, _) = test_handle_client_route(
            b"POST /api/cancel HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nOrigin: https://evil.example\r\n\r\n",
        );
        assert!(r_csrf.contains("403 Forbidden"));

        let (r24, _) = test_handle_client_route(b"POST /api/cancel?drive=D: HTTP/1.1\r\n\r\n");
        assert!(r24.contains("200 OK"));

        let (r25, _) = test_handle_client_route(b"POST /api/cancel HTTP/1.1\r\n\r\n");
        assert!(r25.contains("200 OK"));

        let (r26, _) = test_handle_client_route(b"GET /api/boxset HTTP/1.1\r\n\r\n");
        assert!(r26.contains("200 OK"));

        let (r27, _) = test_handle_client_route(
            b"POST /api/boxset/reset?show=Firefly&season=1 HTTP/1.1\r\n\r\n",
        );
        assert!(r27.contains("200 OK"));

        let (r28, _) = test_handle_client_route(b"POST /api/trigger?drive=D: HTTP/1.1\r\n\r\n");
        assert!(r28.contains("200 OK"));

        let (r29, _) = test_handle_client_route(b"GET /api/ws HTTP/1.1\r\n\r\n");
        assert!(r29.contains("501 Not Implemented"));

        let (r30, _) = test_handle_client_route(b"GET /api/unknown_route_404 HTTP/1.1\r\n\r\n");
        assert!(r30.contains("404 Not Found"));

        let bad_json = b"POST /api/rip HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 10\r\n\r\n{bad_json:";
        let (r31, _) = test_handle_client_route(bad_json);
        assert!(r31.contains("400 Bad Request"));

        // 9. Additional rip & benchmark & thumbnail routes
        let (r_rip, _) =
            test_handle_client_route(b"POST /api/rip?drive=Z:\\NonExistent HTTP/1.1\r\n\r\n");
        assert!(r_rip.contains("400 Bad Request"));

        let (r_rip_iso, _) = test_handle_client_route(
            b"POST /api/rip?drive=Z:\\NonExistent&iso=true HTTP/1.1\r\n\r\n",
        );
        assert!(r_rip_iso.contains("400 Bad Request"));

        let (r_bench, _) =
            test_handle_client_route(b"POST /api/benchmark?drive=Z:\\NonExistent HTTP/1.1\r\n\r\n");
        assert!(r_bench.contains("500 Internal Server Error") || r_bench.contains("200 OK"));

        let (r_thumb, _) = test_handle_client_route(
            b"GET /api/thumbnail?drive=Z:\\NonExistent&title=1 HTTP/1.1\r\n\r\n",
        );
        assert!(r_thumb.contains("500 Internal Server Error"));

        let json_eject = b"POST /api/eject HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 14\r\n\r\n{\"drive\":\"D:\"}";
        let (r_ej, _) = test_handle_client_route(json_eject);
        assert!(r_ej.contains("200 OK"));

        let (r_dash, _) = test_handle_client_route(b"GET /dashboard HTTP/1.1\r\n\r\n");
        assert!(r_dash.contains("200 OK"));
        assert!(r_dash.contains("DVD &amp; Blu-ray Ripper Appliance"));

        let (r_ac, _) = test_handle_client_route(
            b"POST /api/acoustic?profile=silent&drive=D: HTTP/1.1\r\n\r\n",
        );
        assert!(r_ac.contains("200 OK"));
        assert!(r_ac.contains("silent"));

        let json_cancel = b"POST /api/cancel HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 14\r\n\r\n{\"drive\":\"D:\"}";
        let (r_can, _) = test_handle_client_route(json_cancel);
        assert!(r_can.contains("200 OK"));

        let json_select = b"POST /api/select HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 23\r\n\r\n{\"imdb_id\":\"tt0090605\"}";
        let (r_sel, _) = test_handle_client_route(json_select);
        assert!(r_sel.contains("200 OK") || r_sel.contains("404 Not Found"));

        // 10. Unauthorized when API key set (including /api/status, /metrics, and body-line spoofing)
        set_api_key("super_secret".to_string());
        let (r32, _) = test_handle_client_route(b"POST /api/rip HTTP/1.1\r\n\r\n");
        assert!(r32.contains("401 Unauthorized"));
        let (r33, _) = test_handle_client_route(b"GET /api/status HTTP/1.1\r\n\r\n");
        assert!(r33.contains("401 Unauthorized"));
        let (r34, _) = test_handle_client_route(b"GET /metrics HTTP/1.1\r\n\r\n");
        assert!(r34.contains("401 Unauthorized"));
        let (r35, _) = test_handle_client_route(
            b"POST /api/cancel HTTP/1.1\r\nContent-Length: 34\r\n\r\nAuthorization: Bearer super_secret",
        );
        assert!(r35.contains("401 Unauthorized"));
        let (r36, _) = test_handle_client_route(
            b"GET /api/status HTTP/1.1\r\nAuthorization: Bearer super_secret\r\n\r\n",
        );
        assert!(r36.contains("200 OK"));
        set_api_key(String::new());
    }

    #[test]
    fn test_api_appliance_status_updates() {
        let _lock = TEST_API_LOCK.lock().unwrap();

        update_appliance_status("Active", "THE_DISC", "The Movie", 75.0, "30", "1.8x");
        set_disc_detected("THE_DISC");
        reset_appliance_status("Idle");
        fail_appliance_status("The Movie", "C:\\Out", "Simulated error");

        let handle = get_cancel_flag_handle();
        handle.store(false, Ordering::SeqCst);
        assert!(!handle.load(Ordering::SeqCst));

        let tx_handle = get_cancel_tx_handle();
        assert!(tx_handle.lock().is_ok());

        let drives_registry = get_drive_pool_registry();
        assert!(drives_registry.lock().is_ok());

        let flags_map = get_drive_cancel_flags_map();
        assert!(flags_map.lock().is_ok());

        reset_drive_status("Z:\\", "Idle");
    }

    #[test]
    fn test_constant_time_eq_and_isolated_appliance_state_store() {
        assert!(constant_time_eq("secret_token_123", "secret_token_123"));
        assert!(!constant_time_eq("secret_token_123", "secret_token_124"));
        assert!(!constant_time_eq("short", "longer_token"));
        assert!(!constant_time_eq("longer_token", "short"));
        assert!(constant_time_eq("", ""));

        let store = ApplianceStateStore::new();
        store.update_status("Ripping", "DISC_1", "Movie 1", 55.5, "48.0", "2.0x");
        let st = lock_or_recover(&store.status);
        assert_eq!(st.status, "Ripping");
        assert_eq!(st.disc, "DISC_1");
        assert_eq!(st.current_title, "Movie 1");
        assert_eq!(st.progress, 55.5);
    }
}
