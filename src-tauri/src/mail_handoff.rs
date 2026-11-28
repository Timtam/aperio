//! Handing a new mail to the user's own mail program
//! (DESIGN-invitation-file.md, E2): recipients, subject and one attachment,
//! in the program's compose window, where the user writes the text and sends
//! it.
//!
//! Windows has one door every common mail program answers: Simple MAPI's
//! `MAPISendMailW`, through the system's `MAPI32.DLL`, which forwards to the
//! default mail program (Outlook, eM Client, Thunderbird). It is looked up
//! when needed rather than linked: a system without a mail program, or
//! without the wide entry point, then simply has no door, and the caller
//! saves the file instead. Elsewhere there is no door yet (macOS is to be
//! measured on a Mac).

use std::path::Path;

/// One recipient: the name to show, if any, and the mail address.
pub struct Recipient<'a> {
    pub name: Option<&'a str>,
    pub address: &'a str,
}

/// What the mail program did with the mail.
#[derive(Debug, PartialEq, Eq)]
pub enum Handoff {
    /// It took the mail; the compose window is the user's now.
    Taken,
    /// The user closed the compose window without sending.
    Abandoned,
    /// No mail program took it; the reason, for the log.
    Unavailable(String),
}

/// Open a new mail with `subject`, `recipients` and the file at `attachment`
/// (shown as `file_name`) in the default mail program. Blocks until the mail
/// program answers, which for some programs is when the compose window
/// closes: call it off the async runtime.
#[cfg(windows)]
pub fn hand_to_mail_program(
    subject: &str,
    recipients: &[Recipient<'_>],
    attachment: &Path,
    file_name: &str,
) -> Handoff {
    use windows::core::{s, w, PWSTR};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Mapi::{
        MapiFileDescW, MapiMessageW, MapiRecipDescW, MAPI_DIALOG, MAPI_LOGON_UI, MAPI_TO,
        MAPI_USER_ABORT, SUCCESS_SUCCESS,
    };

    type SendMailW = unsafe extern "system" fn(usize, usize, *const MapiMessageW, u32, u32) -> u32;

    /// A NUL-terminated UTF-16 copy, kept alive for the call.
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let Some(path) = attachment.to_str() else {
        return Handoff::Unavailable("the attachment's path is not Unicode".into());
    };
    // SAFETY: every pointer handed to MAPISendMailW points into a buffer
    // below that outlives the call; the function only reads them.
    unsafe {
        let module = match LoadLibraryW(w!("MAPI32.DLL")) {
            Ok(module) => module,
            Err(err) => return Handoff::Unavailable(format!("MAPI32.DLL: {err}")),
        };
        let Some(entry) = GetProcAddress(module, s!("MAPISendMailW")) else {
            return Handoff::Unavailable("MAPI32.DLL has no MAPISendMailW".into());
        };
        let send: SendMailW = std::mem::transmute(entry);

        let mut subject_w = wide(subject);
        let mut names: Vec<Vec<u16>> = recipients
            .iter()
            .map(|r| wide(r.name.filter(|n| !n.trim().is_empty()).unwrap_or(r.address)))
            .collect();
        let mut addresses: Vec<Vec<u16>> = recipients
            .iter()
            .map(|r| wide(&format!("SMTP:{}", r.address)))
            .collect();
        let mut recips: Vec<MapiRecipDescW> = names
            .iter_mut()
            .zip(addresses.iter_mut())
            .map(|(name, address)| MapiRecipDescW {
                ulRecipClass: MAPI_TO,
                lpszName: PWSTR(name.as_mut_ptr()),
                lpszAddress: PWSTR(address.as_mut_ptr()),
                ..Default::default()
            })
            .collect();
        let mut path_w = wide(path);
        let mut file_name_w = wide(file_name);
        let mut file = MapiFileDescW {
            // Not placed in the text: an attachment of its own.
            nPosition: u32::MAX,
            lpszPathName: PWSTR(path_w.as_mut_ptr()),
            lpszFileName: PWSTR(file_name_w.as_mut_ptr()),
            ..Default::default()
        };
        let message = MapiMessageW {
            lpszSubject: PWSTR(subject_w.as_mut_ptr()),
            nRecipCount: recips.len() as u32,
            lpRecips: recips.as_mut_ptr(),
            nFileCount: 1,
            lpFiles: &mut file,
            ..Default::default()
        };
        // Some mail programs expect the caller's thread in a single-threaded
        // apartment, as a window's thread is.
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let code = send(0, 0, &message, MAPI_DIALOG | MAPI_LOGON_UI, 0);
        if com {
            CoUninitialize();
        }
        match code {
            SUCCESS_SUCCESS => Handoff::Taken,
            MAPI_USER_ABORT => Handoff::Abandoned,
            other => Handoff::Unavailable(format!("MAPISendMailW answered {other}")),
        }
    }
}

#[cfg(not(windows))]
pub fn hand_to_mail_program(
    _subject: &str,
    _recipients: &[Recipient<'_>],
    _attachment: &Path,
    _file_name: &str,
) -> Handoff {
    Handoff::Unavailable("no mail hand-off on this platform yet".into())
}
