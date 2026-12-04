//! System-level helpers for OS file dialogs, HTTP validation/pooling, media monitoring, process helpers, and Win32 utilities.

pub mod file_dialog;
pub mod http;
pub mod media_monitor;
pub mod process;
pub mod sync;
pub mod win32;

pub use file_dialog::NativeFileDialogService;
pub use http::{
    MAX_HTTP_IMAGE_BYTES, MAX_HTTP_JSON_BYTES, SsrfPolicy, decode_url_query_value, escape_json_str,
    redact_url_for_log, url_query_escape, validate_http_url_with_policy, validate_safe_http_url,
};
#[cfg(feature = "http")]
pub use http::{
    read_response_bytes_capped, read_response_text_capped, shared_http_client,
    shared_no_redirect_http_client,
};
pub use media_monitor::{MediaArrivalEvent, MediaArrivalMonitor, PollingMediaMonitor};
pub use process::{
    BoundedCommandOutput, DEFAULT_MAX_CMD_OUTPUT_BYTES, command_exists, configure_silent_command,
    run_command_with_timeout, sanitize_cli_path_arg, validate_local_media_input_path,
};
pub use sync::{MutexExt, RwLockExt, lock_or_recover};
