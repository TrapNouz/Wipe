//! Folder sizes for apps whose uninstall entry has no EstimatedSize.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};

use walkdir::WalkDir;

use super::state::AppsState;
use crate::paths;

const WORKERS: usize = 4;

/// Total size of the files under `path`. Does not follow links or junctions.
pub fn dir_size(path: &Path) -> u64 {
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Measure every app that has a folder but no size, calling `report` as each finishes.
pub fn measure_missing(state: &AppsState, mut report: impl FnMut(&str, u64)) {
    let broad = paths::broad_folders();
    let jobs: Vec<(String, PathBuf)> = state
        .all()
        .into_iter()
        .filter(|a| a.size_bytes.is_none())
        .filter_map(|a| a.install_location.map(|loc| (a.id, loc)))
        .filter(|(_, loc)| !paths::is_too_broad(loc, &broad) && loc.is_dir())
        .collect();

    let queue = Mutex::new(jobs);
    let (tx, rx) = mpsc::channel::<(String, u64)>();
    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            let tx = tx.clone();
            let queue = &queue;
            scope.spawn(move || {
                loop {
                    let job = queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
                    let Some((id, path)) = job else { break };
                    let _ = tx.send((id, dir_size(&path)));
                }
            });
        }
        drop(tx);
        for (id, bytes) in rx {
            state.set_size(&id, bytes);
            report(&id, bytes);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_nested_files() {
        let dir = std::env::temp_dir().join(format!("wipe-test-size-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("one"), vec![0u8; 100]).unwrap();
        std::fs::write(dir.join("a/b/two"), vec![0u8; 250]).unwrap();
        assert_eq!(dir_size(&dir), 350);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
