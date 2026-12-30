//! Whether something stands that Aperio created under a name of its own.
//!
//! The key of a create is the UID, and so the name of the resource: where the answer to its
//! PUT was lost, that resource is asked for.

use reqwest::{header::HeaderMap, Client, StatusCode};
use url::Url;
use uuid::Uuid;

use crate::config::Credentials;
use crate::error::{CaldavError, CaldavResult};
use crate::events::get_as;
use crate::http::{expect_write, SendRetrying};

/// What a resource holds: how it is asked for, and what its text begins with.
#[derive(Clone, Copy)]
pub(crate) enum Holds {
    Calendar,
    Card,
}

impl Holds {
    pub(crate) fn mime(self) -> &'static str {
        match self {
            Self::Calendar => "text/calendar",
            Self::Card => "text/vcard",
        }
    }

    fn beginning(self) -> &'static str {
        match self {
            Self::Calendar => "BEGIN:VCALENDAR",
            Self::Card => "BEGIN:VCARD",
        }
    }
}

/// The UID of something new that no file gave one: its key, or a UUID drawn here.
pub(crate) fn minted_uid(key: Option<&str>) -> String {
    let name = key
        .and_then(|key| Uuid::parse_str(key).ok())
        .unwrap_or_else(Uuid::new_v4);
    format!("{name}@aperio")
}

/// PUT `body` as the new resource `resource`, which nobody but Aperio names, and its ETag where
/// the answer tells that.
pub(crate) async fn put_new(
    client: &Client,
    resource: &Url,
    holds: Holds,
    headers: HeaderMap,
    body: String,
    credentials: &Credentials,
) -> CaldavResult<Option<String>> {
    let put = async {
        let request = client.put(resource.clone()).headers(headers).body(body);
        let answer = request.send_write().await?;
        // A replay answered 412 under `If-None-Match: *`: the resource exists, made by the
        // first attempt. Its ETag is unknown until the next read.
        if answer.replayed && answer.response.status() == StatusCode::PRECONDITION_FAILED {
            return Ok(None);
        }
        expect_write(&answer.settled(resource.as_str()).await?)
    };
    match put.await {
        Ok(etag) => Ok(etag),
        Err(err) => stands_after_all(client, resource, holds, credentials, err)
            .await
            .map(|()| None),
    }
}

/// The resource, and its UID, that was created under `key`: asked for by the name `resource`
/// gives it. `None`: there is none, never made or deleted since.
pub(crate) async fn created_under(
    client: &Client,
    key: &str,
    resource: impl Fn(&str) -> CaldavResult<Url>,
    holds: Holds,
    credentials: &Credentials,
) -> CaldavResult<Option<(Url, String)>> {
    let uid = minted_uid(Some(key));
    let resource = resource(&uid)?;
    let stands = resource_stands(client, &resource, holds, credentials).await?;
    Ok(stands.then_some((resource, uid)))
}

/// Whether what a create was to write stands though its PUT ended as `err`. Where that
/// leaves it open — the answer was lost, the server failed, or it says that
/// one is there (a 412) —, its resource, which nobody but Aperio names, is
/// asked for once. Not there, the create ends as `err`; not to be asked, it may
/// stand.
pub(crate) async fn stands_after_all(
    client: &Client,
    resource: &Url,
    holds: Holds,
    credentials: &Credentials,
    err: CaldavError,
) -> CaldavResult<()> {
    let there_already = match &err {
        CaldavError::Http { status: 412, .. } => true,
        CaldavError::Network(_)
        | CaldavError::Http {
            status: 500..=599, ..
        } => false,
        _ => return Err(err),
    };
    match resource_stands(client, resource, holds, credentials).await {
        Ok(true) => {
            tracing::info!("a create without a clear answer was saved: its resource stands");
            Ok(())
        }
        Ok(false) => Err(err),
        Err(asked) if there_already => Err(CaldavError::Network(format!(
            "the server says that '{resource}' is there, and it could not be read ({asked}); \
             it may have been saved"
        ))),
        Err(_) => Err(err),
    }
}

/// Whether `resource` is there. What answers with something else in it (a proxy's own
/// page) says neither.
pub(crate) async fn resource_stands(
    client: &Client,
    resource: &Url,
    holds: Holds,
    credentials: &Credentials,
) -> CaldavResult<bool> {
    match get_as(client, resource, holds.mime(), credentials).await {
        Ok((body, _)) if body.contains(holds.beginning()) => Ok(true),
        Ok(_) => Err(CaldavError::Protocol(format!(
            "'{resource}' was answered without a {} in it",
            holds.beginning()
        ))),
        Err(CaldavError::Http {
            status: 404 | 410, ..
        }) => Ok(false),
        Err(err) => Err(err),
    }
}
