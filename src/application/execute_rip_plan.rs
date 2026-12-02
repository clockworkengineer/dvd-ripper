//! Unified cross-surface rip plan orchestration (DRY across CLI, REST API, Daemon, and GUI).
//!
//! Owns the canonical 3-way dispatch (1:1 ISO dump / TV batch / single title), output path
//! resolution, optional OCR subtitle sidecar processing, and post-processing pipeline execution.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, anyhow};

use crate::AppContainer;
use crate::application::dump_iso::DumpIsoRequest;
use crate::application::rip_single_title::{RipSingleTitleRequest, RipSingleTitleUseCase};
use crate::application::rip_tv_batch::{RipTvBatchRequest, RipTvBatchUseCase};
use crate::cli::Args;
use crate::domain::entities::disc::TvEpisodeInfo;
use crate::domain::entities::media::FilmMetadata;
use crate::domain::entities::options::OutputNamingSpec;
use crate::domain::ports::transcoder::{ProgressObserver, Transcoder};
use crate::infrastructure::storage::output_paths::{
    ensure_absolute_parent_dir, resolve_output_path, resolve_tv_output_path_with_title,
};

/// Parameter object describing a complete rip plan to execute across any presentation surface.
#[derive(Debug, Clone)]
pub struct RipPlanRequest {
    pub args: Args,
    pub dvd_path: PathBuf,
    pub title_name: Option<String>,
    pub title_year: Option<u32>,
    pub volume_label: Option<String>,
    pub expected_runtime_secs: Option<f64>,
    pub poster_bytes: Option<Vec<u8>>,
    /// Pre-detected TV episodes (e.g. from GUI discovery); if empty in `all_episodes` mode,
    /// episodes are probed automatically using `container.stream_prober`.
    pub detected_episodes: Vec<TvEpisodeInfo>,
    /// Optional fallback extension for TV batch rips when `args.mkv` is false (defaults to `"mp4"`).
    pub tv_batch_extension_override: Option<String>,
    /// Whether to run `container.post_processor` upon completion (default `true`).
    pub run_post_processor: bool,
    /// Whether to run subtitle OCR sidecar extraction for single-title rips (default `true`).
    pub run_ocr_sidecar: bool,
}

/// Result returned by [`ExecuteRipPlanUseCase::execute`].
#[derive(Debug, Clone)]
pub struct RipPlanOutcome {
    pub last_output_file: Option<PathBuf>,
    pub ripped_episodes: usize,
}

/// Single-source-of-truth orchestrator for ISO, TV batch, single-episode TV, and single-movie rips.
pub struct ExecuteRipPlanUseCase {
    container: Arc<AppContainer>,
    transcoder_override: Option<Arc<dyn Transcoder>>,
}

impl ExecuteRipPlanUseCase {
    pub fn new(container: Arc<AppContainer>) -> Self {
        Self {
            container,
            transcoder_override: None,
        }
    }

    /// Overrides the container's default [`Transcoder`] for this execution (e.g., disc-specific engine selection).
    pub fn with_transcoder_override(mut self, transcoder: Arc<dyn Transcoder>) -> Self {
        self.transcoder_override = Some(transcoder);
        self
    }

    fn effective_transcoder(&self) -> Arc<dyn Transcoder> {
        self.transcoder_override
            .clone()
            .unwrap_or_else(|| self.container.transcoder.clone())
    }

    fn single_title_use_case(&self) -> RipSingleTitleUseCase {
        RipSingleTitleUseCase::new(
            self.effective_transcoder(),
            self.container.notifier.clone(),
            self.container.disk_guard.clone(),
            self.container.history_repo.clone(),
        )
    }

    fn tv_batch_use_case(&self) -> RipTvBatchUseCase {
        RipTvBatchUseCase::new(
            self.effective_transcoder(),
            self.container.notifier.clone(),
            self.container.disk_guard.clone(),
            self.container.history_repo.clone(),
        )
        .with_ports(
            self.container.tv_metadata_provider.clone(),
            self.container.stream_prober.clone(),
            self.container.boxset_repo.clone(),
        )
    }

    fn emit_log(observer: Option<&dyn ProgressObserver>, msg: &str) {
        if let Some(obs) = observer {
            obs.on_log(msg);
        } else {
            println!("{}", msg);
        }
    }

    /// Executes the configured [`RipPlanRequest`], dispatching ISO / TV / Movie ripping,
    /// optional OCR sidecar generation, and the configured `PostProcessor` pipeline.
    pub fn execute(
        &self,
        request: &RipPlanRequest,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<RipPlanOutcome> {
        let mut args = request.args.clone();

        // Check disk space threshold guard with optional fallback directory
        let fb_dir = args.fallback_out_dir.as_deref().map(Path::new);
        let resolved_out_dir =
            crate::infrastructure::storage::disk_guard::check_disk_space_guard_with_fallback(
                Path::new(&args.out_dir),
                fb_dir,
                args.min_free_gb,
            )?;
        args.out_dir = resolved_out_dir.to_string_lossy().to_string();

        let naming_spec = OutputNamingSpec::from(&args);
        let mut last_output_file: Option<PathBuf> = None;
        let mut ripped_episodes = 0usize;

        if args.iso {
            let absolute_output =
                resolve_output_path(&args, request.title_name.as_deref(), request.title_year)?;
            Self::emit_log(
                observer,
                &format!(
                    "Archival ISO dump will be saved to: {}",
                    absolute_output.display()
                ),
            );
            let mut builder = DumpIsoRequest::builder(&request.dvd_path, &absolute_output)
                .min_free_gb(args.min_free_gb);
            if let Some(ref label) = request.volume_label {
                builder = builder.volume_label(label);
            }
            if let Some(ref title) = request.title_name {
                builder = builder.display_title(title);
            }
            let iso_req = builder.build()?;
            self.container
                .dump_iso_use_case()
                .execute(&iso_req, observer, cancel_flag)?;
            Self::emit_log(observer, "Successfully completed archival 1:1 ISO dump of disc!");
            last_output_file = Some(absolute_output);
        } else if args.tv {
            let show_name = request.title_name.as_deref().unwrap_or("TV Show");

            if args.auto_boxset && args.start_episode == 1 {
                let next_ep = self
                    .container
                    .boxset_repo
                    .get_next_episode(show_name, args.season);
                if next_ep > 1 {
                    args.start_episode = next_ep;
                    Self::emit_log(
                        observer,
                        &format!(
                            "Auto BoxSet Mode: Automatically offset starting episode to S{:02}E{:02} for show '{}'.",
                            args.season, next_ep, show_name
                        ),
                    );
                }
            }

            if args.all_episodes {
                let episodes = if !request.detected_episodes.is_empty() {
                    request.detected_episodes.clone()
                } else {
                    let all_titles = self
                        .container
                        .stream_prober
                        .probe_titles(&request.dvd_path);
                    crate::domain::heuristics::detect_tv_episodes_from_titles(
                        &all_titles,
                        show_name,
                        args.season,
                        args.start_episode,
                        None,
                    )
                };

                if episodes.is_empty() {
                    return Err(anyhow!("No valid TV episode titles found on DVD disc."));
                }

                Self::emit_log(
                    observer,
                    &format!(
                        "Batch ripping {} TV episodes for '{}' (Season {:02}, Start Episode #{})...",
                        episodes.len(),
                        show_name,
                        args.season,
                        args.start_episode
                    ),
                );

                let ext = if let Some(ref forced_ext) = request.tv_batch_extension_override {
                    forced_ext.as_str()
                } else if args.mkv || args.engine.eq_ignore_ascii_case("makemkv") {
                    "mkv"
                } else {
                    "mp4"
                };

                let mut req_builder =
                    RipTvBatchRequest::builder(&request.dvd_path, show_name, &args.out_dir)
                        .tv_dir(&args.tv_dir)
                        .season(args.season)
                        .start_episode(args.start_episode)
                        .episodes(episodes.clone())
                        .min_free_gb(args.min_free_gb)
                        .file_extension(ext)
                        .lookup_episode_titles(true)
                        .track_boxset(args.auto_boxset);

                if let Some(end_ep) = args.end_episode {
                    req_builder = req_builder.end_episode(end_ep);
                }
                if let Some(year) = request.title_year {
                    req_builder = req_builder.metadata(FilmMetadata {
                        title: show_name.to_string(),
                        year: Some(year),
                        is_series: true,
                        ..Default::default()
                    });
                }

                let batch_req = req_builder.build()?;
                ripped_episodes =
                    self.tv_batch_use_case()
                        .execute(&batch_req, observer, cancel_flag)?;
                Self::emit_log(
                    observer,
                    &format!(
                        "Successfully completed batch rip of {} episodes!",
                        ripped_episodes
                    ),
                );

                if let Some(last_ep) = episodes.last() {
                    let sample_path = crate::domain::naming::resolve_tv_episode_output_path(
                        &naming_spec,
                        show_name,
                        request.title_year,
                        args.season,
                        last_ep.episode_num,
                        None,
                    );
                    last_output_file = Some(ensure_absolute_parent_dir(sample_path, false)?);
                }
            } else {
                let ep_num = args.start_episode.max(1);
                let ep_title = self
                    .container
                    .tv_metadata_provider
                    .find_episode_title(show_name, args.season, ep_num)
                    .ok()
                    .flatten();
                let ep_output = resolve_tv_output_path_with_title(
                    &args,
                    Some(show_name),
                    request.title_year,
                    args.season,
                    ep_num,
                    ep_title.as_deref(),
                )?;
                Self::emit_log(
                    observer,
                    &format!("Output file will be saved to: {}", ep_output.display()),
                );

                let ep_name = crate::domain::naming::format_episode_name_with_title(
                    show_name,
                    args.season,
                    ep_num,
                    ep_title.as_deref(),
                );
                let mut req_builder =
                    RipSingleTitleRequest::builder(&request.dvd_path, args.title, &ep_output)
                        .display_title(&ep_name)
                        .min_free_gb(args.min_free_gb);
                if let Some(dur) = request.expected_runtime_secs {
                    req_builder = req_builder.expected_duration(dur);
                }
                let single_req = req_builder.build()?;
                self.single_title_use_case()
                    .execute(&single_req, observer, cancel_flag)?;
                if request.run_ocr_sidecar {
                    let _ = crate::infrastructure::ocr::process_subtitle_ocr_sidecar(
                        &args, &ep_output, &ep_name,
                    );
                }
                ripped_episodes = 1;
                last_output_file = Some(ep_output);
            }
        } else {
            let absolute_output =
                resolve_output_path(&args, request.title_name.as_deref(), request.title_year)?;
            Self::emit_log(
                observer,
                &format!(
                    "Output file will be saved to: {}",
                    absolute_output.display()
                ),
            );

            let display_title = request
                .title_name
                .as_deref()
                .unwrap_or("Unknown DVD Title");
            let mut req_builder =
                RipSingleTitleRequest::builder(&request.dvd_path, args.title, &absolute_output)
                    .display_title(display_title)
                    .min_free_gb(args.min_free_gb);
            if let Some(dur) = request.expected_runtime_secs {
                req_builder = req_builder.expected_duration(dur);
            }
            let single_req = req_builder.build()?;
            self.single_title_use_case()
                .execute(&single_req, observer, cancel_flag)?;
            if request.run_ocr_sidecar {
                let _ = crate::infrastructure::ocr::process_subtitle_ocr_sidecar(
                    &args,
                    &absolute_output,
                    display_title,
                );
            }
            last_output_file = Some(absolute_output);
        }

        if request.run_post_processor {
            let post_title = request
                .title_name
                .clone()
                .unwrap_or_else(|| "DVD Rip".to_string());
            let post_context = args.to_post_process_context(
                last_output_file.clone(),
                &post_title,
                request.title_year,
                request.dvd_path.clone(),
                request.poster_bytes.clone(),
            );
            let _ = self.container.post_processor.process(&post_context);
        }

        Ok(RipPlanOutcome {
            last_output_file,
            ripped_episodes,
        })
    }
}
