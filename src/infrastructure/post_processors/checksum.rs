use crate::domain::ports::post_processor::{PostProcessContext, PostProcessor};
use crate::infrastructure::storage::hash::Sha256;
use anyhow::Result;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Computes a FIPS 180-4 SHA-256 verification checksum for a media file and writes a `.sha256` sidecar file.
pub fn generate_checksum_file(video_path: &Path) -> Result<PathBuf> {
    let mut file = std::fs::File::open(video_path)?;
    let mut buffer = [0u8; 65536];
    let mut hasher = Sha256::new();
    let mut total_bytes = 0u64;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total_bytes += n as u64;
        hasher.update(&buffer[..n]);
    }
    let hex_str = hasher.finalize_hex();
    let ext = video_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let checksum_path = video_path.with_extension(format!("{}.sha256", ext));
    let filename = video_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let content = format!("{}  {} ({} bytes)\n", hex_str, filename, total_bytes);
    std::fs::write(&checksum_path, content)?;
    println!(
        "[Checksum] Generated SHA-256 integrity checksum sidecar file: {}",
        checksum_path.display()
    );
    Ok(checksum_path)
}

/// Post-processor that calculates SHA-256 digests and saves a `.sha256` sidecar file.
#[derive(Debug, Default, Clone, Copy)]
pub struct ChecksumPostProcessor;

impl PostProcessor for ChecksumPostProcessor {
    fn process(&self, ctx: &PostProcessContext) -> Result<()> {
        if ctx.checksum_enabled
            && let Some(ref out_file) = ctx.output_file
        {
            let _ = generate_checksum_file(out_file);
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
    fn test_checksum_post_processor_and_sha256_sidecar() {
        let processor = ChecksumPostProcessor;
        let mut ctx = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "Movie",
            PathBuf::from("D:\\"),
        );
        ctx.checksum_enabled = false;
        assert!(processor.process(&ctx).is_ok());

        let dir = TestTempDir::new("sha256_sidecar");
        let video = dir.path().join("sample.mp4");
        std::fs::write(&video, b"abc").unwrap();
        let sidecar = generate_checksum_file(&video).unwrap();
        assert!(sidecar.exists());
        let text = std::fs::read_to_string(&sidecar).unwrap();
        assert!(text.starts_with(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  sample.mp4"
        ));
    }
}
