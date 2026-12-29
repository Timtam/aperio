//! Color types for calendars, task lists, and color labels.
//!
//! See `DESIGN.md` section 6.5 (container colors) and section 8
//! (global color labels).

use serde::{Deserialize, Serialize};

/// Container color for calendars and task lists.
///
/// `source` distinguishes provider-supplied colors from user overrides —
/// relevant for writing changes back to the provider's API (section 6.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContainerColor {
    /// Hex color value including the leading `#`, e.g. `#4285f4`.
    pub hex: String,
    pub source: ColorSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ColorSource {
    /// Delivered by the provider via its API.
    Native,
    /// Overridden by the user inside the app.
    Custom,
}

impl ContainerColor {
    pub fn native(hex: impl Into<String>) -> Self {
        Self {
            hex: hex.into(),
            source: ColorSource::Native,
        }
    }

    pub fn custom(hex: impl Into<String>) -> Self {
        Self {
            hex: hex.into(),
            source: ColorSource::Custom,
        }
    }
}

/// The colour somebody typed, as it is kept: `#rrggbb`. The `#` may be left out, and three
/// digits stand for two of each.
pub fn hex_typed(text: &str) -> Option<String> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let digits: String = match digits.len() {
        6 => digits.to_owned(),
        3 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        _ => return None,
    };
    Some(format!("#{}", digits.to_ascii_lowercase()))
}

/// Stable reference to a global color label (section 8).
///
/// ts-rs prints "failed to parse serde attribute" for the `transparent`
/// below and ignores it. Harmless here and checked: a newtype over one
/// unnamed field generates `type ColorLabelId = string` either way, which
/// is exactly what transparent means.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ColorLabelId(pub String);

impl ColorLabelId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Full color-label record (section 8).
///
/// Labels exist app-wide: any event or task can reference one through
/// its `color_label` field. The label's `hex` overrides the container's
/// color when rendering — see `DESIGN.md` section 8.2 for the priority
/// rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ColorLabel {
    pub id: ColorLabelId,
    pub name: String,
    /// Hex color value including the leading `#`, e.g. `#e53935`.
    pub hex: String,
    /// `true` for an *ad-hoc* one-off color created via the custom-color
    /// picker (its `name` is just the hex). Ad-hoc labels are hidden from
    /// the palette-management UI and deduplicated by hex, but otherwise
    /// resolve exactly like a named label. `#[serde(default)]` keeps older
    /// sync payloads (which lack the field) deserialising to a named label.
    #[serde(default)]
    pub ad_hoc: bool,
}

/// The colours there are to draw an event, a task, a calendar or a list in (DESIGN §8.2).
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", default)]
pub struct ColorSources {
    /// Its own label.
    pub label: Option<ColorLabelId>,
    /// What its provider gave it.
    pub native: Option<String>,
    /// That of the section a task is in: moved to another one, it takes that one's.
    pub section: Option<String>,
    /// The label of the calendar or list it is in, and what that one's provider gave it.
    pub container_label: Option<ColorLabelId>,
    pub container_native: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ShownColor {
    /// `None` where nothing gives it one.
    pub hex: Option<String>,
    /// Of its own label: said along with it, so that the colour is not the only sign.
    /// What it takes from where it is in only groups.
    pub label_name: Option<String>,
}

/// The colour something is drawn in: the first it has of `sources`. A label counts with
/// the colour it has now, and one that is gone not at all.
pub fn shown_color(sources: &ColorSources, labels: &[ColorLabel]) -> ShownColor {
    let label = |id: &Option<ColorLabelId>| {
        let id = id.as_ref()?;
        labels.iter().find(|label| label.id == *id)
    };
    let own = label(&sources.label);
    let hex = |label: &ColorLabel| label.hex.clone();
    ShownColor {
        hex: own
            .map(hex)
            .or_else(|| sources.native.clone())
            .or_else(|| sources.section.clone())
            .or_else(|| label(&sources.container_label).map(hex))
            .or_else(|| sources.container_native.clone()),
        label_name: own.map(|label| label.name.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_colour_is_kept_with_its_mark_and_in_small_letters() {
        assert_eq!(hex_typed(" #A1b2C3 ").as_deref(), Some("#a1b2c3"));
        assert_eq!(hex_typed("a1b2c3").as_deref(), Some("#a1b2c3"));
        assert_eq!(hex_typed("#36C").as_deref(), Some("#3366cc"));
        for no_colour in [
            "", "#", "#a1b2c", "#a1b2c3d", "##a1b2c", "#a1b2cg", "#ä1b2c",
        ] {
            assert_eq!(hex_typed(no_colour), None, "{no_colour}");
        }
    }

    #[test]
    fn the_first_colour_there_is_counts_and_only_the_own_label_is_named() {
        let label = |id: &str, hex: &str| ColorLabel {
            id: ColorLabelId::new(id),
            name: format!("the label {id}"),
            hex: hex.into(),
            ad_hoc: false,
        };
        let labels = [label("own", "#1"), label("bound", "#4")];
        let mut sources = ColorSources {
            label: Some(ColorLabelId::new("own")),
            native: Some("#2".into()),
            section: Some("#3".into()),
            container_label: Some(ColorLabelId::new("bound")),
            container_native: Some("#5".into()),
        };
        let mut shown = Vec::new();
        for falls_away in [
            // Somebody deleted it.
            |of: &mut ColorSources| of.label = Some(ColorLabelId::new("gone")),
            |of: &mut ColorSources| of.native = None,
            |of: &mut ColorSources| of.section = None,
            |of: &mut ColorSources| of.container_label = Some(ColorLabelId::new("gone")),
            |of: &mut ColorSources| of.container_native = None,
            |_: &mut ColorSources| (),
        ] {
            shown.push(shown_color(&sources, &labels));
            falls_away(&mut sources);
        }
        let named = shown.iter().map(|it| it.label_name.as_deref());
        let named: Vec<_> = named.collect();
        assert_eq!(named, [Some("the label own"), None, None, None, None, None]);
        let hex: Vec<_> = shown.iter().map(|it| it.hex.as_deref()).collect();
        let first = [Some("#1"), Some("#2"), Some("#3"), Some("#4"), Some("#5")];
        assert_eq!(hex[..5], first);
        assert_eq!(hex[5], None);
    }
}
