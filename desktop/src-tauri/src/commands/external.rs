//! Opening a link outside of the app.
//!
//! Many a link comes from an untrusted source, an invitation for one, and this command can be
//! called with any text. So what is opened is decided here, by the core's rule
//! (`cal_core::links::may_open`), whatever the window has checked before.

use super::{CommandError, CommandResult};

/// Opens `url` in the program the system has for it: the browser, the mail program, the
/// telephone. The app's own window never goes there.
#[tauri::command]
pub fn open_external_url(url: String) -> CommandResult<()> {
    let url = url.trim();
    if !cal_core::links::may_open(url) {
        return Err(CommandError {
            code: "invalid_input",
            message: "not a link Aperio opens".into(),
        });
    }
    opener::open(url).map_err(|e| CommandError {
        code: "internal",
        message: format!("could not open url: {e}"),
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_core_does_not_open_is_refused() {
        for bad in ["file:///etc/passwd", "javascript:alert(1)", ""] {
            let refused = open_external_url(bad.into()).unwrap_err();
            assert_eq!(refused.code, "invalid_input", "{bad}");
        }
    }
}
