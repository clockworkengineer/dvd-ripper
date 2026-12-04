use crate::domain::ports::post_processor::{PostProcessContext, PostProcessor};
use anyhow::Result;
use std::path::Path;

/// Saves poster artwork bytes to `cover.jpg` and `folder.jpg` in the parent directory of `output_file`.
pub fn save_cover_artworks(output_file: &Path, poster_bytes: &[u8]) -> Result<()> {
    if poster_bytes.is_empty() {
        return Ok(());
    }
    if let Some(parent) = output_file.parent() {
        std::fs::create_dir_all(parent)?;
        for name in ["cover.jpg", "folder.jpg"] {
            let dest = parent.join(name);
            use std::io::Write;
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dest)
            {
                Ok(mut f) => {
                    f.write_all(poster_bytes)?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(())
}

/// Post-processor that saves movie/series cover poster artworks next to the target video file.
#[derive(Debug, Default, Clone, Copy)]
pub struct ArtworkPostProcessor;

impl PostProcessor for ArtworkPostProcessor {
    fn process(&self, ctx: &PostProcessContext) -> Result<()> {
        if let (Some(bytes), Some(out_file)) = (ctx.poster_bytes.as_ref(), ctx.output_file.as_ref())
        {
            save_cover_artworks(out_file, bytes)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::TestTempDir;
    use std::path::PathBuf;

    #[test]
    fn test_artwork_post_processor_and_save() {
        let processor = ArtworkPostProcessor;
        let ctx = PostProcessContext::new(None, "Movie", PathBuf::from("D:\\"));
        assert!(processor.process(&ctx).is_ok());

        let dir = TestTempDir::new("cover_art");
        let video = dir.path().join("movie.mp4");
        save_cover_artworks(&video, b"JPEG_DATA").unwrap();
        assert!(dir.path().join("cover.jpg").exists());
        assert!(dir.path().join("folder.jpg").exists());
    }
}
