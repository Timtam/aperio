//! Sending an invitation as a file from the user's own mail program
//! (DESIGN-invitation-file.md, stage 4): the host builds and writes the files,
//! each is handed to the default mail program here. Where none takes it, the
//! file is saved in the downloads folder, and the answer says where.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use aperio_host::{Host, InvitationFile, InvitationToSend};
use host_core::invitation_mail::{MailOccurrence, MailRecipient};
use serde::Serialize;
use tauri::State;

use super::{CommandError, CommandResult};
use crate::mail_handoff::{hand_to_mail_program, Handoff, Recipient};

/// What became of the invitation.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InvitationSent {
    /// The mail program opened the new mail.
    Handed,
    /// The user closed the new mail without sending it.
    Abandoned,
    /// No mail program took it: the file is saved at `path`.
    Saved { path: String },
}

/// One mail of a send, and what became of it.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SentMail {
    pub recipients: Vec<MailRecipient>,
    /// The occurrences it was limited to; empty for the whole appointment.
    pub occurrences: Vec<MailOccurrence>,
    /// Whether it was a cancellation: an update also cancels what it cut
    /// off to its own guests.
    pub cancel: bool,
    /// The changed occurrences its series left out: its guests were taken
    /// off them.
    pub left_out: Vec<MailOccurrence>,
    pub sent: InvitationSent,
}

/// Hand the files of `mail` to the mail program, one after the other, with the
/// answers going to `reply_to`. The host says who gets which
/// (`write_invitation_files`). `subject` is the window's, as it speaks the
/// user's language.
#[tauri::command]
pub async fn send_invitation_mail(
    host: State<'_, Arc<Host>>,
    mail: InvitationToSend,
    reply_to: String,
    subject: String,
) -> CommandResult<Vec<SentMail>> {
    let root = std::env::temp_dir().join("Aperio");
    let files = host
        .write_invitations(mail, &reply_to, &root.to_string_lossy())
        .await?;
    let mut sent = Vec::with_capacity(files.len());
    for file in files {
        let outcome = hand_one(&subject, &file).await?;
        sent.push(SentMail {
            recipients: file.recipients,
            occurrences: file.occurrences,
            cancel: file.cancel,
            left_out: file.left_out,
            sent: outcome,
        });
    }
    Ok(sent)
}

/// Hand one file to the mail program; where none takes it, save it.
async fn hand_one(subject: &str, mail: &InvitationFile) -> CommandResult<InvitationSent> {
    let file = PathBuf::from(&mail.path);
    let handoff = {
        let subject = subject.to_string();
        let file = file.clone();
        let file_name = mail.file_name.clone();
        let recipients: Vec<(Option<String>, String)> = mail
            .recipients
            .iter()
            .map(|r| (r.name.clone(), r.address.clone()))
            .collect();
        tokio::task::spawn_blocking(move || {
            let recipients: Vec<Recipient<'_>> = recipients
                .iter()
                .map(|(name, address)| Recipient {
                    name: name.as_deref(),
                    address,
                })
                .collect();
            hand_to_mail_program(&subject, &recipients, &file, &file_name)
        })
        .await
        .unwrap_or_else(|err| Handoff::Unavailable(format!("the hand-off panicked: {err}")))
    };
    match handoff {
        Handoff::Taken => Ok(InvitationSent::Handed),
        Handoff::Abandoned => Ok(InvitationSent::Abandoned),
        Handoff::Unavailable(why) => {
            tracing::info!(
                target: "aperio::invitations",
                %why,
                "no mail program took the invitation; saving the file",
            );
            saved(subject, &mail.file_name, &file)
        }
    }
}

/// Keep `file` where the user finds it ([`save_target`]).
fn saved(subject: &str, file_name: &str, file: &Path) -> CommandResult<InvitationSent> {
    let target = save_target(subject, file_name)?;
    std::fs::copy(file, &target)
        .map_err(|err| not_saved(format!("could not save {}: {err}", target.display())))?;
    Ok(InvitationSent::Saved {
        path: target.display().to_string(),
    })
}

fn not_saved(why: impl Into<String>) -> CommandError {
    CommandError::new("invitation_file", why)
}

/// Where a file no mail program took is saved: the downloads folder (else
/// the home folder), named after the subject, never over an existing file.
fn save_target(subject: &str, fallback: &str) -> CommandResult<PathBuf> {
    let dir = dirs::download_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| not_saved("no downloads or home folder to save the invitation in"))?;
    let stem = file_stem(subject).unwrap_or_else(|| fallback.trim_end_matches(".ics").to_string());
    let mut target = dir.join(format!("{stem}.ics"));
    let mut n = 2;
    while target.exists() {
        target = dir.join(format!("{stem} ({n}).ics"));
        n += 1;
    }
    Ok(target)
}

/// `subject` as a file name: without the characters Windows forbids and
/// without control characters, at most 80 characters, `None` if nothing is
/// left.
fn file_stem(subject: &str) -> Option<String> {
    let cleaned: String = subject
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        .take(80)
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    (!trimmed.is_empty() && !names_a_device(trimmed)).then(|| trimmed.to_string())
}

/// Whether Windows takes `stem` (up to its first dot, any case) for a device
/// rather than a file: CON, PRN, AUX, NUL, COM0-9, LPT0-9, with superscript
/// digits too, and CONIN$ and CONOUT$.
fn names_a_device(stem: &str) -> bool {
    let name = stem
        .split('.')
        .next()
        .unwrap_or(stem)
        .trim()
        .to_ascii_uppercase();
    if matches!(
        name.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let numbered = |prefix: &str| {
        name.strip_prefix(prefix).is_some_and(|rest| {
            let mut chars = rest.chars();
            matches!(
                (chars.next(), chars.next()),
                (Some('0'..='9' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}'), None)
            )
        })
    };
    numbered("COM") || numbered("LPT")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subject_makes_a_file_name_windows_takes() {
        assert_eq!(
            file_stem("Planung: Q1/Q2?").as_deref(),
            Some("Planung Q1Q2")
        );
        assert_eq!(file_stem("  Review.  ").as_deref(), Some("Review"));
        assert_eq!(file_stem("<>:*?"), None);
        // A device name is no file name (review round 1, finding 11).
        for device in [
            "Con",
            "aux",
            "NUL.",
            "com1",
            "LPT9",
            "Com\u{00B9}",
            "conout$",
            "prn.txt",
        ] {
            assert_eq!(file_stem(device), None, "{device}");
        }
        assert_eq!(file_stem("Console").as_deref(), Some("Console"));
        assert_eq!(file_stem("COM10").as_deref(), Some("COM10"));
        assert_eq!(file_stem(&"x".repeat(200)).map(|s| s.len()), Some(80));
    }

    #[test]
    fn the_answer_says_what_became_of_it() {
        let saved = serde_json::to_value(InvitationSent::Saved {
            path: "C:/Users/x/Downloads/Planung.ics".into(),
        })
        .unwrap();
        assert_eq!(saved["kind"], "saved");
        assert_eq!(saved["path"], "C:/Users/x/Downloads/Planung.ics");
        assert_eq!(
            serde_json::to_value(InvitationSent::Handed).unwrap()["kind"],
            "handed"
        );
    }
}
