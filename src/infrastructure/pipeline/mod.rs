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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::RecordingProgressObserver;

    #[test]
    fn test_run_with_progress_bridge_without_observer() {
        let res = run_with_progress_bridge(None, "test", |tx| {
            assert!(tx.is_none());
            Ok(42usize)
        })
        .unwrap();
        assert_eq!(res, 42);
    }

    #[test]
    fn test_run_with_progress_bridge_forwards_events_and_errors() {
        let observer = RecordingProgressObserver::new();
        let val = run_with_progress_bridge(Some(&observer), "bridge", |tx| {
            let sender = tx.expect("expected progress sender");
            let _ = sender.send(ProgressEvent::Log("Starting job".to_string()));
            let _ = sender.send(ProgressEvent::Progress {
                percent: 25.0,
                fps: "48.0".to_string(),
                speed: "1.6x".to_string(),
            });
            let _ = sender.send(ProgressEvent::Error("ignored by bridge".to_string()));
            Ok("done")
        })
        .unwrap();

        assert_eq!(val, "done");
        assert_eq!(observer.logs(), vec!["Starting job".to_string()]);
        assert_eq!(
            observer.progress_updates(),
            vec![(25.0, "48.0".to_string(), "1.6x".to_string())]
        );

        // Worker error propagation
        let err = run_with_progress_bridge(Some(&observer), "bridge", |_tx| -> Result<()> {
            Err(anyhow::anyhow!("boom"))
        })
        .unwrap_err();
        assert!(err.to_string().contains("boom"));
    }

    #[test]
    fn test_run_with_progress_bridge_catches_worker_panic() {
        let observer = RecordingProgressObserver::new();
        let err = run_with_progress_bridge(Some(&observer), "ISO archiver", |_tx| -> Result<()> {
            panic!("simulated thread panic");
        })
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("ISO archiver worker thread panicked")
        );
    }
}
