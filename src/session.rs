/// Session discovery: find and describe annotation sessions on disk.

use std::fs;
use std::path::{Path, PathBuf};

use crate::csv_io::load_session;

/// Find all session directories (containing CVA_HTA_report.csv) under a root.
pub fn find_sessions(root: &Path) -> Vec<PathBuf> {
    let mut sessions = Vec::new();
    find_sessions_recursive(root, &mut sessions);
    sessions.sort();
    sessions
}

fn find_sessions_recursive(dir: &Path, sessions: &mut Vec<PathBuf>) {
    if crate::csv_io::has_report_csv(dir) {
        sessions.push(dir.to_path_buf());
        return; // Don't recurse into session directories
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            find_sessions_recursive(&entry.path(), sessions);
        }
    }
}

/// Parse session info from a session directory path relative to root.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionInfo {
    pub path: PathBuf,
    pub source: String,
    pub subject: String,
    pub camera: String,
    pub position: String,
    pub total: usize,
    pub checked: usize,
    pub status: String,
}

impl SessionInfo {
    pub fn from_path(session_dir: &Path, root: &Path) -> Self {
        let rel = session_dir
            .strip_prefix(root)
            .unwrap_or(session_dir);
        let parts: Vec<&str> = rel
            .components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect();

        // Expected structure: source/subject/camera/position
        // or: subject/camera/position (no source)
        let (source, subject, camera, position) = match parts.len() {
            4.. => (
                parts[0].to_string(),
                parts[1].to_string(),
                parts[2].to_string(),
                parts[3].to_string(),
            ),
            3 => (
                String::new(),
                parts[0].to_string(),
                parts[1].to_string(),
                parts[2].to_string(),
            ),
            2 => (
                String::new(),
                parts[0].to_string(),
                String::new(),
                parts[1].to_string(),
            ),
            1 => (
                String::new(),
                parts[0].to_string(),
                String::new(),
                String::new(),
            ),
            _ => (String::new(), String::new(), String::new(), String::new()),
        };

        // Count frames and checked status
        let (total, checked) = match load_session(session_dir) {
            Ok(anns) => {
                let t = anns.len();
                let c = anns.iter().filter(|a| a.status.is_checked()).count();
                (t, c)
            }
            Err(_) => (0, 0),
        };

        let status = if total == 0 {
            "--".to_string()
        } else if checked == total {
            "done".to_string()
        } else if checked > 0 {
            "partial".to_string()
        } else {
            "--".to_string()
        };

        SessionInfo {
            path: session_dir.to_path_buf(),
            source,
            subject,
            camera,
            position,
            total,
            checked,
            status,
        }
    }

    pub fn progress_pct(&self) -> u32 {
        if self.total == 0 {
            0
        } else {
            (self.checked as f64 / self.total as f64 * 100.0) as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn create_test_csv(dir: &Path, content: &str) {
        fs::write(dir.join("CVA_HTA_report.csv"), content).unwrap();
    }

    #[test]
    fn test_find_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let s1 = dir.path().join("subj1").join("cam1").join("sit");
        let s2 = dir.path().join("subj1").join("cam1").join("stand");
        fs::create_dir_all(&s1).unwrap();
        fs::create_dir_all(&s2).unwrap();

        // Only s1 has a CSV
        create_test_csv(
            &s1,
            "Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,\u{0394}CVA,\u{0394}HTA,Status\n",
        );

        let sessions = find_sessions(dir.path());
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0], s1);
    }
}
