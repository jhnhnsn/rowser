//! Notifier port and the `DesktopNotifier` adapter.

use std::sync::{Arc, Mutex};

use url::Url;

use crate::config::Target;

/// What a notice is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    /// An Open request for this URL.
    Url(Url),
    /// A `rowser forward` request for these Callback ports.
    Forward(Vec<u16>),
    /// A change of a Link's state. Never a request: it is sent with
    /// `Notifier::notify`, never confirmed, and never pending.
    Link(LinkEvent),
}

impl Subject {
    /// True for a request (an Open request or a `rowser forward` request),
    /// which can wait for a confirmation; false for a Link notice.
    pub fn is_request(&self) -> bool {
        !matches!(self, Subject::Link(_))
    }
}

/// What a Link notice is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkEvent {
    /// The Link to the host cannot log in with `BatchMode`.
    NeedsLogin,
    /// The Outpost on the host has another major version: `outpost` is its
    /// rowser version, if it gave one. `after_update`: the automatic update
    /// ran, but rowser at `remote_path` still has that version.
    /// `outpost_newer`: the Outpost has a newer major version than this
    /// build, so only an update of the local rowser ends the mismatch.
    VersionMismatch {
        outpost: Option<String>,
        after_update: bool,
        outpost_newer: bool,
    },
    /// The Daemon updated rowser on the host to `version`.
    Updated { version: String },
}

impl LinkEvent {
    fn title(&self) -> &'static str {
        match self {
            LinkEvent::NeedsLogin => "Needs login",
            LinkEvent::VersionMismatch { .. } => "Version mismatch",
            LinkEvent::Updated { .. } => "Updated",
        }
    }
}

/// What the Daemon tells the user about an Open request or a `rowser
/// forward` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub subject: Subject,
    /// The Host alias of the Link the request came on.
    pub host: String,
    /// The Target an Open request opens in; `None` for a `rowser forward`
    /// request. The body names it when it is not `system`.
    pub target: Option<Target>,
    /// Problems with the request that did not stop it, such as a busy
    /// Callback port.
    pub warnings: Vec<String>,
}

impl Notice {
    pub fn summary(&self) -> String {
        match &self.subject {
            Subject::Url(_) => "rowser: opened a URL".into(),
            Subject::Forward(_) => "rowser: forwarded a port".into(),
            Subject::Link(e) => format!("rowser: {}", e.title().to_lowercase()),
        }
    }

    /// The question of a confirmation, without the "rowser: " prefix. A
    /// Link notice is never a confirmation: it gives its title.
    pub fn question(&self) -> &'static str {
        match &self.subject {
            Subject::Url(_) => "Open this URL?",
            Subject::Forward(_) => "Forward this port?",
            Subject::Link(e) => e.title(),
        }
    }

    /// The notification body. Host names and the URL have control characters
    /// removed and markup escaped, so a forged URL cannot move or hide text.
    pub fn body(&self) -> String {
        self.body_with(true)
    }

    /// The body without markup escapes, for a dialog that shows plain text.
    /// Control characters are still removed.
    pub fn plain_body(&self) -> String {
        self.body_with(false)
    }

    fn body_with(&self, escape: bool) -> String {
        let host = clean(&self.host, escape);
        let what = match &self.subject {
            Subject::Url(url) => clean(url.as_str(), escape),
            Subject::Forward(ports) => {
                let ports: Vec<String> = ports.iter().map(u16::to_string).collect();
                format!("forward local port {}", ports.join(", "))
            }
            Subject::Link(LinkEvent::NeedsLogin) => {
                format!("cannot log in; run \"rowser host connect {host}\"")
            }
            Subject::Link(LinkEvent::VersionMismatch {
                outpost,
                after_update,
                outpost_newer,
            }) => {
                // After an update, rowser at `remote_path` is not the one the
                // install wrote: `host add` saves the new path. A newer
                // Outpost must not get this older rowser installed over it.
                let fix = if *outpost_newer {
                    "update rowser on this machine".to_string()
                } else if *after_update {
                    format!("the update did not replace it; run \"rowser host add {host}\"")
                } else {
                    format!("run \"rowser remote install {host}\"")
                };
                format!(
                    "rowser {} there, {} here; {fix}",
                    clean(outpost.as_deref().unwrap_or("of another version"), escape),
                    env!("CARGO_PKG_VERSION")
                )
            }
            // The spec's text names the host, so no "From <host>: ".
            Subject::Link(LinkEvent::Updated { version }) => {
                return format!("updated rowser on {host} to {}", clean(version, escape));
            }
        };
        let mut body = format!("From {host}: {what}");
        if let Some(target) = self.target.as_ref().filter(|t| **t != Target::System) {
            body.push_str("\nOpens in: ");
            body.push_str(&clean(&target.to_string(), escape));
        }
        for w in &self.warnings {
            body.push_str("\nWarning: ");
            body.push_str(&clean(w, escape));
        }
        body
    }
}

/// Removes control characters and, when `escape` is set, escapes
/// notification markup.
fn clean(text: &str, escape: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in crate::protocol::printable(text).chars() {
        match c {
            '&' if escape => out.push_str("&amp;"),
            '<' if escape => out.push_str("&lt;"),
            '>' if escape => out.push_str("&gt;"),
            '"' if escape => out.push_str("&quot;"),
            '\'' if escape => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Lets the Daemon close a confirmation that the terminal answered first
/// (`rowser approve` or `rowser deny`). The Notifier registers how to close
/// its notification or dialog with `on_dismiss`.
#[derive(Clone, Default)]
pub struct Dismiss(Arc<Mutex<DismissState>>);

#[derive(Default)]
struct DismissState {
    done: bool,
    close: Option<Box<dyn FnOnce() + Send>>,
}

impl Dismiss {
    /// Runs `close` when the Daemon dismisses the confirmation, or now when
    /// it did already.
    pub fn on_dismiss(&self, close: impl FnOnce() + Send + 'static) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.done {
            drop(s);
            close();
        } else {
            s.close = Some(Box::new(close));
        }
    }

    /// True after the Daemon dismissed the confirmation.
    pub fn is_dismissed(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).done
    }

    /// Closes the confirmation; its later answer is ignored.
    pub(crate) fn dismiss(&self) {
        let close = {
            let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
            s.done = true;
            s.close.take()
        };
        if let Some(close) = close {
            close();
        }
    }
}

/// Shows notices to the user.
pub trait Notifier: Send + Sync + 'static {
    fn notify(&self, notice: Notice);

    /// Asks the user to approve `notice.subject`. Blocks until the user
    /// answers; `true` means "Open". The Daemon applies its own timeout and
    /// ignores a late answer. When the terminal answers first, the Daemon
    /// calls `dismiss`, and the Notifier closes its notification or dialog
    /// where the platform allows.
    fn confirm(&self, notice: Notice, dismiss: &Dismiss) -> bool;
}

/// Seconds the confirmation notification or dialog stays up.
const CONFIRM_SECS: u64 = super::confirm::CONFIRM_TIMEOUT.as_secs();

/// Desktop notifications: notify-rust off macOS; osascript notices and dialog on macOS.
#[derive(Debug, Clone, Default)]
pub struct DesktopNotifier;

impl Notifier for DesktopNotifier {
    fn notify(&self, notice: Notice) {
        if let Err(e) = notify_desktop(&notice) {
            tracing::warn!("desktop notification failed: {e}");
        }
    }

    fn confirm(&self, notice: Notice, dismiss: &Dismiss) -> bool {
        match confirm_desktop(&notice, dismiss) {
            Ok(answer) => answer,
            Err(e) => {
                tracing::warn!("confirmation failed, request refused: {e}");
                false
            }
        }
    }
}

/// Linux: a notification through notify-rust. Notification servers render
/// body markup, so the body is escaped.
#[cfg(not(target_os = "macos"))]
fn notify_desktop(notice: &Notice) -> Result<(), String> {
    notify_rust::Notification::new()
        .summary(&notice.summary())
        .body(&notice.body())
        .show()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The AppleScript for a macOS notification. The title and body go in as
/// arguments (`item 1` and `item 2 of argv`), never into the script source.
const MACOS_NOTIFY_SCRIPT: &str = "on run argv\n\
     display notification (item 2 of argv) with title (item 1 of argv)\n\
     end run";

/// The `osascript` arguments for a macOS notification: plain text, since
/// macOS shows notification text as it is (no markup).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn macos_notify_args(notice: &Notice) -> Vec<String> {
    vec![
        "-e".into(),
        MACOS_NOTIFY_SCRIPT.into(),
        notice.summary(),
        notice.plain_body(),
    ]
}

/// macOS: notify-rust's notifications do not show on current macOS (seen on
/// macOS 26 from both a LaunchAgent and a terminal), while
/// `display notification` does, so use `osascript` as the dialog does.
#[cfg(target_os = "macos")]
fn notify_desktop(notice: &Notice) -> Result<(), String> {
    let out = std::process::Command::new("osascript")
        .args(macos_notify_args(notice))
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// The actions of the Linux confirmation, in order. A click on the
/// notification sends "default", or, on a server that drops "default", the
/// first action left, "deny", so both deny. Only "open" approves. Some
/// servers (DankMaterialShell) draw "default" as a button too, so its label
/// differs from the others: no two buttons read the same.
#[cfg(any(not(target_os = "macos"), test))]
fn linux_confirm_actions() -> [(&'static str, &'static str); 3] {
    [("default", "Dismiss"), ("deny", "Deny"), ("open", "Open")]
}

/// Linux: a notification with the actions of `linux_confirm_actions`. Only
/// "Open" approves; a click on the notification denies.
#[cfg(not(target_os = "macos"))]
fn confirm_desktop(notice: &Notice, dismiss: &Dismiss) -> Result<bool, String> {
    let mut notification = notify_rust::Notification::new();
    notification
        .summary(&format!("rowser: {}", notice.question().to_lowercase()))
        .body(&notice.body());
    for (id, label) in linux_confirm_actions() {
        notification.action(id, label);
    }
    let handle = notification
        .timeout(notify_rust::Timeout::Milliseconds(
            (CONFIRM_SECS * 1000) as u32,
        ))
        .show()
        .map_err(|e| e.to_string())?;
    // The handle waits below, so close the notification by its id: a
    // replacement with the same id, closed at once. The close also ends the
    // wait.
    let id = handle.id();
    dismiss.on_dismiss(move || {
        match notify_rust::Notification::new()
            .id(id)
            .summary("rowser")
            .show()
        {
            Ok(h) => h.close(),
            Err(e) => tracing::warn!("could not close the confirmation: {e}"),
        }
    });
    // Only the "Open" button approves. A click on the notification (the
    // "default" action, or, on a server that drops "default", the first
    // action left, "deny"), a close, a timeout or "Deny" all deny.
    let mut approved = false;
    handle.wait_for_action(|action| approved = action == "open");
    Ok(approved && !dismiss.is_dismissed())
}

/// macOS: notify-rust has no notification actions here, so ask with a dialog.
/// The text goes in as an argument, never into the script source.
#[cfg(target_os = "macos")]
fn confirm_desktop(notice: &Notice, dismiss: &Dismiss) -> Result<bool, String> {
    let script = format!(
        "on run argv\n\
         set r to display dialog (item 1 of argv) with title \"rowser\" \
         buttons {{\"Deny\", \"Open\"}} default button \"Deny\" giving up after {CONFIRM_SECS}\n\
         if gave up of r then return \"deny\"\n\
         return button returned of r\n\
         end run"
    );
    use std::io::Read;
    use std::sync::{Arc, Mutex};
    let mut child = std::process::Command::new("osascript")
        .arg("-e")
        .arg(script)
        .arg(format!("{}\n\n{}", notice.question(), notice.plain_body()))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdout = child.stdout.take().ok_or("no osascript stdout")?;
    // The child is reaped only under this lock, so the dismiss below never
    // signals a pid that the OS already gave to another process.
    let child = Arc::new(Mutex::new(child));
    // A terminal answer ends osascript, which closes its dialog.
    dismiss.on_dismiss({
        let child = child.clone();
        move || {
            let mut c = child.lock().unwrap_or_else(|e| e.into_inner());
            if let Ok(None) = c.try_wait() {
                // SAFETY: kill has no memory preconditions; the pid is our
                // child, not reaped while we hold the lock.
                unsafe { libc::kill(c.id() as libc::pid_t, libc::SIGTERM) };
            }
        }
    });
    let mut text = String::new();
    let _ = stdout.read_to_string(&mut text);
    let status = child
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .wait()
        .map_err(|e| e.to_string())?;
    Ok(!dismiss.is_dismissed() && status.success() && text.trim() == "Open")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_confirmation_click_and_first_action_deny() {
        let ids: Vec<&str> = linux_confirm_actions().iter().map(|(id, _)| *id).collect();
        assert!(ids.contains(&"default"), "no default action: {ids:?}");
        assert_eq!(ids.first(), Some(&"default"));
        let deny = ids.iter().position(|a| *a == "deny").unwrap();
        let open = ids.iter().position(|a| *a == "open").unwrap();
        assert!(deny < open, "deny must come before open: {ids:?}");
    }

    #[test]
    fn linux_confirmation_buttons_have_distinct_labels() {
        let labels: Vec<&str> = linux_confirm_actions().iter().map(|(_, l)| *l).collect();
        let mut unique = labels.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), labels.len(), "a label repeats: {labels:?}");
    }

    #[test]
    fn macos_notification_text_is_plain_and_passed_as_arguments() {
        let notice = Notice {
            subject: Subject::Url(Url::parse("https://example.com/?a=1&b=2").unwrap()),
            host: "g14".into(),
            target: None,
            warnings: vec![],
        };
        let args = macos_notify_args(&notice);
        assert_eq!(args[0], "-e");
        assert!(
            !args[1].contains("example.com"),
            "text must not be in the script"
        );
        assert_eq!(args[2], "rowser: opened a URL");
        assert_eq!(args[3], "From g14: https://example.com/?a=1&b=2");
    }
}
