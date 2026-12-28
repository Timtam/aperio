//! SOAP envelope plumbing for EWS.
//!
//! Builders for the calendar requests Aperio sends, often several per
//! operation (`GetItem` in different shapes): `FindFolder` lists the
//! calendar folders, `SyncFolderItems` reads events as deltas, `GetItem`
//! fills in what that strips, and `CreateItem`, `UpdateItem` and
//! `DeleteItem` write them. Task and contact builders live in `tasks.rs`
//! and `contacts.rs`.
//!
//! EWS namespaces (per Microsoft's WSDL):
//!
//!   soap: `http://schemas.xmlsoap.org/soap/envelope/`
//!   t:    `http://schemas.microsoft.com/exchange/services/2006/types`
//!   m:    `http://schemas.microsoft.com/exchange/services/2006/messages`
//!
//! The body builders below stamp the same envelope skeleton with
//! different operation payloads. Response parsing happens in
//! `mapping.rs` because the shape is operation-specific.

use chrono::{DateTime, Utc};
// Escapes the five reserved XML characters in a value substituted into an
// envelope body (text or attribute).
pub(crate) use quick_xml::escape::escape as escape_xml;
use quick_xml::events::Event as XmlEvent;
use quick_xml::reader::Reader;

use crate::error::{EwsError, EwsResult};

const ENVELOPE_PRELUDE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Header>
    <t:RequestServerVersion Version="Exchange2013_SP1"/>
  </soap:Header>
  <soap:Body>"#;

const ENVELOPE_EPILOGUE: &str = r#"  </soap:Body>
</soap:Envelope>"#;

/// `body` in the envelope every request to Exchange goes in.
pub(crate) fn wrap(body: &str) -> String {
    format!("{ENVELOPE_PRELUDE}\n{body}\n{ENVELOPE_EPILOGUE}")
}

/// The change of an `UpdateItem` that empties a field.
pub(crate) fn delete_field_xml(field_uri: &str) -> String {
    format!(
        "            <t:DeleteItemField>\n              <t:FieldURI FieldURI=\"{field_uri}\"/>\n            </t:DeleteItemField>\n",
    )
}

/// SOAP body for `GetServerTimeZones` without the full definitions: the
/// Windows zone ids this server knows. A server refuses a save naming an id it
/// does not know (`ErrorTimeZone`), so the adapter asks once and writes only
/// these (decision 41a).
pub fn get_server_time_zones() -> String {
    wrap(r#"    <m:GetServerTimeZones ReturnFullTimeZoneData="false"/>"#)
}

/// SOAP body for `FindFolder`: enumerate every folder under the
/// mailbox root, restricted to ones whose `FolderClass` is
/// `IPF.Appointment` (= a calendar).
///
/// `Traversal="Deep"` walks subfolders too — important for users
/// who keep a "Work / Family / Personal" tree of calendars rather
/// than a flat list.
pub fn find_calendar_folders() -> String {
    let body = r#"    <m:FindFolder Traversal="Deep">
      <m:FolderShape>
        <t:BaseShape>AllProperties</t:BaseShape>
      </m:FolderShape>
      <m:Restriction>
        <t:IsEqualTo>
          <t:FieldURI FieldURI="folder:FolderClass"/>
          <t:FieldURIOrConstant>
            <t:Constant Value="IPF.Appointment"/>
          </t:FieldURIOrConstant>
        </t:IsEqualTo>
      </m:Restriction>
      <m:ParentFolderIds>
        <t:DistinguishedFolderId Id="msgfolderroot"/>
      </m:ParentFolderIds>
    </m:FindFolder>"#;
    wrap(body)
}

/// SOAP body for `SyncFolderItems`: Outlook-style delta sync of a
/// calendar folder. Returns one batch of Create/Update/Delete
/// notifications plus a fresh sync-state cookie. The caller stashes
/// the cookie and passes it back on the next call so we only pay
/// for the deltas.
///
/// Unlike `FindItem + CalendarView`, this returns **master items
/// with their `<t:Recurrence>` inline** plus separate notifications
/// for modified / deleted occurrences — exactly what Outlook itself
/// uses, and what the read path needs to surface recurring events
/// as series rather than N expanded single events.
///
/// `sync_state` is `None` on the initial sync; subsequent calls
/// pass the cookie the server returned last time. If the server
/// has discarded that state (cookie too old, mailbox rebuilt, …)
/// it surfaces an `ErrorInvalidSyncStateData` SOAP fault and the
/// caller resets to `None`.
///
/// `max_changes` caps the batch size; the server is free to return
/// fewer. The response's `IncludesLastItemInRange` flag tells the
/// caller whether more pages remain.
pub fn sync_folder_items(
    folder_id: &str,
    change_key: Option<&str>,
    sync_state: Option<&str>,
    max_changes: u32,
) -> String {
    let folder_id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:FolderId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(folder_id),
            escape_xml(ck)
        ),
        None => format!(r#"<t:FolderId Id="{}"/>"#, escape_xml(folder_id)),
    };
    let sync_state_xml = match sync_state {
        Some(s) if !s.is_empty() => {
            format!("<m:SyncState>{}</m:SyncState>", escape_xml(s))
        }
        _ => String::new(),
    };
    let body = format!(
        r#"    <m:SyncFolderItems>
      <m:ItemShape>
        <t:BaseShape>Default</t:BaseShape>
        <t:AdditionalProperties>
          <t:FieldURI FieldURI="item:Body"/>
          <t:FieldURI FieldURI="item:DateTimeCreated"/>
          <t:FieldURI FieldURI="item:LastModifiedTime"/>
          <t:FieldURI FieldURI="item:ReminderIsSet"/>
          <t:FieldURI FieldURI="item:ReminderMinutesBeforeStart"/>
          <t:FieldURI FieldURI="calendar:Location"/>
          <t:FieldURI FieldURI="calendar:Start"/>
          <t:FieldURI FieldURI="calendar:End"/>
          <t:FieldURI FieldURI="calendar:IsAllDayEvent"/>
          <t:FieldURI FieldURI="calendar:IsRecurring"/>
          <t:FieldURI FieldURI="calendar:IsCancelled"/>
          <t:FieldURI FieldURI="calendar:AppointmentState"/>
          <t:FieldURI FieldURI="calendar:CalendarItemType"/>
          <t:FieldURI FieldURI="calendar:Recurrence"/>
          <t:FieldURI FieldURI="calendar:StartTimeZone"/>
          <t:FieldURI FieldURI="calendar:EndTimeZone"/>
          <t:FieldURI FieldURI="calendar:ModifiedOccurrences"/>
          <t:FieldURI FieldURI="calendar:DeletedOccurrences"/>
        </t:AdditionalProperties>
      </m:ItemShape>
      <m:SyncFolderId>
        {folder_id_attr}
      </m:SyncFolderId>
      {sync_state_xml}
      <m:MaxChangesReturned>{max_changes}</m:MaxChangesReturned>
      <m:SyncScope>NormalItems</m:SyncScope>
    </m:SyncFolderItems>"#,
    );
    wrap(&body)
}

/// SOAP body for an **IdOnly** `SyncFolderItems` — a cheap change probe
/// usable on ANY folder class (Task, Contact, …), not just calendars.
///
/// The calendar [`sync_folder_items`] above requests `calendar:*` fields
/// that only exist on `CalendarItem`s; asking for them against a Task or
/// Contact folder is wrong. This variant requests nothing but the
/// ItemShape `IdOnly`, so the response carries just the changed ids plus
/// the fresh sync cookie. The Tasks/Contacts delta read uses it to detect
/// "did this folder change since the cookie?" and then re-reads the whole
/// folder via `FindItem` only when something actually moved — the same
/// CTag-gated shape the CalDAV adapter uses.
pub fn sync_folder_items_idonly(
    folder_id: &str,
    change_key: Option<&str>,
    sync_state: Option<&str>,
    max_changes: u32,
) -> String {
    let folder_id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:FolderId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(folder_id),
            escape_xml(ck)
        ),
        None => format!(r#"<t:FolderId Id="{}"/>"#, escape_xml(folder_id)),
    };
    let sync_state_xml = match sync_state {
        Some(s) if !s.is_empty() => {
            format!("<m:SyncState>{}</m:SyncState>", escape_xml(s))
        }
        _ => String::new(),
    };
    let body = format!(
        r#"    <m:SyncFolderItems>
      <m:ItemShape>
        <t:BaseShape>IdOnly</t:BaseShape>
      </m:ItemShape>
      <m:SyncFolderId>
        {folder_id_attr}
      </m:SyncFolderId>
      {sync_state_xml}
      <m:MaxChangesReturned>{max_changes}</m:MaxChangesReturned>
      <m:SyncScope>NormalItems</m:SyncScope>
    </m:SyncFolderItems>"#,
    );
    wrap(&body)
}

/// SOAP body for `GetUserAvailabilityRequest` — query the free/busy
/// schedule of one or more mailboxes over a time window.
///
/// EWS interprets the `TimeWindow` start/end in the time zone the
/// request supplies via `<t:TimeZone>`, and stamps the returned
/// `CalendarEvent` times in that **same** zone. We pin a zero-bias
/// zone whose daylight offset is also zero (a no-op DST transition),
/// so both the window we send and the busy blocks we get back are
/// plain UTC — the caller formats `start`/`end` without a trailing
/// `Z` and re-attaches `Utc` on parse.
///
/// `RequestedView="Detailed"` asks for the per-event
/// `CalendarEventArray` (each block's `StartTime`/`EndTime`/`BusyType`)
/// rather than the merged free/busy bitmap, so we can surface exact
/// busy intervals.
///
/// Each requested address becomes one `<t:MailboxData>`; the
/// response's `FreeBusyResponseArray` returns one `FreeBusyResponse`
/// per mailbox **in the same order** (the address is not echoed back),
/// so the parser maps results to addresses by position.
pub fn get_user_availability(emails: &[&str], start: DateTime<Utc>, end: DateTime<Utc>) -> String {
    // Naive (no `Z`): availability times are relative to the request's
    // time zone, which we pin to UTC below.
    let start_naive = start.format("%Y-%m-%dT%H:%M:%S").to_string();
    let end_naive = end.format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut mailboxes = String::new();
    for email in emails {
        mailboxes.push_str(&format!(
            r#"        <t:MailboxData>
          <t:Email>
            <t:Address>{}</t:Address>
          </t:Email>
          <t:AttendeeType>Required</t:AttendeeType>
          <t:ExcludeConflicts>false</t:ExcludeConflicts>
        </t:MailboxData>
"#,
            escape_xml(email),
        ));
    }
    let body = format!(
        r#"    <m:GetUserAvailabilityRequest>
      <t:TimeZone>
        <t:Bias>0</t:Bias>
        <t:StandardTime>
          <t:Bias>0</t:Bias>
          <t:Time>00:00:00</t:Time>
          <t:DayOrder>1</t:DayOrder>
          <t:Month>11</t:Month>
          <t:DayOfWeek>Sunday</t:DayOfWeek>
        </t:StandardTime>
        <t:DaylightTime>
          <t:Bias>0</t:Bias>
          <t:Time>00:00:00</t:Time>
          <t:DayOrder>2</t:DayOrder>
          <t:Month>3</t:Month>
          <t:DayOfWeek>Sunday</t:DayOfWeek>
        </t:DaylightTime>
      </t:TimeZone>
      <m:MailboxDataArray>
{mailboxes}      </m:MailboxDataArray>
      <t:FreeBusyViewOptions>
        <t:TimeWindow>
          <t:StartTime>{start_naive}</t:StartTime>
          <t:EndTime>{end_naive}</t:EndTime>
        </t:TimeWindow>
        <t:MergedFreeBusyIntervalInMinutes>30</t:MergedFreeBusyIntervalInMinutes>
        <t:RequestedView>Detailed</t:RequestedView>
      </t:FreeBusyViewOptions>
    </m:GetUserAvailabilityRequest>"#,
    );
    wrap(&body)
}

/// Look for a SOAP fault in the response body and surface it as
/// `EwsError::Soap` with the structured EWS code. Returns Ok(()) if
/// the body is a non-fault response — the caller continues parsing
/// the operation-specific payload. An `ErrorServerBusy` carries the
/// back-off it names ([`back_off_in`]).
pub fn check_for_fault(body: &str) -> EwsResult<()> {
    fault_in(body).map_err(|err| match err {
        EwsError::Soap { code, message, .. } => {
            let busy = code.rsplit(':').next() == Some("ErrorServerBusy");
            EwsError::Soap {
                back_off: busy.then(|| back_off_in(body)).flatten(),
                code,
                message,
            }
        }
        other => other,
    })
}

/// The `BackOffMilliseconds` an `ErrorServerBusy` names in its `MessageXml`
/// (`<t:Value Name="BackOffMilliseconds">29845</t:Value>`), where it does and
/// it is more than nothing. Read only once the answer's own code said busy,
/// and only from a `Value` element inside a `MessageXml`: a subject or a
/// description may name the word too, even ahead of the fault.
pub(crate) fn back_off_in(body: &str) -> Option<std::time::Duration> {
    let mut reader = Reader::from_str(body);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut in_message_xml = false;
    let mut in_back_off = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"messagexml" {
                    in_message_xml = true;
                } else if in_message_xml && local == b"value" {
                    in_back_off = e.attributes().flatten().any(|a| {
                        a.key.as_ref().eq_ignore_ascii_case(b"Name")
                            && a.value.as_ref() == b"BackOffMilliseconds"
                    });
                }
            }
            Ok(XmlEvent::Text(t)) if in_back_off => {
                let text = t.unescape().ok()?;
                let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
                return digits
                    .parse::<u64>()
                    .ok()
                    .filter(|ms| *ms > 0)
                    .map(std::time::Duration::from_millis);
            }
            Ok(XmlEvent::End(e)) => {
                if e.local_name().as_ref().eq_ignore_ascii_case(b"messagexml") {
                    in_message_xml = false;
                }
                in_back_off = false;
            }
            Ok(XmlEvent::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

fn fault_in(body: &str) -> EwsResult<()> {
    // EWS faults come in three flavours:
    //   - `<soap:Fault>` for transport-level problems (auth failed,
    //     server error).
    //   - `<m:*Response>` with `<m:ResponseMessages>` containing one
    //     or more `<m:*ResponseMessage ResponseClass="Error">` for
    //     per-operation failures (the dominant shape: FindFolder,
    //     FindItem, GetItem, …).
    //   - `<m:*Response ResponseClass="Error">` *itself* — FindPeople
    //     is the outlier here, its response body has neither a
    //     `<m:ResponseMessages>` wrapper nor a `*ResponseMessage`
    //     element. The ResponseClass attribute lives directly on the
    //     `<FindPeopleResponse>` tag. Without catching this case the
    //     caller would see `Ok([])` for an ErrorInvalidOperation
    //     (e.g. `directory` distinguished folder is rejected on
    //     on-prem Exchange) and silently render an empty list.
    //
    // All three bubble out as `EwsError::Soap`. We check for all of
    // them.
    let mut reader = Reader::from_str(body);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut inside_fault = false;
    let mut current_text_target: Option<&'static str> = None;
    let mut fault_code = String::new();
    let mut fault_string = String::new();
    let mut error_class_seen = false;
    let mut error_code = String::new();
    let mut error_text = String::new();
    let mut inside_response_message = false;
    // Top-level `<*Response ResponseClass="Error">` mode — used by
    // FindPeople and a handful of other singletons that don't wrap
    // their per-call result in `<m:ResponseMessages>`. We track the
    // depth so a child element (e.g. `<ResponseCode>` inside the
    // outer Response tag) routes its text into the right buffer
    // without colliding with the per-ResponseMessage path above.
    let mut inside_response_wrapper_error = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"fault" {
                    inside_fault = true;
                }
                if inside_fault {
                    if local == b"faultcode" {
                        current_text_target = Some("fc");
                    } else if local == b"faultstring" {
                        current_text_target = Some("fs");
                    }
                }
                // Per-operation error: any ResponseMessage element
                // (FindFolderResponseMessage, FindItemResponseMessage,
                // GetItemResponseMessage …) whose ResponseClass
                // attribute is "Error".
                if local.ends_with(b"responsemessage") {
                    inside_response_message = true;
                    for a in e.attributes().flatten() {
                        if a.key.as_ref().eq_ignore_ascii_case(b"ResponseClass")
                            && a.value.as_ref().eq_ignore_ascii_case(b"Error")
                        {
                            error_class_seen = true;
                        }
                    }
                }
                // Top-level `<*Response ResponseClass="Error">` —
                // the FindPeople shape. Match any element ending
                // in `response` (so it covers FindPeopleResponse,
                // GetAttachmentResponse, etc.) but NOT the inner
                // ResponseMessage (those are handled above and end
                // in `responsemessage`).
                if local.ends_with(b"response") && !local.ends_with(b"responsemessage") {
                    for a in e.attributes().flatten() {
                        if a.key.as_ref().eq_ignore_ascii_case(b"ResponseClass")
                            && a.value.as_ref().eq_ignore_ascii_case(b"Error")
                        {
                            inside_response_wrapper_error = true;
                            error_class_seen = true;
                        }
                    }
                }
                if (inside_response_message || inside_response_wrapper_error) && error_class_seen {
                    if local == b"messagetext" {
                        current_text_target = Some("et");
                    } else if local == b"responsecode" {
                        current_text_target = Some("ec");
                    }
                }
            }
            Ok(XmlEvent::End(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"fault" {
                    inside_fault = false;
                }
                if local.ends_with(b"responsemessage") {
                    // Bail out the moment we see the first error
                    // ResponseMessage; subsequent ones would just
                    // shadow this one with the same condition.
                    if error_class_seen && inside_response_message {
                        return Err(EwsError::Soap {
                            code: if error_code.is_empty() {
                                "Unknown".into()
                            } else {
                                error_code.clone()
                            },
                            message: if error_text.is_empty() {
                                "EWS returned an Error ResponseMessage".into()
                            } else {
                                error_text.clone()
                            },
                            back_off: None,
                        });
                    }
                    inside_response_message = false;
                }
                if local.ends_with(b"response") && !local.ends_with(b"responsemessage") {
                    // Top-level wrapper closes: if it was tagged
                    // Error, bail out the same way the per-message
                    // branch does.
                    if inside_response_wrapper_error {
                        return Err(EwsError::Soap {
                            code: if error_code.is_empty() {
                                "Unknown".into()
                            } else {
                                error_code.clone()
                            },
                            message: if error_text.is_empty() {
                                "EWS returned an Error response".into()
                            } else {
                                error_text.clone()
                            },
                            back_off: None,
                        });
                    }
                    inside_response_wrapper_error = false;
                }
                current_text_target = None;
            }
            Ok(XmlEvent::Text(t)) => {
                if let Some(target) = current_text_target {
                    let s = t.unescape().map(|c| c.to_string()).unwrap_or_default();
                    match target {
                        "fc" => fault_code.push_str(&s),
                        "fs" => fault_string.push_str(&s),
                        "ec" => error_code.push_str(&s),
                        "et" => error_text.push_str(&s),
                        _ => {}
                    }
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!("xml parse: {err}")));
            }
            _ => {}
        }
        buf.clear();
    }

    if !fault_code.is_empty() || !fault_string.is_empty() {
        return Err(EwsError::Soap {
            code: if fault_code.is_empty() {
                "SoapFault".into()
            } else {
                fault_code
            },
            message: if fault_string.is_empty() {
                "EWS returned a SOAP fault".into()
            } else {
                fault_string
            },
            back_off: None,
        });
    }
    Ok(())
}

/// SOAP body for `GetItem` against `<t:RecurringMasterItemId>` — the
/// special id form that says "give me the master CalendarItem of
/// this occurrence". Used by the API layer's lazy master-resolution
/// step before series-wide updates / deletes.
///
/// We ask for `IdOnly` since the master's ItemId is all we need;
/// the body, recurrence and the other properties don't matter for
/// the immediate write that follows.
pub fn get_recurring_master(occurrence_id: &str, change_key: Option<&str>) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:RecurringMasterItemId OccurrenceId="{}" ChangeKey="{}"/>"#,
            escape_xml(occurrence_id),
            escape_xml(ck),
        ),
        None => format!(
            r#"<t:RecurringMasterItemId OccurrenceId="{}"/>"#,
            escape_xml(occurrence_id),
        ),
    };
    let body = format!(
        r#"    <m:GetItem>
      <m:ItemShape>
        <t:BaseShape>IdOnly</t:BaseShape>
      </m:ItemShape>
      <m:ItemIds>
        {id_attr}
      </m:ItemIds>
    </m:GetItem>"#,
    );
    wrap(&body)
}

/// SOAP body for `GetItem` against a batch of CalendarItem ids,
/// requesting the **full** detail shape: the `<t:Recurrence>` element
/// (plus its `<t:ModifiedOccurrences>` / `<t:DeletedOccurrences>`
/// siblings) AND the plain-text `<t:Body>` (description).
///
/// Why this exists: `SyncFolderItems` silently strips
/// `calendar:Recurrence`, `calendar:ModifiedOccurrences`,
/// `calendar:DeletedOccurrences` **and** `item:Body` from its
/// response **regardless** of what we list in `AdditionalProperties`
/// — a well-known EWS quirk.
/// Outlook's own client works around it the same way: do
/// `SyncFolderItems` for change notifications + the cheap shape, then
/// fan out a `GetItem` batch to pick up the recurrence rules and the
/// description. Without this step every series would render as a
/// single ghost event at the master's first occurrence, and every
/// event's description would come back empty (and get wiped on the
/// next edit).
///
/// `<t:BodyType>Text</t:BodyType>` asks the server to down-convert
/// HTML bodies to plain text, keeping the cached payload small.
///
/// `ids` is a flat list of `(item_id, change_key)` pairs; the
/// caller groups them into batches that fit inside Exchange's
/// per-request throttling cap (we use 100 ids/batch — well under
/// the documented 1000 limit and conservative on body size).
pub fn get_calendar_items_with_recurrence(ids: &[(String, Option<String>)]) -> String {
    let mut item_ids_xml = String::new();
    for (id, ck) in ids {
        let attr = match ck {
            Some(ck) => format!(
                r#"        <t:ItemId Id="{}" ChangeKey="{}"/>"#,
                escape_xml(id),
                escape_xml(ck),
            ),
            None => format!(r#"        <t:ItemId Id="{}"/>"#, escape_xml(id)),
        };
        item_ids_xml.push_str(&attr);
        item_ids_xml.push('\n');
    }
    let body = format!(
        r#"    <m:GetItem>
      <m:ItemShape>
        <t:BaseShape>IdOnly</t:BaseShape>
        <t:BodyType>Text</t:BodyType>
        <t:AdditionalProperties>
          <t:FieldURI FieldURI="item:Subject"/>
          <t:FieldURI FieldURI="item:Body"/>
          <t:FieldURI FieldURI="item:DateTimeCreated"/>
          <t:FieldURI FieldURI="item:LastModifiedTime"/>
          <t:FieldURI FieldURI="item:ReminderIsSet"/>
          <t:FieldURI FieldURI="item:ReminderMinutesBeforeStart"/>
          <t:FieldURI FieldURI="calendar:Location"/>
          <t:FieldURI FieldURI="calendar:IsAllDayEvent"/>
          <t:FieldURI FieldURI="calendar:Start"/>
          <t:FieldURI FieldURI="calendar:End"/>
          <t:FieldURI FieldURI="calendar:IsRecurring"/>
          <t:FieldURI FieldURI="calendar:IsCancelled"/>
          <t:FieldURI FieldURI="calendar:AppointmentState"/>
          <t:FieldURI FieldURI="calendar:MeetingRequestWasSent"/>
          <t:FieldURI FieldURI="calendar:CalendarItemType"/>
          <t:FieldURI FieldURI="calendar:Recurrence"/>
          <t:FieldURI FieldURI="calendar:StartTimeZone"/>
          <t:FieldURI FieldURI="calendar:EndTimeZone"/>
          <t:FieldURI FieldURI="calendar:ModifiedOccurrences"/>
          <t:FieldURI FieldURI="calendar:DeletedOccurrences"/>
          <t:FieldURI FieldURI="calendar:Organizer"/>
          <t:FieldURI FieldURI="calendar:MyResponseType"/>
          <t:FieldURI FieldURI="calendar:RequiredAttendees"/>
          <t:FieldURI FieldURI="calendar:OptionalAttendees"/>
          <t:FieldURI FieldURI="calendar:UID"/>
          {marker}
        </t:AdditionalProperties>
      </m:ItemShape>
      <m:ItemIds>
{item_ids_xml}      </m:ItemIds>
    </m:GetItem>"#,
        marker = crate::mapping::invites_by_file_field_uri(),
    );
    wrap(&body)
}

/// `GetItem` against EXCEPTION items: everything a changed occurrence owns,
/// and none of the series machinery it cannot carry.
///
/// A changed occurrence of a series is an item of its own on the server, with
/// its own subject, body, location, reminder and times. Aperio used to read
/// none of that and show the SERIES' content under the occurrence's slot
/// (decision 58a, measured in live round 5). This is the shape that asks for
/// what the occurrence owns.
///
/// `calendar:OriginalStart` rides along so the caller can prove the item it
/// got back still fills the slot the master named. `calendar:Recurrence`,
/// `ModifiedOccurrences`, `DeletedOccurrences` and the zone properties are
/// deliberately absent: an exception has none of them, on any batch.
pub fn get_exception_items(ids: &[(String, Option<String>)]) -> String {
    let mut item_ids_xml = String::new();
    for (id, ck) in ids {
        let attr = match ck {
            Some(ck) => format!(
                r#"        <t:ItemId Id="{}" ChangeKey="{}"/>"#,
                escape_xml(id),
                escape_xml(ck),
            ),
            None => format!(r#"        <t:ItemId Id="{}"/>"#, escape_xml(id)),
        };
        item_ids_xml.push_str(&attr);
        item_ids_xml.push('\n');
    }
    get_occurrence_details(&item_ids_xml)
}

/// The same of the occurrence at an index of a series, one that was never
/// changed among them.
pub fn get_occurrence_content(master_id: &str, instance_index: u32) -> String {
    get_occurrence_details(&format!(
        "        <t:OccurrenceItemId RecurringMasterId=\"{}\" InstanceIndex=\"{instance_index}\"/>\n",
        escape_xml(master_id),
    ))
}

fn get_occurrence_details(item_ids_xml: &str) -> String {
    let body = format!(
        r#"    <m:GetItem>
      <m:ItemShape>
        <t:BaseShape>IdOnly</t:BaseShape>
        <t:BodyType>Text</t:BodyType>
        <t:AdditionalProperties>
          <t:FieldURI FieldURI="item:Subject"/>
          <t:FieldURI FieldURI="item:Body"/>
          <t:FieldURI FieldURI="item:DateTimeCreated"/>
          <t:FieldURI FieldURI="item:LastModifiedTime"/>
          <t:FieldURI FieldURI="item:ReminderIsSet"/>
          <t:FieldURI FieldURI="item:ReminderMinutesBeforeStart"/>
          <t:FieldURI FieldURI="calendar:Location"/>
          <t:FieldURI FieldURI="calendar:Start"/>
          <t:FieldURI FieldURI="calendar:End"/>
          <t:FieldURI FieldURI="calendar:OriginalStart"/>
          <t:FieldURI FieldURI="calendar:IsAllDayEvent"/>
          <t:FieldURI FieldURI="calendar:IsCancelled"/>
          <t:FieldURI FieldURI="calendar:AppointmentState"/>
          <t:FieldURI FieldURI="calendar:CalendarItemType"/>
          <t:FieldURI FieldURI="calendar:Organizer"/>
          <t:FieldURI FieldURI="calendar:MyResponseType"/>
          <t:FieldURI FieldURI="calendar:RequiredAttendees"/>
          <t:FieldURI FieldURI="calendar:OptionalAttendees"/>
        </t:AdditionalProperties>
      </m:ItemShape>
      <m:ItemIds>
{item_ids_xml}      </m:ItemIds>
    </m:GetItem>"#,
    );
    wrap(&body)
}

/// The `SendMeetingInvitations*` attribute value: when `send` is true we
/// ask Exchange to email attendees (and keep a copy in Sent Items);
/// otherwise the item is stored silently. Exchange only actually sends when
/// the item is a meeting (has attendees) the connected mailbox organises.
fn send_disposition(send: bool) -> &'static str {
    if send {
        "SendToAllAndSaveCopy"
    } else {
        "SendToNone"
    }
}

/// SOAP body for `CreateItem` into a calendar folder. The
/// `calendar_item_xml` slice is the pre-rendered `<t:CalendarItem>`
/// payload (built by `mapping::calendar_item_create_body`); we wrap
/// it in the appropriate envelope with `MessageDisposition="SaveOnly"`.
/// `send_invitations` selects the `SendMeetingInvitations` disposition —
/// `SendToNone` (silent store) by default, `SendToAllAndSaveCopy` when the
/// caller opted to notify attendees of a meeting the user organises.
///
/// We pin the parent folder explicitly so Exchange knows which
/// calendar to file the event under — without `SavedItemFolderId`
/// the server defaults to the principal's primary calendar, which
/// is wrong when the user picked a different one in Aperio.
pub fn create_calendar_item(
    folder_id: &str,
    change_key: Option<&str>,
    calendar_item_xml: &str,
    send_invitations: bool,
) -> String {
    let folder_id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:FolderId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(folder_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:FolderId Id="{}"/>"#, escape_xml(folder_id)),
    };
    let send = send_disposition(send_invitations);
    let body = format!(
        r#"    <m:CreateItem MessageDisposition="SaveOnly" SendMeetingInvitations="{send}">
      <m:SavedItemFolderId>
        {folder_id_attr}
      </m:SavedItemFolderId>
      <m:Items>
{calendar_item_xml}
      </m:Items>
    </m:CreateItem>"#,
    );
    wrap(&body)
}

/// SOAP body for `FindItem`: the item of a folder that was created under
/// `key` ([`cal_core::NewEvent::key`]). Read by
/// [`crate::mapping::parse_found_item`].
pub fn find_item_by_key(folder_id: &str, change_key: Option<&str>, key: &str) -> String {
    let change_key = change_key
        .map(|ck| format!(r#" ChangeKey="{}""#, escape_xml(ck)))
        .unwrap_or_default();
    let body = format!(
        r#"    <m:FindItem Traversal="Shallow">
      <m:ItemShape>
        <t:BaseShape>IdOnly</t:BaseShape>
      </m:ItemShape>
      <m:IndexedPageItemView MaxEntriesReturned="1" Offset="0" BasePoint="Beginning"/>
      <m:Restriction>
        <t:IsEqualTo>
          {property}
          <t:FieldURIOrConstant>
            <t:Constant Value="{key}"/>
          </t:FieldURIOrConstant>
        </t:IsEqualTo>
      </m:Restriction>
      <m:ParentFolderIds>
        <t:FolderId Id="{folder}"{change_key}/>
      </m:ParentFolderIds>
    </m:FindItem>"#,
        property = crate::mapping::created_under_field_uri(),
        key = escape_xml(key),
        folder = escape_xml(folder_id),
    );
    wrap(&body)
}

/// SOAP body for `UpdateItem` against an existing calendar item.
/// `set_fields_xml` is the pre-rendered list of `<t:SetItemField>`
/// blocks the mapper builds for each field the caller wants changed.
///
/// With a `change_key` it is written only over that version
/// (`NeverOverwrite`); a change somebody made in between is answered with
/// `ErrorIrresolvableConflict`, and nothing is saved. Without one it is written
/// as it is: Exchange wants the key for anything but `AlwaysOverwrite`.
///
/// `send_invitations` drives `SendMeetingInvitationsOrCancellations`:
/// `SendToNone` (silent) by default, `SendToAllAndSaveCopy` when the user
/// chose to notify attendees of the change.
pub fn update_calendar_item(
    item_id: &str,
    change_key: Option<&str>,
    set_fields_xml: &str,
    delete_fields_xml: &str,
    send_invitations: bool,
) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:ItemId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(item_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:ItemId Id="{}"/>"#, escape_xml(item_id)),
    };
    let send = send_disposition(send_invitations);
    let resolution = if change_key.is_some() {
        "NeverOverwrite"
    } else {
        "AlwaysOverwrite"
    };
    let body = format!(
        r#"    <m:UpdateItem ConflictResolution="{resolution}"
                   MessageDisposition="SaveOnly"
                   SendMeetingInvitationsOrCancellations="{send}">
      <m:ItemChanges>
        <t:ItemChange>
          {id_attr}
          <t:Updates>
{set_fields_xml}{delete_fields_xml}
          </t:Updates>
        </t:ItemChange>
      </m:ItemChanges>
    </m:UpdateItem>"#,
    );
    wrap(&body)
}

/// SOAP body for `DeleteItem`. `MoveToDeletedItems` is the gentle
/// default — the user can restore the event from the server's bin
/// if needed. EWS also offers `HardDelete` (skip the bin) and
/// `SoftDelete` (move to dumpster); we pick the user-friendly one.
///
/// An occurrence's ItemId points at *that occurrence*, not the master.
/// Deleting that id removes only that occurrence from the series — which
/// is exactly the EXDATE-equivalent semantics Aperio's "delete only this
/// occurrence" flow needs. Series-wide delete works against the master
/// id.
pub fn delete_calendar_item(
    item_id: &str,
    change_key: Option<&str>,
    send_cancellations: bool,
) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:ItemId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(item_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:ItemId Id="{}"/>"#, escape_xml(item_id)),
    };
    let send = send_disposition(send_cancellations);
    let body = format!(
        r#"    <m:DeleteItem DeleteType="MoveToDeletedItems"
                   SendMeetingCancellations="{send}">
      <m:ItemIds>
        {id_attr}
      </m:ItemIds>
    </m:DeleteItem>"#,
    );
    wrap(&body)
}

/// `GetItem` for ONE occurrence of a recurring series, addressed by
/// `OccurrenceItemId(RecurringMasterId, InstanceIndex)` (1-based). Requests the
/// occurrence's `Start` and, for an exception, its `OriginalStart` — the slot of
/// the series it fills, which stays put when the exception is moved — so the
/// caller can match the index against the server's own dates. An index past the end of the series comes back as a
/// per-item `ResponseClass="Error"` (parsed as "no item"), which is how the
/// search finds the upper bound.
pub fn get_occurrence_item(
    master_id: &str,
    change_key: Option<&str>,
    instance_index: u32,
) -> String {
    let ck_attr = match change_key {
        Some(ck) => format!(r#" ChangeKey="{}""#, escape_xml(ck)),
        None => String::new(),
    };
    let body = format!(
        r#"    <m:GetItem>
      <m:ItemShape>
        <t:BaseShape>IdOnly</t:BaseShape>
        <t:AdditionalProperties>
          <t:FieldURI FieldURI="calendar:Start"/>
          <t:FieldURI FieldURI="calendar:End"/>
          <t:FieldURI FieldURI="calendar:CalendarItemType"/>
          <t:FieldURI FieldURI="calendar:OriginalStart"/>
        </t:AdditionalProperties>
      </m:ItemShape>
      <m:ItemIds>
        <t:OccurrenceItemId RecurringMasterId="{master}"{ck_attr} InstanceIndex="{instance_index}"/>
      </m:ItemIds>
    </m:GetItem>"#,
        master = escape_xml(master_id),
    );
    wrap(&body)
}

/// `DeleteItem` for ONE occurrence of a recurring series, addressed by
/// `OccurrenceItemId(RecurringMasterId, InstanceIndex)`. Removes just that date
/// from the series (adds it to the master's DeletedOccurrences) — unlike
/// [`delete_calendar_item`] on a RecurringMaster id, which deletes the WHOLE
/// series. With `send_cancellations` the organizer notifies attendees that this
/// single occurrence was cancelled (`SendToAllAndSaveCopy`).
pub fn delete_occurrence_item(
    master_id: &str,
    change_key: Option<&str>,
    instance_index: u32,
    send_cancellations: bool,
) -> String {
    let ck_attr = match change_key {
        Some(ck) => format!(r#" ChangeKey="{}""#, escape_xml(ck)),
        None => String::new(),
    };
    let send = send_disposition(send_cancellations);
    let body = format!(
        r#"    <m:DeleteItem DeleteType="MoveToDeletedItems"
                   SendMeetingCancellations="{send}">
      <m:ItemIds>
        <t:OccurrenceItemId RecurringMasterId="{master}"{ck_attr} InstanceIndex="{instance_index}"/>
      </m:ItemIds>
    </m:DeleteItem>"#,
        master = escape_xml(master_id),
    );
    wrap(&body)
}

/// SOAP body for `DeleteItem` against a TASK. A task REQUIRES the
/// `AffectedTaskOccurrences` attribute — EWS rejects a task delete that omits it
/// with `ErrorAffectedTaskOccurrencesRequired` (a calendar item's
/// `SendMeetingCancellations` is the wrong attribute and not enough). Reusing
/// [`delete_calendar_item`] for tasks is why both the direct delete AND the
/// cross-list move's source-delete failed. `AllOccurrences` removes the whole
/// task (and every occurrence of a recurring/regenerating one); a task has no
/// meeting to cancel, so `SendMeetingCancellations` is omitted.
pub fn delete_task_item(item_id: &str, change_key: Option<&str>) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:ItemId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(item_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:ItemId Id="{}"/>"#, escape_xml(item_id)),
    };
    let body = format!(
        r#"    <m:DeleteItem DeleteType="MoveToDeletedItems"
                   AffectedTaskOccurrences="AllOccurrences">
      <m:ItemIds>
        {id_attr}
      </m:ItemIds>
    </m:DeleteItem>"#,
    );
    wrap(&body)
}

/// SOAP body for `DeleteItem` that takes an item out of view recoverably: to
/// the mailbox's Recoverable Items, not Deleted Items. Only for an item Aperio
/// itself left there — the request an imported invitation was made from (I6).
pub fn soft_delete_item(item_id: &str) -> String {
    let body = format!(
        r#"    <m:DeleteItem DeleteType="SoftDelete">
      <m:ItemIds>
        <t:ItemId Id="{}"/>
      </m:ItemIds>
    </m:DeleteItem>"#,
        escape_xml(item_id),
    );
    wrap(&body)
}

/// SOAP body for `GetItem` asking only which folder an item is in.
pub fn get_item_parent_folder(item_id: &str) -> String {
    let body = format!(
        r#"    <m:GetItem>
      <m:ItemShape>
        <t:BaseShape>IdOnly</t:BaseShape>
        <t:AdditionalProperties>
          <t:FieldURI FieldURI="item:ParentFolderId"/>
        </t:AdditionalProperties>
      </m:ItemShape>
      <m:ItemIds>
        <t:ItemId Id="{}"/>
      </m:ItemIds>
    </m:GetItem>"#,
        escape_xml(item_id),
    );
    wrap(&body)
}

/// SOAP body for `MoveItem`: one item into `folder_id`. The folder goes
/// without its change key, which goes stale whenever the folder's content
/// changes and is no precondition of a move. The answer names the item by the
/// id it has in its new folder.
pub fn move_item(item_id: &str, folder_id: &str) -> String {
    let body = format!(
        r#"    <m:MoveItem>
      <m:ToFolderId>
        <t:FolderId Id="{}"/>
      </m:ToFolderId>
      <m:ItemIds>
        <t:ItemId Id="{}"/>
      </m:ItemIds>
    </m:MoveItem>"#,
        escape_xml(folder_id),
        escape_xml(item_id),
    );
    wrap(&body)
}

/// SOAP body for an RSVP response object — `AcceptItem`, `DeclineItem`
/// or `TentativelyAcceptItem`. EWS models a meeting reply as a *new*
/// item created against the meeting via `<t:ReferenceItemId>`; the
/// server flips the connected user's `ResponseType` and (when the
/// disposition sends) emails the organizer.
///
/// `MessageDisposition="SendAndSaveCopy"` sends the reply + keeps a copy
/// in Sent Items; `"SaveOnly"` updates the status silently without
/// mailing the organizer.
pub fn respond_to_meeting(
    item_id: &str,
    change_key: Option<&str>,
    response_element: &str,
    send_response: bool,
) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:ReferenceItemId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(item_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:ReferenceItemId Id="{}"/>"#, escape_xml(item_id)),
    };
    let disposition = if send_response {
        "SendAndSaveCopy"
    } else {
        "SaveOnly"
    };
    let body = format!(
        r#"    <m:CreateItem MessageDisposition="{disposition}">
      <m:Items>
        <t:{response_element}>
          {id_attr}
        </t:{response_element}>
      </m:Items>
    </m:CreateItem>"#,
    );
    wrap(&body)
}

/// SOAP body for `UpdateFolder` setting `folder:DisplayName`. The
/// rename pushes the new name into Outlook profile — every Exchange
/// client (Outlook desktop, OWA, mobile) picks it up on its next
/// sync.
pub fn update_folder_displayname(
    folder_id: &str,
    change_key: Option<&str>,
    new_name: &str,
) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:FolderId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(folder_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:FolderId Id="{}"/>"#, escape_xml(folder_id)),
    };
    let name = escape_xml(new_name);
    let body = format!(
        r#"    <m:UpdateFolder>
      <m:FolderChanges>
        <t:FolderChange>
          {id_attr}
          <t:Updates>
            <t:SetFolderField>
              <t:FieldURI FieldURI="folder:DisplayName"/>
              <t:CalendarFolder>
                <t:DisplayName>{name}</t:DisplayName>
              </t:CalendarFolder>
            </t:SetFolderField>
          </t:Updates>
        </t:FolderChange>
      </m:FolderChanges>
    </m:UpdateFolder>"#,
    );
    wrap(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_calendar_folders_body_has_appointment_restriction() {
        let body = find_calendar_folders();
        assert!(body.contains("FindFolder"));
        assert!(body.contains(r#"Traversal="Deep""#));
        assert!(body.contains("IPF.Appointment"));
        assert!(body.contains("msgfolderroot"));
    }

    #[test]
    fn detects_soap_fault_block() {
        let body = r#"<?xml version="1.0"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/">
  <soap:Body>
    <soap:Fault>
      <faultcode>soap:Client</faultcode>
      <faultstring>An internal server error occurred. The operation failed.</faultstring>
    </soap:Fault>
  </soap:Body>
</soap:Envelope>"#;
        let err = check_for_fault(body).unwrap_err();
        match err {
            EwsError::Soap { code, message, .. } => {
                assert!(code.contains("Client"));
                assert!(message.contains("internal server error"));
            }
            other => panic!("expected Soap fault, got {other:?}"),
        }
    }

    /// An `ErrorServerBusy` carries the back-off it names
    /// (DESIGN-write-operations.md §9.4.5a); another code never does, and
    /// none or zero is no back-off.
    #[test]
    fn a_busy_answer_carries_its_back_off() {
        let answer = |code: &str, xml: &str| {
            format!(
                r#"<?xml version="1.0"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <soap:Body>
    <m:FindItemResponse>
      <m:ResponseMessages>
        <m:FindItemResponseMessage ResponseClass="Error">
          <m:MessageText>No.</m:MessageText>
          <m:ResponseCode>{code}</m:ResponseCode>
          <m:MessageXml>{xml}</m:MessageXml>
        </m:FindItemResponseMessage>
      </m:ResponseMessages>
    </m:FindItemResponse>
  </soap:Body>
</soap:Envelope>"#
            )
        };
        let back_off = |body: &str| match check_for_fault(body) {
            Err(EwsError::Soap { back_off, .. }) => back_off,
            other => panic!("{other:?}"),
        };
        let named = r#"<t:Value Name="BackOffMilliseconds">29845</t:Value>"#;
        assert_eq!(
            back_off(&answer("ErrorServerBusy", named)),
            Some(std::time::Duration::from_millis(29845))
        );
        assert_eq!(back_off(&answer("ErrorServerBusy", "")), None);
        assert_eq!(
            back_off(&answer(
                "ErrorServerBusy",
                r#"<t:Value Name="BackOffMilliseconds">0</t:Value>"#
            )),
            None
        );
        assert_eq!(back_off(&answer("ErrorAccessDenied", named)), None);
        // Only the value named for the back-off: another named value ahead
        // of it, or alone, is not.
        assert_eq!(
            back_off(&answer(
                "ErrorServerBusy",
                r#"<t:Value Name="Policy">9</t:Value><t:Value Name="BackOffMilliseconds">29845</t:Value>"#
            )),
            Some(std::time::Duration::from_millis(29845))
        );
        assert_eq!(
            back_off(&answer(
                "ErrorServerBusy",
                r#"<t:Value Name="Policy">9</t:Value>"#
            )),
            None
        );
    }

    /// Only the `MessageXml` of the fault names the back-off: an item ahead
    /// of it whose subject, or a value of its own, names the word never
    /// stands in for it.
    #[test]
    fn a_subject_naming_the_back_off_is_not_the_back_off() {
        let body = r#"<?xml version="1.0"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <soap:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items><t:CalendarItem><t:Subject>BackOffMilliseconds>5</t:Subject><t:ExtendedProperty><t:Value Name="BackOffMilliseconds">7</t:Value></t:ExtendedProperty></t:CalendarItem></m:Items>
        </m:GetItemResponseMessage>
        <m:GetItemResponseMessage ResponseClass="Error">
          <m:MessageText>No.</m:MessageText>
          <m:ResponseCode>ErrorServerBusy</m:ResponseCode>
          <m:MessageXml><t:Value Name="BackOffMilliseconds">29845</t:Value></m:MessageXml>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        match check_for_fault(body) {
            Err(EwsError::Soap { code, back_off, .. }) => {
                assert_eq!(code, "ErrorServerBusy");
                assert_eq!(back_off, Some(std::time::Duration::from_millis(29845)));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn detects_response_message_error_class() {
        let body = r#"<?xml version="1.0"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:FindItemResponse>
      <m:ResponseMessages>
        <m:FindItemResponseMessage ResponseClass="Error">
          <m:MessageText>Access is denied.</m:MessageText>
          <m:ResponseCode>ErrorAccessDenied</m:ResponseCode>
        </m:FindItemResponseMessage>
      </m:ResponseMessages>
    </m:FindItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        let err = check_for_fault(body).unwrap_err();
        match err {
            EwsError::Soap { code, message, .. } => {
                assert_eq!(code, "ErrorAccessDenied");
                assert_eq!(message, "Access is denied.");
            }
            other => panic!("expected Soap error, got {other:?}"),
        }
    }

    #[test]
    fn detects_top_level_response_error_class_findpeople_style() {
        // FindPeople doesn't wrap its response in ResponseMessages —
        // the ResponseClass attribute lives on the outer
        // `<FindPeopleResponse>` tag. Without this branch the
        // caller saw `Ok([])` for an ErrorInvalidOperation against
        // an on-prem Exchange that didn't recognise the
        // `directory` distinguished folder. Real wire body from
        // mail.hs-anhalt.de (Exchange 2019 CU14), reduced.
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">
  <s:Body>
    <FindPeopleResponse ResponseClass="Error"
                        xmlns="http://schemas.microsoft.com/exchange/services/2006/messages">
      <MessageText>Der Distinguished Name des Ordners wurde nicht erkannt.</MessageText>
      <ResponseCode>ErrorInvalidOperation</ResponseCode>
      <DescriptiveLinkKey>0</DescriptiveLinkKey>
      <TotalNumberOfPeopleInView>0</TotalNumberOfPeopleInView>
    </FindPeopleResponse>
  </s:Body>
</s:Envelope>"#;
        let err = check_for_fault(body).unwrap_err();
        match err {
            EwsError::Soap { code, message, .. } => {
                assert_eq!(code, "ErrorInvalidOperation");
                assert!(message.contains("Distinguished Name"));
            }
            other => panic!("expected Soap error, got {other:?}"),
        }
    }

    #[test]
    fn get_recurring_master_uses_recurring_master_item_id_form() {
        let body = get_recurring_master("OCCURRENCE-ID", Some("OCK"));
        assert!(body.contains("GetItem"));
        assert!(body.contains("<t:BaseShape>IdOnly</t:BaseShape>"));
        assert!(body.contains(r#"OccurrenceId="OCCURRENCE-ID""#));
        assert!(body.contains(r#"ChangeKey="OCK""#));
        // Should NOT use a plain ItemId — the special form is what
        // tells EWS "give me the master, not this occurrence".
        assert!(!body.contains("<t:ItemId"));
    }

    #[test]
    fn create_calendar_item_pins_parent_folder() {
        let body = create_calendar_item(
            "FOLDER-ID",
            Some("FK"),
            "<t:CalendarItem><t:Subject>Lunch</t:Subject></t:CalendarItem>",
            false,
        );
        assert!(body.contains("CreateItem"));
        assert!(body.contains(r#"SendMeetingInvitations="SendToNone""#));
        assert!(body.contains(r#"Id="FOLDER-ID""#));
        assert!(body.contains(r#"ChangeKey="FK""#));
        assert!(body.contains("<t:Subject>Lunch</t:Subject>"));
    }

    #[test]
    fn an_item_is_looked_for_by_its_key_in_its_own_folder() {
        let body = find_item_by_key("FOLDER-ID", Some("FK"), "k&1");
        assert!(body.contains(r#"<m:FindItem Traversal="Shallow">"#));
        assert!(body.contains("<t:BaseShape>IdOnly</t:BaseShape>"));
        assert!(body.contains(r#"PropertyName="AperioKey""#));
        assert!(body.contains(r#"<t:Constant Value="k&amp;1"/>"#));
        assert!(body.contains(r#"<t:FolderId Id="FOLDER-ID" ChangeKey="FK"/>"#));
        assert!(!find_item_by_key("FOLDER-ID", None, "k").contains("ChangeKey"));
    }

    #[test]
    fn update_calendar_item_wraps_set_and_delete_fields() {
        let body = update_calendar_item(
            "ITEM-ID",
            Some("IK"),
            "<t:SetItemField><t:FieldURI FieldURI=\"item:Subject\"/></t:SetItemField>",
            "<t:DeleteItemField><t:FieldURI FieldURI=\"item:ReminderIsSet\"/></t:DeleteItemField>",
            false,
        );
        assert!(body.contains("UpdateItem"));
        assert!(body.contains(r#"ConflictResolution="NeverOverwrite""#));
        assert!(body.contains(r#"Id="ITEM-ID""#));
        assert!(body.contains(r#"ChangeKey="IK""#));
        assert!(body.contains("SetItemField"));
        assert!(body.contains("DeleteItemField"));
        // Without a version there is none to hold it against.
        let body = update_calendar_item("ITEM-ID", None, "", "", false);
        assert!(body.contains(r#"ConflictResolution="AlwaysOverwrite""#));
    }

    #[test]
    fn delete_calendar_item_uses_move_to_deleted_items() {
        let body = delete_calendar_item("ITEM-ID", Some("IK"), false);
        assert!(body.contains("DeleteItem"));
        assert!(body.contains(r#"DeleteType="MoveToDeletedItems""#));
        assert!(body.contains(r#"Id="ITEM-ID""#));
        assert!(body.contains(r#"ChangeKey="IK""#));
    }

    #[test]
    fn delete_task_item_requires_affected_task_occurrences() {
        let body = delete_task_item("TID", Some("TCK"));
        assert!(body.contains("DeleteItem"));
        assert!(body.contains(r#"DeleteType="MoveToDeletedItems""#));
        // EWS rejects a task delete without this: ErrorAffectedTaskOccurrencesRequired.
        assert!(body.contains(r#"AffectedTaskOccurrences="AllOccurrences""#));
        assert!(body.contains(r#"Id="TID""#));
        assert!(body.contains(r#"ChangeKey="TCK""#));
        // A task isn't a meeting — the calendar-only cancellation attribute is gone.
        assert!(!body.contains("SendMeetingCancellations"));
    }

    #[test]
    fn send_flag_selects_the_meeting_disposition() {
        // Opt-in → Exchange emails attendees (and saves a copy).
        assert!(create_calendar_item("F", None, "<t:CalendarItem/>", true)
            .contains(r#"SendMeetingInvitations="SendToAllAndSaveCopy""#));
        assert!(update_calendar_item("I", None, "", "", true)
            .contains(r#"SendMeetingInvitationsOrCancellations="SendToAllAndSaveCopy""#));
        assert!(delete_calendar_item("I", None, true)
            .contains(r#"SendMeetingCancellations="SendToAllAndSaveCopy""#));
        // Opt-out → silent store, no mail leaves the server.
        assert!(create_calendar_item("F", None, "<t:CalendarItem/>", false)
            .contains(r#"SendMeetingInvitations="SendToNone""#));
    }

    #[test]
    fn get_user_availability_carries_mailboxes_window_and_detailed_view() {
        let body = get_user_availability(
            &["alice@example.com", "bob@example.com"],
            "2026-06-01T00:00:00Z".parse().unwrap(),
            "2026-06-02T00:00:00Z".parse().unwrap(),
        );
        assert!(body.contains("GetUserAvailabilityRequest"));
        // One MailboxData per requested address.
        assert!(body.contains("<t:Address>alice@example.com</t:Address>"));
        assert!(body.contains("<t:Address>bob@example.com</t:Address>"));
        // The window goes out naive (no trailing Z) — the request's
        // zero-bias TimeZone makes those times UTC.
        assert!(body.contains("<t:StartTime>2026-06-01T00:00:00</t:StartTime>"));
        assert!(body.contains("<t:EndTime>2026-06-02T00:00:00</t:EndTime>"));
        // Detailed view → per-event CalendarEventArray in the response.
        assert!(body.contains("<t:RequestedView>Detailed</t:RequestedView>"));
    }

    #[test]
    fn respond_to_meeting_builds_the_response_object() {
        // Accept + send → AcceptItem with SendAndSaveCopy.
        let accept = respond_to_meeting("ITEM-ID", Some("CK"), "AcceptItem", true);
        assert!(accept.contains("CreateItem"));
        assert!(accept.contains(r#"MessageDisposition="SendAndSaveCopy""#));
        assert!(accept.contains("<t:AcceptItem>"));
        assert!(accept.contains(r#"<t:ReferenceItemId Id="ITEM-ID" ChangeKey="CK"/>"#));
        // Decline + no-send → DeclineItem with SaveOnly (silent).
        let decline = respond_to_meeting("I", None, "DeclineItem", false);
        assert!(decline.contains("<t:DeclineItem>"));
        assert!(decline.contains(r#"MessageDisposition="SaveOnly""#));
    }

    #[test]
    fn a_move_names_the_folder_without_its_change_key() {
        let body = move_item("ITEM&1", "FOLDER<2");
        assert!(body.contains("<m:MoveItem>"));
        assert!(body.contains(
            r#"<m:ToFolderId>
        <t:FolderId Id="FOLDER&lt;2"/>
      </m:ToFolderId>"#
        ));
        assert!(body.contains(r#"<t:ItemId Id="ITEM&amp;1"/>"#));
        let parent = get_item_parent_folder("ITEM&1");
        assert!(parent.contains(r#"FieldURI="item:ParentFolderId""#));
        assert!(parent.contains(r#"<t:ItemId Id="ITEM&amp;1"/>"#));
    }

    #[test]
    fn update_folder_displayname_escapes_xml_in_name() {
        let body = update_folder_displayname("FID", Some("FK"), "Work & Play");
        assert!(body.contains("UpdateFolder"));
        assert!(body.contains(r#"FieldURI="folder:DisplayName""#));
        assert!(body.contains("Work &amp; Play"));
        assert!(body.contains(r#"Id="FID""#));
    }

    /// The occurrence probe asks for the slot an exception fills, not only
    /// where it now starts: an exception moved far from its slot is matched by
    /// its `OriginalStart`.
    #[test]
    fn the_occurrence_probe_asks_for_the_original_start() {
        let body = get_occurrence_item("MASTER", Some("CK"), 3);
        assert!(body.contains(r#"FieldURI="calendar:Start""#), "{body}");
        assert!(
            body.contains(r#"FieldURI="calendar:OriginalStart""#),
            "{body}"
        );
        assert!(body.contains(r#"InstanceIndex="3""#), "{body}");
    }

    /// Decision 58a: what a changed occurrence OWNS has to be asked for. The
    /// bug that hid here for a year was a shape that never mentioned the
    /// location, the reminder or the all-day flag — so the parser could not
    /// read them, and the row could only inherit the series'.
    #[test]
    fn the_occurrence_request_asks_for_what_it_owns() {
        let body = get_exception_items(&[("OCC".into(), Some("OCK".into()))]);
        for field in [
            "item:Subject",
            "item:Body",
            "item:DateTimeCreated",
            "item:LastModifiedTime",
            "item:ReminderIsSet",
            "item:ReminderMinutesBeforeStart",
            "calendar:Location",
            "calendar:Start",
            "calendar:End",
            "calendar:IsAllDayEvent",
            "calendar:OriginalStart",
        ] {
            assert!(
                body.contains(&format!(r#"FieldURI="{field}""#)),
                "{field} must be asked for: {body}"
            );
        }
        // And none of the series machinery an occurrence cannot carry.
        for absent in [
            "calendar:Recurrence",
            "calendar:ModifiedOccurrences",
            "calendar:DeletedOccurrences",
            "calendar:StartTimeZone",
        ] {
            assert!(
                !body.contains(&format!(r#"FieldURI="{absent}""#)),
                "{absent} has no place in an occurrence request: {body}"
            );
        }
        assert!(
            body.contains(r#"<t:ItemId Id="OCC" ChangeKey="OCK"/>"#),
            "{body}"
        );
    }

    /// The detail shape every master goes through is also the one part 2 reads
    /// its "before" from, so a field it does not ask for would make "clear the
    /// location" and "remove the last reminder" into silent no-ops.
    #[test]
    fn the_detail_request_asks_for_what_a_write_compares() {
        let body = get_calendar_items_with_recurrence(&[("M".into(), None)]);
        for field in [
            "calendar:Location",
            "calendar:IsAllDayEvent",
            "item:ReminderIsSet",
            "item:ReminderMinutesBeforeStart",
            "item:DateTimeCreated",
            "item:LastModifiedTime",
        ] {
            assert!(
                body.contains(&format!(r#"FieldURI="{field}""#)),
                "{field} must be asked for: {body}"
            );
        }
    }

    /// The iCalendar UID rides the detail read, which GetItem answers (live
    /// rounds ICS, ICS-3, ICS-4), so an import can find what is already here.
    #[test]
    fn the_detail_request_asks_for_the_uid() {
        let body = get_calendar_items_with_recurrence(&[("M".into(), None)]);
        assert!(body.contains(r#"FieldURI="calendar:UID""#), "{body}");
    }

    /// Both requests that fill the item cache ask for the end zone as well as
    /// the start zone: without the end zone a series created without one reads
    /// as Abidjan (43b).
    #[test]
    fn item_requests_ask_for_both_zone_fields() {
        let sync = sync_folder_items("FID", None, None, 100);
        let detail = get_calendar_items_with_recurrence(&[("IID".into(), None)]);
        for (name, body) in [("SyncFolderItems", &sync), ("GetItem", &detail)] {
            for field in ["calendar:StartTimeZone", "calendar:EndTimeZone"] {
                assert!(
                    body.contains(&format!(r#"FieldURI="{field}""#)),
                    "{name} asks for {field}: {body}"
                );
            }
        }
    }

    #[test]
    fn check_for_fault_passes_on_success_response() {
        let body = r#"<?xml version="1.0"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:FindFolderResponse>
      <m:ResponseMessages>
        <m:FindFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
        </m:FindFolderResponseMessage>
      </m:ResponseMessages>
    </m:FindFolderResponse>
  </soap:Body>
</soap:Envelope>"#;
        assert!(check_for_fault(body).is_ok());
    }
}
