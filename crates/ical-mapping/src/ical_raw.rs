//! Raw iCalendar content lines, for the parts of a resource Aperio carries
//! through verbatim.
//!
//! A PUT replaces a whole resource, and the `icalendar` crate re-serialises
//! what it parsed: it reorders parameters, quotes a value only when it holds
//! a colon or a semicolon, and knows nothing of what Aperio does not model.
//! Properties that belong to someone else — the ORGANIZER and ATTENDEE lines
//! of a meeting above all — are therefore kept as the server's own text,
//! folding and line endings included, and spliced back in by position
//! (see `recurrence_id_lines` and `override_to_vevent` for the same rule).

use std::ops::Range;

/// One property of a component: where its text sits (the first physical line
/// to the end of its last continuation line, line ending included), its name,
/// its parameters and its value, unfolded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentLine {
    pub range: Range<usize>,
    /// Upper-cased.
    pub name: String,
    /// Names upper-cased, values without their surrounding quotes.
    pub params: Vec<(String, String)>,
    pub value: String,
}

impl ContentLine {
    /// The value of the parameter `name` (case-insensitive), if present.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// `vcal` with every VTIMEZONE of `body` it does not define yet, copied
/// verbatim in front of its first VEVENT, where RFC 5545 wants a zone: before
/// the components that name it. A zone `vcal` defines already keeps its own
/// definition, byte for byte. `body` may be a whole calendar or the
/// VTIMEZONE blocks alone.
pub fn with_missing_vtimezones(mut vcal: String, body: &str) -> String {
    let mut defined: Vec<String> = component_ranges(&vcal, "VTIMEZONE")
        .into_iter()
        .filter_map(|r| vtimezone_tzid(&vcal[r]))
        .collect();
    let mut missing = String::new();
    for range in component_ranges(body, "VTIMEZONE") {
        let Some(tzid) = vtimezone_tzid(&body[range.clone()]) else {
            continue;
        };
        if defined.contains(&tzid) {
            continue;
        }
        missing.push_str(&body[range]);
        defined.push(tzid);
    }
    if missing.is_empty() {
        return vcal;
    }
    if let Some(pos) = vcal.find("BEGIN:VEVENT") {
        vcal.insert_str(pos, &missing);
    }
    vcal
}

/// The TZID a VTIMEZONE block defines, unfolded. Only the component itself
/// carries one; its STANDARD and DAYLIGHT parts do not.
pub fn vtimezone_tzid(block: &str) -> Option<String> {
    let mut lines = block.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        // `get`, not slicing: a line of server text may hold a multi-byte
        // character across byte 4.
        let named_tzid = line
            .get(..4)
            .is_some_and(|n| n.eq_ignore_ascii_case("TZID"))
            && line
                .get(4..)
                .is_some_and(|rest| rest.starts_with([':', ';']));
        if !named_tzid {
            continue;
        }
        let (_, value) = line.split_once(':')?;
        let mut tzid = value.trim_end_matches(['\r', '\n']).to_string();
        while let Some(next) = lines.peek() {
            if !(next.starts_with(' ') || next.starts_with('\t')) {
                break;
            }
            tzid.push_str(next[1..].trim_end_matches(['\r', '\n']));
            lines.next();
        }
        return Some(tzid);
    }
    None
}

/// The properties of the VEVENT (or other component) that `block` holds,
/// never those of a component nested inside it: an ATTENDEE inside a VALARM
/// is the recipient of an email alarm, not a guest. BEGIN and END lines are
/// not properties.
pub fn component_lines(block: &str) -> Vec<ContentLine> {
    let mut out = Vec::new();
    let mut depth: usize = 0;
    for (range, unfolded) in logical_lines(block) {
        let Some((name, params, value)) = split_line(&unfolded) else {
            continue;
        };
        match name.as_str() {
            "BEGIN" => {
                depth += 1;
                continue;
            }
            "END" => {
                depth = depth.saturating_sub(1);
                continue;
            }
            _ => {}
        }
        if depth == 1 {
            out.push(ContentLine {
                range,
                name,
                params,
                value,
            });
        }
    }
    out
}

/// The byte ranges of the top-level `BEGIN:<name>` … `END:<name>` components
/// of a raw VCALENDAR body, each with its own line endings, in document order.
/// Sub-components (a VEVENT's VALARM, a VTIMEZONE's STANDARD) stay inside their
/// parent's range, because they have other names; asked of one VEVENT's text
/// for `VALARM`, it gives that event's alarms.
pub fn component_ranges(body: &str, name: &str) -> Vec<Range<usize>> {
    let begin = format!("BEGIN:{name}");
    let end = format!("END:{name}");
    let mut ranges = Vec::new();
    let mut start: Option<usize> = None;
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        // Match the PHYSICAL line, stripping only the trailing CR/LF — NOT leading
        // whitespace. RFC-5545 folds long values onto continuation lines prefixed
        // with a space/tab, so a real component boundary never has leading
        // whitespace; `line.trim()` would misread a folded "…\r\n BEGIN:VEVENT"
        // inside a DESCRIPTION as a boundary and corrupt the block.
        let marker = line.trim_end_matches(['\r', '\n']);
        if marker == begin {
            start = Some(offset);
        }
        offset += line.len();
        if marker == end {
            if let Some(from) = start.take() {
                ranges.push(from..offset);
            }
        }
    }
    ranges
}

/// Every logical line of `text`: the byte range of its physical lines and
/// its unfolded content without the line ending. A continuation line starts
/// with a space or a tab (RFC 5545 §3.1).
fn logical_lines(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    let mut offset = 0;
    for physical in text.split_inclusive('\n') {
        let start = offset;
        offset += physical.len();
        let content = physical.trim_end_matches(['\r', '\n']);
        let continued = physical.starts_with(' ') || physical.starts_with('\t');
        match out.last_mut() {
            Some((range, unfolded)) if continued => {
                range.end = offset;
                unfolded.push_str(&content[1..]);
            }
            _ => out.push((start..offset, content.to_string())),
        }
    }
    out
}

/// Every content line of `text`, BEGIN and END included, unfolded and split
/// into its name, parameters and value, at whatever depth it sits. A line
/// without a colon is left out.
pub fn all_lines(text: &str) -> Vec<(String, Vec<(String, String)>, String)> {
    logical_lines(text)
        .into_iter()
        .filter_map(|(_, unfolded)| split_line(&unfolded))
        .collect()
}

/// `NAME;PARAM=value;…:value` into its parts. The value starts after the
/// first colon outside double quotes; parameters split at semicolons outside
/// them. `None` for a line without a colon.
fn split_line(line: &str) -> Option<(String, Vec<(String, String)>, String)> {
    let mut in_quotes = false;
    let mut cuts = Vec::new();
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => cuts.push(i),
            ':' if !in_quotes => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let head = &line[..colon];
    let value = line[colon + 1..].to_string();
    let mut pieces = Vec::new();
    let mut from = 0;
    for cut in cuts {
        pieces.push(&head[from..cut]);
        from = cut + 1;
    }
    pieces.push(&head[from..]);
    let name = pieces[0].trim().to_ascii_uppercase();
    let params = pieces[1..]
        .iter()
        .filter_map(|p| p.split_once('='))
        .map(|(n, v)| {
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(v);
            (n.trim().to_ascii_uppercase(), v.to_string())
        })
        .collect();
    Some((name, params, value))
}

/// The line ending `block` uses: CRLF unless it has only bare LFs.
pub fn line_ending(block: &str) -> &'static str {
    if block.contains("\r\n") || !block.contains('\n') {
        "\r\n"
    } else {
        "\n"
    }
}

/// One content line's text as it reads, with its folding undone: the
/// continuation lines joined and their leading space dropped (RFC 5545 §3.1).
/// The inverse of [`fold`].
pub fn unfold(raw: &str) -> String {
    let mut out = String::new();
    for (index, physical) in raw.split_inclusive('\n').enumerate() {
        let content = physical.trim_end_matches(['\r', '\n']);
        if index == 0 {
            out.push_str(content);
        } else {
            out.push_str(content.get(1..).unwrap_or(""));
        }
    }
    out
}

/// `line` (without an ending) as physical lines of at most 75 octets each,
/// every one ending in `ending`; a continuation starts with a space. Never
/// splits a UTF-8 character (RFC 5545 §3.1).
pub fn fold(line: &str, ending: &str) -> String {
    let mut out = String::with_capacity(line.len() + line.len() / 70 * 3 + 2);
    let mut width = 0;
    let mut first = true;
    for c in line.chars() {
        let limit = if first { 75 } else { 74 };
        if width + c.len_utf8() > limit {
            out.push_str(ending);
            out.push(' ');
            width = 0;
            first = false;
        }
        out.push(c);
        width += c.len_utf8();
    }
    out.push_str(ending);
    out
}

/// A parameter value as RFC 5545 §3.2 wants it: in double quotes when it
/// holds a colon, a semicolon or a comma. A double quote cannot be written
/// inside one, so it becomes a single quote.
pub fn param_value(value: &str) -> String {
    let cleaned = value.replace('"', "'");
    if cleaned.contains([':', ';', ',']) {
        format!("\"{cleaned}\"")
    } else {
        cleaned
    }
}

/// `block` with `lines` inserted right after its head: the BEGIN line and,
/// for an override, its RECURRENCE-ID property. Properties must come before
/// any nested component (RFC 5545 §3.6.1).
pub fn insert_after_head(block: &str, lines: &str) -> String {
    if lines.is_empty() {
        return block.to_string();
    }
    let mut at = 0;
    for (index, (range, unfolded)) in logical_lines(block).into_iter().enumerate() {
        let name = unfolded
            .split([';', ':'])
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if index == 0 || name == "RECURRENCE-ID" {
            at = range.end;
            continue;
        }
        break;
    }
    format!("{}{}{}", &block[..at], lines, &block[at..])
}

/// `block` with `text` inserted right before its own closing `END:` line, so
/// a new sub-component (a VALARM) lands after the properties and inside the
/// component (RFC 5545 §3.6.1). The block's last physical line is its end.
pub fn insert_before_end(block: &str, text: &str) -> String {
    if text.is_empty() {
        return block.to_string();
    }
    let mut at = block.len();
    let mut offset = 0;
    for line in block.split_inclusive('\n') {
        let marker = line.trim_end_matches(['\r', '\n']);
        if marker.len() > 4 && marker[..4].eq_ignore_ascii_case("END:") {
            at = offset;
        }
        offset += line.len();
    }
    format!("{}{}{}", &block[..at], text, &block[at..])
}

/// `block` without the text in `drop`.
pub fn without_ranges(block: &str, drop: &[Range<usize>]) -> String {
    let mut sorted: Vec<&Range<usize>> = drop.iter().collect();
    sorted.sort_by_key(|r| r.start);
    let mut out = String::with_capacity(block.len());
    let mut from = 0;
    for range in sorted {
        if range.start >= from {
            out.push_str(&block[from..range.start]);
            from = range.end;
        }
    }
    out.push_str(&block[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = "BEGIN:VEVENT\r\n\
ATTENDEE;CN=Toni Barth;CUTYPE=INDIVIDUAL;PARTSTAT=ACCEPTED;EMAIL=toni@examp\r\n le.org;ROLE=CHAIR:/aB1/principal/\r\n\
ORGANIZER;CN=\"Barth, Toni\";EMAIL=toni@example.org:/aB1/principal/\r\n\
SUMMARY:Sync\r\n\
BEGIN:VALARM\r\n\
ACTION:EMAIL\r\n\
ATTENDEE:mailto:alarm@example.org\r\n\
END:VALARM\r\n\
END:VEVENT\r\n";

    /// A zone is added once, however often the source defines it, and never
    /// where the target defines it already, whatever line endings the target
    /// was written in (4c).
    #[test]
    fn a_missing_zone_is_added_once_and_a_defined_one_never() {
        let target = concat!(
            "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VTIMEZONE\nTZID:Europe/Berlin\n",
            "END:VTIMEZONE\nBEGIN:VEVENT\nUID:a\nEND:VEVENT\nEND:VCALENDAR\n",
        );
        let berlin = "BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nEND:VTIMEZONE\r\n";
        let tokyo = concat!(
            "BEGIN:VTIMEZONE\r\nTZID:Asia/Tokyo\r\nBEGIN:STANDARD\r\n",
            "DTSTART:19700101T000000\r\nTZOFFSETFROM:+0900\r\nTZOFFSETTO:+0900\r\n",
            "END:STANDARD\r\nEND:VTIMEZONE\r\n",
        );
        let merged =
            with_missing_vtimezones(target.to_string(), &format!("{berlin}{tokyo}{tokyo}"));
        assert_eq!(merged.matches("TZID:Asia/Tokyo").count(), 1, "{merged}");
        assert_eq!(merged.matches("TZID:Europe/Berlin").count(), 1, "{merged}");
        assert!(
            merged.contains("TZID:Europe/Berlin\nEND:VTIMEZONE\n"),
            "{merged}"
        );
        assert!(
            merged.find("TZID:Asia/Tokyo").unwrap() < merged.find("BEGIN:VEVENT").unwrap(),
            "{merged}"
        );
    }

    #[test]
    fn component_lines_unfold_and_skip_nested_components() {
        let lines = component_lines(BLOCK);
        let names: Vec<&str> = lines.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["ATTENDEE", "ORGANIZER", "SUMMARY"]);
        assert_eq!(lines[0].param("email"), Some("toni@example.org"));
        assert_eq!(lines[0].value, "/aB1/principal/");
        // The range covers both physical lines, endings included.
        assert_eq!(
            &BLOCK[lines[0].range.clone()],
            "ATTENDEE;CN=Toni Barth;CUTYPE=INDIVIDUAL;PARTSTAT=ACCEPTED;EMAIL=toni@examp\r\n le.org;ROLE=CHAIR:/aB1/principal/\r\n"
        );
        // A quoted parameter with a comma stays one parameter.
        assert_eq!(lines[1].param("CN"), Some("Barth, Toni"));
    }

    #[test]
    fn a_colon_inside_quotes_is_not_the_value() {
        let (_, params, value) =
            split_line("ATTENDEE;DELEGATED-FROM=\"mailto:a@x\";CN=A:mailto:b@x").unwrap();
        assert_eq!(params[0], ("DELEGATED-FROM".into(), "mailto:a@x".into()));
        assert_eq!(value, "mailto:b@x");
    }

    #[test]
    fn unfolding_is_folding_undone() {
        let line = "ATTENDEE;CN=A very long display name indeed;\
PARTSTAT=NEEDS-ACTION:mailto:someone@example.com";
        assert_eq!(unfold(&fold(line, "\r\n")), line);
        assert_eq!(unfold("ATTENDEE:mailto:a@x\r\n"), "ATTENDEE:mailto:a@x");
    }

    #[test]
    fn fold_keeps_75_octets_and_whole_characters() {
        let line = format!("ATTENDEE;CN={}:mailto:a@x", "ä".repeat(60));
        let folded = fold(&line, "\r\n");
        for physical in folded.split_inclusive("\r\n") {
            assert!(
                physical.trim_end_matches("\r\n").len() <= 75,
                "{physical:?}"
            );
        }
        assert_eq!(logical_lines(&folded)[0].1, line);
    }

    #[test]
    fn param_values_are_quoted_when_rfc_5545_says_so() {
        assert_eq!(param_value("Bob"), "Bob");
        assert_eq!(param_value("Doe, Jane"), "\"Doe, Jane\"");
        assert_eq!(param_value("say \"hi\""), "say 'hi'");
    }

    #[test]
    fn inserts_after_the_begin_line_and_a_recurrence_id() {
        let plain = "BEGIN:VEVENT\r\nSUMMARY:x\r\nEND:VEVENT\r\n";
        assert_eq!(
            insert_after_head(plain, "SEQUENCE:1\r\n"),
            "BEGIN:VEVENT\r\nSEQUENCE:1\r\nSUMMARY:x\r\nEND:VEVENT\r\n"
        );
        let over = "BEGIN:VEVENT\r\nRECURRENCE-ID;TZID=Europe/Berlin:2026\r\n 1109T160000\r\nSUMMARY:x\r\nEND:VEVENT\r\n";
        assert_eq!(
            insert_after_head(over, "SEQUENCE:1\r\n"),
            "BEGIN:VEVENT\r\nRECURRENCE-ID;TZID=Europe/Berlin:2026\r\n 1109T160000\r\nSEQUENCE:1\r\nSUMMARY:x\r\nEND:VEVENT\r\n"
        );
    }

    #[test]
    fn a_sub_component_goes_before_the_blocks_own_end() {
        let block = "BEGIN:VEVENT\r\nUID:x\r\nBEGIN:VALARM\r\nEND:VALARM\r\nEND:VEVENT\r\n";
        assert_eq!(
            insert_before_end(block, "BEGIN:VALARM\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\n"),
            "BEGIN:VEVENT\r\nUID:x\r\nBEGIN:VALARM\r\nEND:VALARM\r\n\
BEGIN:VALARM\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\n"
        );
        assert_eq!(insert_before_end(block, ""), block);
    }

    #[test]
    fn line_endings_and_removal() {
        assert_eq!(line_ending("A\r\nB\r\n"), "\r\n");
        assert_eq!(line_ending("A\nB\n"), "\n");
        let lines = component_lines(BLOCK);
        let kept = without_ranges(BLOCK, &[lines[0].range.clone()]);
        assert!(kept.starts_with("BEGIN:VEVENT\r\nORGANIZER;"), "{kept}");
    }
}
