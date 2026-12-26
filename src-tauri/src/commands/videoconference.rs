//! The meetings on an event, for the event editor (DESIGN.md §11): the desktop's side
//! of [`host_core::event_meetings`], which holds the rules.

use cal_core::Event;
use host_core::event_meetings::{
    AdoptMeetingRequest, AttachMeetingRequest, AttachedMeeting, EventMeetingInspection,
    EventMeetings, MeetingEvent, MeetingToo,
};
use host_core::meetings::EventMeeting;
use tauri::AppHandle;

use super::reads::read_host;
use super::writes::event_writes;
use super::CommandResult;

pub(super) fn meetings(app: &AppHandle) -> EventMeetings<'_> {
    EventMeetings {
        reads: read_host(app),
        writes: event_writes(app),
    }
}

#[tauri::command]
pub async fn attach_meeting(
    app: AppHandle,
    request: AttachMeetingRequest,
) -> CommandResult<AttachedMeeting> {
    Ok(meetings(&app).attach(request).await?)
}

#[tauri::command]
pub async fn inspect_event_meeting(
    app: AppHandle,
    request: MeetingEvent,
) -> CommandResult<EventMeetingInspection> {
    Ok(meetings(&app).inspect(request).await?)
}

#[tauri::command]
pub fn adopt_meeting(app: AppHandle, request: AdoptMeetingRequest) -> CommandResult<EventMeeting> {
    Ok(meetings(&app).adopt(request)?)
}

/// Whether to ask about the meeting before its event is deleted.
#[tauri::command]
pub fn meeting_before_deletion(
    app: AppHandle,
    request: MeetingEvent,
) -> CommandResult<Option<MeetingToo>> {
    Ok(meetings(&app).before_deletion(&request)?)
}

#[tauri::command]
pub async fn detach_meeting(app: AppHandle, request: MeetingEvent) -> CommandResult<Vec<Event>> {
    Ok(meetings(&app).detach(request).await?)
}
