//! What a frontend asks the host for, by name.
//!
//! A frontend that is not Rust reaches the host through a binding, and a
//! binding is one function here: a call's name and its arguments as a JSON
//! object in, its answer as JSON out ([`Host::call`]). Which calls there are
//! stands in the tables of [`crate::calls`] and nowhere else: what each takes,
//! what it answers, and the lane it goes in. `shared/generated/HostCalls.ts`
//! is generated from them, so TypeScript calls the host by the types Rust
//! gives it.
//!
//! The rules a view asks while it draws are not here: they need no host and
//! cannot wait (`cal_core::rule_call`).

use std::future::Future;
use std::pin::Pin;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::{Host, HostError, HostResult};

/// Which other calls one waits for, for a frontend that has to bring them onto
/// threads of its own. Calls of different lanes never wait for each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallLane {
    /// Reads what this device holds, the cache and the local store. Side by
    /// side; never asks a provider.
    Read,
    /// A change this device keeps by itself. One after another in the order
    /// they were sent, and each is done in no time.
    Write,
    /// A change that may go to a provider, and takes until that answered. Side
    /// by side, so a caller awaits one before it sends another that builds on
    /// it. It has to be seen through, also where the app is left meanwhile.
    Send,
    /// Reads that ask a provider live and take seconds on a slow network. Side
    /// by side: nobody waits for one that is not looked at any more.
    Lookup,
    /// Sync rounds, sign-ins and everything else that may take long. One after
    /// another: two sync rounds exclude each other anyway.
    Slow,
    /// The reminder scans, which read every account. One after another.
    Reminders,
    /// Waits for the person to answer a prompt of the operating system.
    Prompt,
    /// Everything short that goes nowhere: settings, logs, sounds, and what
    /// only starts a refresh. One after another.
    Short,
}

/// A call's answer as JSON, once it is there.
pub(crate) type Answering<'a> = Pin<Box<dyn Future<Output = HostResult<String>> + Send + 'a>>;

/// One line of a table.
pub(crate) struct Call {
    pub name: &'static str,
    pub lane: CallLane,
    pub run: for<'a> fn(&'a Host, &'a str) -> Answering<'a>,
}

/// What a frontend gets back, whatever became of its call: one of the two.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum HostAnswer<T> {
    Ok(T),
    Error(HostError),
}

/// What one call takes and answers, for TypeScript.
#[cfg(feature = "ts-export")]
#[derive(ts_rs::TS)]
#[ts(export)]
#[allow(dead_code)]
pub struct CallShape<Arguments, Answer> {
    arguments: Arguments,
    answer: Answer,
}

/// Stands for `T` written out where it is used, instead of a type of its own:
/// what a call takes has no name but the call's.
#[cfg(feature = "ts-export")]
pub struct WrittenOut<T>(std::marker::PhantomData<T>);

#[cfg(feature = "ts-export")]
impl<T: ts_rs::TS> ts_rs::TS for WrittenOut<T> {
    type WithoutGenerics = Self;
    type OptionInnerType = Self;

    fn name(cfg: &ts_rs::Config) -> String {
        T::inline(cfg)
    }

    fn inline(cfg: &ts_rs::Config) -> String {
        T::inline(cfg)
    }

    fn visit_dependencies(visitor: &mut impl ts_rs::TypeVisitor)
    where
        Self: 'static,
    {
        T::visit_dependencies(visitor);
    }

    fn visit_generics(visitor: &mut impl ts_rs::TypeVisitor)
    where
        Self: 'static,
    {
        T::visit_dependencies(visitor);
        T::visit_generics(visitor);
    }
}

/// One table of calls: `/// what it does`, its lane, `name(arguments) ->
/// answer = body;`. The body is what `host` does for it, a `Result` whose error
/// becomes a [`HostError`], and may await. An argument that is an `Option` may
/// be left out by the caller.
macro_rules! host_calls {
    ($table:ident, $host:ident; $(
        $(#[doc = $doc:literal])*
        $lane:ident $name:ident($($argument:ident: $type:ty),* $(,)?) -> $answer:ty = $body:expr;
    )*) => {
        /// What each call takes, by its name.
        mod arguments {
            #[allow(unused_imports)]
            use super::*;
            $(
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                #[cfg_attr(
                    feature = "ts-export",
                    derive(ts_rs::TS),
                    ts(optional_fields = nullable)
                )]
                #[allow(non_camel_case_types)]
                pub struct $name { $(pub $argument: $type,)* }
            )*
        }

        pub(crate) const CALLS: &[$crate::call::Call] = &[$(
            $crate::call::Call {
                name: stringify!($name),
                lane: $crate::call::CallLane::$lane,
                run: |$host, arguments| Box::pin(async move {
                    let arguments::$name { $($argument,)* } =
                        $crate::call::read(stringify!($name), arguments)?;
                    let _ = $host;
                    let answer: $answer = $body?;
                    $crate::call::write(&answer)
                }),
            },
        )*];

        #[cfg(feature = "ts-export")]
        #[derive(ts_rs::TS)]
        #[ts(export)]
        #[allow(dead_code)]
        pub struct $table {
            $(
                $(#[doc = $doc])*
                $name: $crate::call::CallShape<
                    $crate::call::WrittenOut<arguments::$name>,
                    $answer,
                >,
            )*
        }
    };
}
pub(crate) use host_calls;

/// A call's arguments; what it takes none for may come as an empty object.
pub(crate) fn read<T: DeserializeOwned>(name: &str, arguments: &str) -> HostResult<T> {
    serde_json::from_str(arguments)
        .map_err(|err| HostError::invalid(format!("{name} cannot read its arguments: {err}")))
}

pub(crate) fn write<T: Serialize>(answer: &T) -> HostResult<String> {
    serde_json::to_string(&HostAnswer::Ok(answer)).map_err(HostError::internal)
}

/// The call `name`, or `None` where a frontend is out of step with this host.
fn find(name: &str) -> Option<&'static Call> {
    crate::calls::TABLES
        .iter()
        .flat_map(|table| table.iter())
        .find(|call| call.name == name)
}

/// The lane the call `name` goes in.
pub fn lane_of(name: &str) -> CallLane {
    find(name).map_or(CallLane::Short, |call| call.lane)
}

impl Host {
    /// Do what the call `name` asks, with `arguments` as a JSON object. The
    /// answer is a [`HostAnswer`] as JSON; nothing else comes back, whatever
    /// went wrong, so a binding has no error of its own to translate.
    pub async fn call(&self, name: &str, arguments: &str) -> String {
        let answered = match find(name) {
            Some(call) => (call.run)(self, arguments).await,
            None => Err(HostError::new(
                "unsupported",
                format!("this host knows no call {name:?}"),
            )),
        };
        answered.unwrap_or_else(|err| {
            serde_json::to_string(&HostAnswer::<()>::Error(err)).expect("an error serializes")
        })
    }
}
