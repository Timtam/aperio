//! The libraries an app is built from, with their licences: what its build script wrote
//! (`crates/licence-list`), for the page "Über Aperio".

use serde::{Deserialize, Serialize};

/// The list an app brings along.
#[derive(Debug, Default)]
pub struct Licences {
    rows: Vec<LibraryRow>,
    /// Of each row.
    texts: Vec<String>,
}

/// A library in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct LibraryRow {
    /// Its name, with its version where somebody knows it.
    pub title: String,
    /// The name of its licence, as its maker says it.
    pub licence: String,
    /// The page where its source is.
    pub source: Option<String>,
}

impl Licences {
    /// Reads what the build wrote, in the order of the names. Empty for anything else.
    pub fn read(written: &str) -> Self {
        #[derive(Default, Deserialize)]
        struct Written {
            libraries: Vec<Library>,
            texts: Vec<String>,
        }
        #[derive(Deserialize)]
        struct Library {
            name: String,
            version: String,
            licence: String,
            source: Option<String>,
            texts: Vec<usize>,
        }
        let mut written: Written = serde_json::from_str(written).unwrap_or_default();
        written
            .libraries
            .sort_by_cached_key(|it| it.name.to_lowercase());
        let rows = written.libraries.into_iter().map(|it| {
            let texts = it.texts.iter().filter_map(|at| written.texts.get(*at));
            let texts: Vec<&str> = texts.map(String::as_str).collect();
            let row = LibraryRow {
                title: format!("{} {}", it.name, it.version).trim_end().to_owned(),
                licence: it.licence,
                source: it.source,
            };
            (row, texts.join("\n\n"))
        });
        let (rows, texts) = rows.unzip();
        Self { rows, texts }
    }

    pub fn libraries(&self) -> &[LibraryRow] {
        &self.rows
    }

    /// The whole text a library comes with, by its place in the list.
    pub fn text(&self, at: usize) -> Option<String> {
        self.texts.get(at).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list that cannot be read is an empty one: it is no reason for an app not to start.
    #[test]
    fn a_list_that_does_not_read_is_empty() {
        for written in ["", "{}", "[1]"] {
            let read = Licences::read(written);
            assert_eq!(
                (read.libraries(), read.text(0)),
                (&[][..], None),
                "{written}"
            );
        }
    }
}
