use crate::domain::naming::now_timestamp_str;
use crate::domain::ports::post_processor::{PostProcessContext, PostProcessor};
use crate::infrastructure::storage::fs_util::append_file_content;
use anyhow::Result;
use std::path::Path;

/// Appends a structured JSON-Lines audit log entry to `audit_path`.
pub fn append_audit_log_entry(
    audit_path: &Path,
    event_type: &str,
    details: &serde_json::Value,
) -> Result<()> {
    let obj = serde_json::json!({
        "timestamp": now_timestamp_str(),
        "event_type": event_type,
        "details": details
    });
    append_file_content(audit_path, &format!("{}\n", obj))
}

/// Post-processor that appends an audit log entry in JSON-Lines format.
#[derive(Debug, Default, Clone, Copy)]
pub struct AuditLogPostProcessor;

impl PostProcessor for AuditLogPostProcessor {
    fn process(&self, ctx: &PostProcessContext) -> Result<()> {
        if let Some(ref audit_path) = ctx.audit_log_path {
            let details = serde_json::json!({
                "title": ctx.title,
                "year": ctx.year,
                "dvd_path": ctx.dvd_path,
                "output_file": ctx.output_file,
            });
            let _ = append_audit_log_entry(audit_path, "RipCompleted", &details);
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
    fn test_audit_log_post_processor() {
        let processor = AuditLogPostProcessor;
        let ctx = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "Movie",
            PathBuf::from("D:\\"),
        );
        assert!(processor.process(&ctx).is_ok());

        let dir = TestTempDir::new("audit_log");
        let temp = dir.path().join("audit.jsonl");
        let mut ctx2 = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "The Matrix",
            PathBuf::from("D:\\"),
        );
        ctx2.audit_log_path = Some(temp.clone());
        ctx2.year = Some(1999);

        assert!(processor.process(&ctx2).is_ok());
        assert!(temp.exists());
    }
}
