//! What the page "Über Aperio" shows.

use cal_core::licences::LibraryRow;
use serde::Serialize;

use crate::call::host_calls;
use crate::{Host, HostError};

/// The core of an app, and what else the app is built from.
#[derive(Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct About {
    /// The version of the core. The app knows its own.
    pub core: &'static str,
    /// The libraries, by their names.
    pub libraries: Vec<LibraryRow>,
}

host_calls! { AboutCalls, host;
    Read about() -> About = Ok::<_, HostError>(host.about());
    /// The licence the library at this place of the list comes with.
    Read library_licence(at: usize) -> Option<String> = Ok::<_, HostError>(host.licences().text(at));
}

impl Host {
    fn about(&self) -> About {
        About {
            core: cal_core::VERSION,
            libraries: self.licences().libraries().to_vec(),
        }
    }
}
