use crate::domain::ports::post_processor::{PostProcessContext, PostProcessor};
use crate::infrastructure::system::process::configure_silent_command;
use anyhow::Result;
use std::path::Path;

/// Executes an external post-processing script hook upon rip completion with media env vars.
pub fn run_post_processing_hook(
    script_path: &str,
    output_path: &Path,
    title: &str,
    media_type: &str,
    year: Option<u32>,
) -> Result<()> {
    if script_path.trim().is_empty() {
        return Ok(());
    }

    println!(
        "[Post-Script Hook] Invoking external script '{}'...",
        script_path
    );

    let year_str = year.map(|y| y.to_string()).unwrap_or_default();
    let mut cmd = std::process::Command::new(script_path);
    configure_silent_command(&mut cmd);
    cmd.env("DVD_OUTPUT_PATH", output_path.to_string_lossy().to_string())
        .env("DVD_TITLE", title)
        .env("DVD_MEDIA_TYPE", media_type)
        .env("DVD_YEAR", year_str);

    let status = cmd.status()?;
    if status.success() {
        println!("[Post-Script Hook] Script completed successfully.");
    } else {
        println!(
            "[Post-Script Hook] Script exited with code: {:?}",
            status.code()
        );
    }

    Ok(())
}

/// Post-processor that executes a user-specified post-processing shell script.
#[derive(Debug, Default, Clone, Copy)]
pub struct ScriptHookPostProcessor;

impl PostProcessor for ScriptHookPostProcessor {
    fn process(&self, ctx: &PostProcessContext) -> Result<()> {
        if let (Some(script), Some(out_file)) =
            (ctx.post_script.as_deref(), ctx.output_file.as_ref())
        {
            let _ = run_post_processing_hook(
                script,
                out_file,
                &ctx.title,
                &ctx.media_type,
                ctx.year,
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_script_hook_post_processor() {
        let processor = ScriptHookPostProcessor;
        let ctx = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "Movie",
            PathBuf::from("D:\\"),
        );
        assert!(processor.process(&ctx).is_ok());

        assert!(
            run_post_processing_hook("", Path::new("dummy.mp4"), "Title", "Movie", Some(2026))
                .is_ok()
        );

        let mut ctx2 = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "Movie",
            PathBuf::from("D:\\"),
        );
        ctx2.post_script = Some("echo Done".to_string());
        ctx2.year = Some(2020);
        assert!(processor.process(&ctx2).is_ok());
    }
}
