//! The audit log: one JSON line per deletion, refusal and restore, in
//! `%APPDATA%\Wipe\logs\audit-YYYYMM.log`. It cannot be turned off.

use std::io::Write;

use serde::Serialize;

use crate::{appdata, time};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    time: i64,
    session: &'a str,
    action: &'a str,
    target: &'a str,
    ok: bool,
    detail: Option<&'a str>,
}

/// Append a line. Returns an error if the log cannot be written; callers that are about
/// to delete something must stop in that case.
pub fn audit(
    session: &str,
    action: &str,
    target: &str,
    result: Result<(), &str>,
) -> Result<(), String> {
    let now = time::now();
    let line = Line {
        time: now,
        session,
        action,
        target,
        ok: result.is_ok(),
        detail: result.err(),
    };
    let mut json = serde_json::to_string(&line).map_err(|e| e.to_string())?;
    json.push('\n');
    let dir = appdata::logs();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not write the audit log: {e}"))?;
    let file = dir.join(format!("audit-{}.log", &time::stamp(now)[..6]));
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut f| f.write_all(json.as_bytes()))
        .map_err(|e| format!("Could not write the audit log: {e}"))
}
