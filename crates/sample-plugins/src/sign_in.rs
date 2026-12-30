//! A sign-in in the browser, as a phone asks for it: the page first, then what came back.

use plugin_sdk::{verify_oauth_state, AuthFailure};
use serde_json::{json, Value};

/// Says where `provider` signs in. What comes back is only looked at: nobody is there to hand
/// out tokens.
pub(crate) fn answer(provider: &str, args: &str) -> Result<Vec<u8>, AuthFailure> {
    let args: Value = serde_json::from_str(args).map_err(|err| err.to_string())?;
    let said = |key: &str| args[key].as_str().unwrap_or_default();
    match said("phase") {
        "authorize" => {
            let encoded = |text: &str| text.replace(':', "%3A").replace('/', "%2F");
            // A registration of the user's own may read the directory of an organisation.
            let scope = match said("client_source") {
                "builtin" => "calendar",
                _ => "calendar+directory",
            };
            let page = format!(
                "https://{provider}.example.invalid/authorize?client_id={}&redirect_uri={}\
                 &scope={scope}&state=AAAA",
                encoded(said("client_id")),
                encoded(said("redirect_uri")),
            );
            let page = json!({
                "authorize_url": page, "pkce_verifier": "v".repeat(43), "state": "AAAA",
            });
            Ok(page.to_string().into_bytes())
        }
        "exchange" => {
            verify_oauth_state(args["state"].as_str(), args["returned_state"].as_str())?;
            Err("nobody hands out tokens here".into())
        }
        other => Err(format!("a sample opens no browser ({other})").into()),
    }
}
