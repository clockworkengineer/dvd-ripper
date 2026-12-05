use crate::domain::ports::optical_drive::TrayController;
use crate::domain::ports::post_processor::{PostProcessContext, PostProcessor};
use anyhow::{Result, anyhow};
use std::sync::Arc;

/// Controls how [`PostProcessingPipeline`] handles errors returned by individual stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PipelineErrorPolicy {
    /// Logs stage errors to stderr and continues executing remaining stages, returning `Ok(())`.
    #[default]
    BestEffortLog,
    /// Executes all stages, collects every stage error, and returns a combined `Err` if any failed.
    CollectErrors,
    /// Stops immediately on the first stage error and returns it to the caller.
    FailFast,
}

/// Open/Closed Principle (OCP/SOLID): Composite post-processing pipeline executing registered processors.
///
/// # Examples
///
/// ```
/// use std::path::PathBuf;
/// use std::sync::{
///     Arc,
///     atomic::{AtomicUsize, Ordering},
/// };
/// use anyhow::{Result, anyhow};
/// use dvd_ripper::domain::ports::post_processor::{PostProcessContext, PostProcessor};
/// use dvd_ripper::infrastructure::post_processors::{
///     PipelineErrorPolicy, PostProcessingPipeline,
/// };
///
/// struct FailingStage;
/// impl PostProcessor for FailingStage {
///     fn process(&self, _ctx: &PostProcessContext) -> Result<()> {
///         Err(anyhow!("stage failure"))
///     }
/// }
///
/// struct CountingStage(Arc<AtomicUsize>);
/// impl PostProcessor for CountingStage {
///     fn process(&self, _ctx: &PostProcessContext) -> Result<()> {
///         self.0.fetch_add(1, Ordering::SeqCst);
///         Ok(())
///     }
/// }
///
/// let ran = Arc::new(AtomicUsize::new(0));
/// let pipeline = PostProcessingPipeline::new(vec![
///     Box::new(FailingStage),
///     Box::new(CountingStage(Arc::clone(&ran))),
/// ])
/// .with_error_policy(PipelineErrorPolicy::FailFast);
///
/// let ctx = PostProcessContext::new(Some(PathBuf::from("movie.mp4")), "Example", "D:\\");
/// assert!(pipeline.process(&ctx).is_err());
/// assert_eq!(ran.load(Ordering::SeqCst), 0);
/// ```
pub struct PostProcessingPipeline {
    processors: Vec<Box<dyn PostProcessor>>,
    error_policy: PipelineErrorPolicy,
}

impl PostProcessingPipeline {
    /// Creates a pipeline with the given processors and the default [`PipelineErrorPolicy::BestEffortLog`] policy.
    #[must_use]
    pub fn new(processors: Vec<Box<dyn PostProcessor>>) -> Self {
        Self {
            processors,
            error_policy: PipelineErrorPolicy::BestEffortLog,
        }
    }

    /// Creates an empty pipeline with no registered post-processors.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            processors: Vec::new(),
            error_policy: PipelineErrorPolicy::BestEffortLog,
        }
    }

    /// Configures the [`PipelineErrorPolicy`] governing error propagation across stages.
    #[must_use]
    pub fn with_error_policy(mut self, policy: PipelineErrorPolicy) -> Self {
        self.error_policy = policy;
        self
    }

    /// Returns the active [`PipelineErrorPolicy`].
    #[must_use]
    pub fn error_policy(&self) -> PipelineErrorPolicy {
        self.error_policy
    }

    /// Appends a [`PostProcessor`] to the end of the pipeline.
    pub fn add_processor(&mut self, processor: Box<dyn PostProcessor>) {
        self.processors.push(processor);
    }

    /// Inserts a [`PostProcessor`] before stage index `index` (clamped to [`stage_count`](Self::stage_count)).
    pub fn insert_before(&mut self, index: usize, processor: Box<dyn PostProcessor>) {
        let clamped = index.min(self.processors.len());
        self.processors.insert(clamped, processor);
    }

    /// Returns the number of registered post-processing stages.
    #[must_use]
    pub fn stage_count(&self) -> usize {
        self.processors.len()
    }

    /// Builds the standard production post-processing pipeline.
    #[must_use]
    pub fn build_production(tray_controller: Option<Arc<dyn TrayController>>) -> Self {
        let processors: Vec<Box<dyn PostProcessor>> = vec![
            Box::new(super::artwork::ArtworkPostProcessor),
            Box::new(super::nfo::NfoPostProcessor),
            Box::new(super::checksum::ChecksumPostProcessor),
            Box::new(super::audit_log::AuditLogPostProcessor),
            Box::new(super::history_purge::HistoryPurgePostProcessor),
            Box::new(super::script_hook::ScriptHookPostProcessor),
            Box::new(super::media_server::MediaServerScanPostProcessor),
            Box::new(super::tray_eject::TrayEjectPostProcessor::new(
                tray_controller,
            )),
        ];
        Self::new(processors)
    }
}

impl PostProcessor for PostProcessingPipeline {
    fn process(&self, ctx: &PostProcessContext) -> Result<()> {
        let mut collected: Vec<String> = Vec::new();
        for (idx, processor) in self.processors.iter().enumerate() {
            if let Err(e) = processor.process(ctx) {
                match self.error_policy {
                    PipelineErrorPolicy::BestEffortLog => {
                        eprintln!("Warning: Post-processor #{} execution error: {}", idx, e);
                    }
                    PipelineErrorPolicy::CollectErrors => {
                        collected.push(format!("stage #{}: {}", idx, e));
                    }
                    PipelineErrorPolicy::FailFast => {
                        return Err(e);
                    }
                }
            }
        }
        if !collected.is_empty() {
            return Err(anyhow!(
                "Post-processing pipeline encountered {} error(s): {}",
                collected.len(),
                collected.join("; ")
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingPostProcessor {
        counter: Arc<AtomicUsize>,
    }

    impl PostProcessor for CountingPostProcessor {
        fn process(&self, _ctx: &PostProcessContext) -> Result<()> {
            self.counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn test_pipeline_executes_all_processors() {
        let counter = Arc::new(AtomicUsize::new(0));
        let p1 = Box::new(CountingPostProcessor {
            counter: counter.clone(),
        });
        let p2 = Box::new(CountingPostProcessor {
            counter: counter.clone(),
        });

        let pipeline = PostProcessingPipeline::new(vec![p1, p2]);
        let ctx = PostProcessContext::new(
            Some(PathBuf::from("video.mp4")),
            "Test",
            PathBuf::from("D:\\"),
        );

        pipeline.process(&ctx).unwrap();
        assert_eq!(counter.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn test_pipeline_order_and_fault_isolation() {
        use std::sync::Mutex;

        struct RecordingProcessor {
            label: &'static str,
            fail: bool,
            log: Arc<Mutex<Vec<&'static str>>>,
        }

        impl PostProcessor for RecordingProcessor {
            fn process(&self, _ctx: &PostProcessContext) -> Result<()> {
                self.log.lock().unwrap().push(self.label);
                if self.fail {
                    Err(anyhow::anyhow!("simulated {} failure", self.label))
                } else {
                    Ok(())
                }
            }
        }

        let log = Arc::new(Mutex::new(Vec::new()));
        let mut pipeline = PostProcessingPipeline::empty();
        pipeline.add_processor(Box::new(RecordingProcessor {
            label: "first",
            fail: false,
            log: log.clone(),
        }));
        pipeline.add_processor(Box::new(RecordingProcessor {
            label: "failing_second",
            fail: true,
            log: log.clone(),
        }));
        pipeline.add_processor(Box::new(RecordingProcessor {
            label: "third",
            fail: false,
            log: log.clone(),
        }));

        let ctx = PostProcessContext::new(
            Some(PathBuf::from("movie.mkv")),
            "Fault Isolation",
            PathBuf::from("D:\\"),
        );

        // Pipeline must complete Ok(()) and still execute "third" after "failing_second" errors
        pipeline.process(&ctx).unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            vec!["first", "failing_second", "third"]
        );
    }

    #[test]
    fn test_pipeline_error_policies_insert_before_and_production_builder() {
        use std::sync::Mutex;

        struct TaggedStage {
            name: &'static str,
            fail: bool,
            log: Arc<Mutex<Vec<&'static str>>>,
        }
        impl PostProcessor for TaggedStage {
            fn process(&self, _ctx: &PostProcessContext) -> Result<()> {
                self.log.lock().unwrap().push(self.name);
                if self.fail {
                    Err(anyhow!("{} failed", self.name))
                } else {
                    Ok(())
                }
            }
        }

        let ctx = PostProcessContext::new(
            Some(PathBuf::from("movie.mkv")),
            "Policy Test",
            PathBuf::from("D:\\"),
        );

        // 1. CollectErrors executes all stages and returns combined error
        let log_collect = Arc::new(Mutex::new(Vec::new()));
        let mut collect_pipe =
            PostProcessingPipeline::empty().with_error_policy(PipelineErrorPolicy::CollectErrors);
        assert_eq!(
            collect_pipe.error_policy(),
            PipelineErrorPolicy::CollectErrors
        );
        collect_pipe.add_processor(Box::new(TaggedStage {
            name: "s1_fail",
            fail: true,
            log: log_collect.clone(),
        }));
        collect_pipe.add_processor(Box::new(TaggedStage {
            name: "s2_ok",
            fail: false,
            log: log_collect.clone(),
        }));
        collect_pipe.add_processor(Box::new(TaggedStage {
            name: "s3_fail",
            fail: true,
            log: log_collect.clone(),
        }));
        // insert_before(0, ...) prepends; insert_before(999, ...) clamps to end
        collect_pipe.insert_before(
            0,
            Box::new(TaggedStage {
                name: "s0_pre",
                fail: false,
                log: log_collect.clone(),
            }),
        );
        collect_pipe.insert_before(
            999,
            Box::new(TaggedStage {
                name: "s4_end",
                fail: false,
                log: log_collect.clone(),
            }),
        );
        assert_eq!(collect_pipe.stage_count(), 5);

        let err = collect_pipe.process(&ctx).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("2 error(s)"));
        assert!(msg.contains("s1_fail failed"));
        assert!(msg.contains("s3_fail failed"));
        assert_eq!(
            *log_collect.lock().unwrap(),
            vec!["s0_pre", "s1_fail", "s2_ok", "s3_fail", "s4_end"]
        );

        // 2. FailFast stops immediately on first error
        let log_ff = Arc::new(Mutex::new(Vec::new()));
        let ff_pipe = PostProcessingPipeline::new(vec![
            Box::new(TaggedStage {
                name: "first_ok",
                fail: false,
                log: log_ff.clone(),
            }),
            Box::new(TaggedStage {
                name: "second_fail",
                fail: true,
                log: log_ff.clone(),
            }),
            Box::new(TaggedStage {
                name: "third_skipped",
                fail: false,
                log: log_ff.clone(),
            }),
        ])
        .with_error_policy(PipelineErrorPolicy::FailFast);
        assert_eq!(ff_pipe.error_policy(), PipelineErrorPolicy::FailFast);
        let ff_err = ff_pipe.process(&ctx).unwrap_err();
        assert!(ff_err.to_string().contains("second_fail failed"));
        assert_eq!(*log_ff.lock().unwrap(), vec!["first_ok", "second_fail"]);

        // 3. build_production registers all 8 standard stages
        let prod = PostProcessingPipeline::build_production(None);
        assert_eq!(prod.stage_count(), 8);
        assert_eq!(prod.error_policy(), PipelineErrorPolicy::BestEffortLog);
    }
}
