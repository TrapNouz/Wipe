//! Scheduled tasks (an updater that runs every day, a helper started at sign-in),
//! through the Task Scheduler's COM interface. A task's backup is its XML definition,
//! which undo registers again.

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TASK_CREATE, TASK_ENUM_HIDDEN, TASK_LOGON_INTERACTIVE_TOKEN,
    TASK_LOGON_S4U, TASK_LOGON_SERVICE_ACCOUNT, TASK_LOGON_TYPE, TaskScheduler,
};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::core::BSTR;

#[derive(Debug, Clone)]
pub struct Task {
    /// `\Vendor\Updater`.
    pub path: String,
    pub xml: String,
}

impl Task {
    /// The programs the task starts, with their arguments.
    pub fn commands(&self) -> Vec<String> {
        commands(&self.xml)
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }
}

/// `<Command>` and `<Arguments>` of every `<Exec>` action, unescaped.
pub fn commands(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tag in ["Command", "Arguments", "WorkingDirectory"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut rest = xml;
        while let Some(start) = rest.find(&open) {
            let after = &rest[start + open.len()..];
            let Some(end) = after.find(&close) else { break };
            out.push(unescape(&after[..end]));
            rest = &after[end..];
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Run `f` with a connected Task Scheduler, on a thread of its own with COM started.
fn with_scheduler<T: Send>(
    f: impl FnOnce(&ITaskService) -> Result<T, String> + Send,
) -> Result<T, String> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                // SAFETY: COM is started and stopped on this thread only; every COM
                // object is dropped before CoUninitialize.
                unsafe {
                    let com = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let result = (|| {
                        let service: ITaskService =
                            CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).map_err(
                                |e| format!("Could not open Task Scheduler: {}", e.message()),
                            )?;
                        let none = VARIANT::default();
                        service.Connect(&none, &none, &none, &none).map_err(|e| {
                            format!("Could not open Task Scheduler: {}", e.message())
                        })?;
                        f(&service)
                    })();
                    if com.is_ok() {
                        CoUninitialize();
                    }
                    result
                }
            })
            .join()
            .unwrap_or_else(|_| Err("Task Scheduler stopped unexpectedly".into()))
    })
}

fn index(i: i32) -> VARIANT {
    let mut v = VARIANT::default();
    // SAFETY: writing the type tag and the matching union member of a zeroed VARIANT.
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = i;
    }
    v
}

/// `\Vendor\Updater` -> (`\Vendor`, `Updater`).
fn split(path: &str) -> (String, String) {
    match path.rsplit_once('\\') {
        Some((parent, name)) => (
            if parent.is_empty() {
                "\\".into()
            } else {
                parent.to_string()
            },
            name.to_string(),
        ),
        None => ("\\".into(), path.to_string()),
    }
}

fn folder(service: &ITaskService, path: &str) -> Result<ITaskFolder, String> {
    // SAFETY: a connected service and a valid BSTR.
    unsafe { service.GetFolder(&BSTR::from(path)) }
        .map_err(|e| format!("Could not open the task folder {path}: {}", e.message()))
}

fn collect(folder: &ITaskFolder, out: &mut Vec<Task>, depth: usize) {
    if depth > 32 {
        return;
    }
    // SAFETY: plain COM calls on live objects; indexes are 1-based.
    unsafe {
        if let Ok(tasks) = folder.GetTasks(TASK_ENUM_HIDDEN.0) {
            for i in 1..=tasks.Count().unwrap_or(0) {
                if let Ok(task) = tasks.get_Item(&index(i))
                    && let (Ok(path), Ok(xml)) = (task.Path(), task.Xml())
                {
                    out.push(Task {
                        path: path.display().to_string(),
                        xml: xml.display().to_string(),
                    });
                }
            }
        }
        if let Ok(folders) = folder.GetFolders(0) {
            for i in 1..=folders.Count().unwrap_or(0) {
                if let Ok(child) = folders.get_Item(&index(i)) {
                    collect(&child, out, depth + 1);
                }
            }
        }
    }
}

/// Every task this account can see (all of them when Wipe runs as administrator).
pub fn all() -> Vec<Task> {
    with_scheduler(|service| {
        let mut out = Vec::new();
        collect(&folder(service, "\\")?, &mut out, 0);
        Ok(out)
    })
    .unwrap_or_default()
}

pub fn get(path: &str) -> Option<Task> {
    let path = path.to_string();
    with_scheduler(move |service| {
        // SAFETY: plain COM calls on live objects.
        let xml = unsafe { folder(service, "\\")?.GetTask(&BSTR::from(path.as_str())) }
            .and_then(|t| unsafe { t.Xml() })
            .map_err(|e| e.message())?;
        Ok(Task {
            path,
            xml: xml.display().to_string(),
        })
    })
    .ok()
}

pub fn exists(path: &str) -> bool {
    get(path).is_some()
}

pub fn delete(path: &str) -> Result<(), String> {
    let (parent, name) = split(path);
    with_scheduler(move |service| {
        // SAFETY: plain COM calls on live objects.
        unsafe { folder(service, &parent)?.DeleteTask(&BSTR::from(name.as_str()), 0) }
            .map_err(|e| format!("Could not delete the task {path}: {}", e.message()))
    })
}

/// How the task signs in, from its `<Principal>`: system accounts run as a service
/// account, everything else as the signed-in user. A task saved with a password cannot
/// get it back, so it runs only while the user is signed in.
fn logon_type(xml: &str) -> TASK_LOGON_TYPE {
    let field = |tag: &str| {
        let open = format!("<{tag}>");
        let start = xml.find(&open)? + open.len();
        Some(xml[start..].split('<').next()?.trim().to_string())
    };
    let system_user = field("UserId").is_some_and(|u| {
        [
            "S-1-5-18",
            "S-1-5-19",
            "S-1-5-20",
            "SYSTEM",
            "LOCAL SERVICE",
            "NETWORK SERVICE",
        ]
        .iter()
        .any(|s| u.eq_ignore_ascii_case(s))
    });
    match field("LogonType").as_deref() {
        _ if system_user => TASK_LOGON_SERVICE_ACCOUNT,
        Some("S4U") => TASK_LOGON_S4U,
        Some("ServiceAccount") => TASK_LOGON_SERVICE_ACCOUNT,
        _ => TASK_LOGON_INTERACTIVE_TOKEN,
    }
}

/// Register a task from its XML again.
pub fn register(path: &str, xml: &str) -> Result<(), String> {
    let logon = logon_type(xml);
    with_scheduler(move |service| {
        let none = VARIANT::default();
        // SAFETY: plain COM calls on live objects.
        unsafe {
            folder(service, "\\")?.RegisterTask(
                &BSTR::from(path),
                &BSTR::from(xml),
                TASK_CREATE.0,
                &none,
                &none,
                logon,
                &none,
            )
        }
        .map(|_| ())
        .map_err(|e| format!("Could not restore the task {path}: {}", e.message()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_commands_from_task_xml() {
        let xml = r#"<Actions><Exec><Command>"C:\Program Files\Acme\update.exe"</Command><Arguments>/check &amp; /quiet</Arguments></Exec></Actions>"#;
        assert_eq!(
            commands(xml),
            vec![
                r#""C:\Program Files\Acme\update.exe""#.to_string(),
                "/check & /quiet".to_string()
            ]
        );
        assert_eq!(split(r"\A\B"), (r"\A".into(), "B".into()));
        assert_eq!(split(r"\B"), (r"\".into(), "B".into()));
    }

    #[test]
    #[ignore = "creates a scheduled task for this account; run with --ignored"]
    fn backs_up_deletes_and_restores_a_task() {
        let path = format!(r"\WipeTestUpdater{}", std::process::id());
        let exe = r"C:\WipeTestMissing\update.exe";
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><TimeTrigger><StartBoundary>2030-01-01T00:00:00</StartBoundary></TimeTrigger></Triggers>
  <Settings><Enabled>false</Enabled></Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command></Exec></Actions>
</Task>"#
        );
        register(&path, &xml).unwrap();
        let task = all().into_iter().find(|t| t.path == path).expect("listed");
        assert!(task.commands().iter().any(|c| c == exe));

        let saved = get(&path).unwrap().xml;
        delete(&path).unwrap();
        assert!(!exists(&path));
        register(&path, &saved).unwrap();
        assert!(exists(&path));

        delete(&path).unwrap();
        assert!(!exists(&path));
    }
}
