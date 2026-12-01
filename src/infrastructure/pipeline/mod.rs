//! Hardware-accelerated and concurrent streaming pipeline infrastructure.

pub mod stream_tee;

pub use stream_tee::{OPTICAL_TEE_CHUNK_SIZE, tee_stream};

use crate::domain::entities::job::ProgressEvent;
use crate::domain::ports::transcoder::ProgressObserver;
use anyhow::Result;
use std::sync::mpsc::Sender;

/// Spawns `worker_fn` on a background thread with a `ProgressEvent` channel and forwards
/// `Progress` and `Log` events directly into `observer` until the worker finishes.
pub fn run_with_progress_bridge<T, F>(
    observer: Option<&dyn ProgressObserver>,
    thread_label: &str,
    worker_fn: F,
) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(Option<Sender<ProgressEvent>>) -> Result<T> + Send + 'static,
{
    if let Some(obs) = observer {
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || worker_fn(Some(tx)));

        while let Ok(event) = rx.recv() {
            match event {
                ProgressEvent::Progress {
                    percent,
                    fps,
                    speed,
                } => obs.on_progress(percent, &fps, &speed),
                ProgressEvent::Log(line) => obs.on_log(&line),
                _ => {}
            }
        }

        match worker.join() {
            Ok(res) => res,
            Err(_) => Err(anyhow::anyhow!("{} worker thread panicked", thread_label)),
        }
    } else {
        worker_fn(None)
    }
}
