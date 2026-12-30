//! The links inside a plain text, which a frontend offers under a description, and which
//! links are opened at all.
//!
//! Many descriptions are somebody else's: an invitation names its join link, its dial-in
//! number and the address of a video system in one block. The system hands a link to whatever
//! program claims it, so a frontend asks [`may_open`] right before it opens one, wherever it
//! has it from.

use std::collections::HashSet;

use serde::Serialize;

/// What a link may begin with.
///
/// The last three are what a meeting block is for: without them the number to dial in with
/// and the video system's address would be the two links nobody can follow. They name no file
/// and run nothing; the worst a hostile one does is place a call one sees.
const SCHEMES: [&str; 6] = ["https:", "http:", "mailto:", "tel:", "sips:", "sip:"];

/// The endings that make a host of a name standing alone, beside the two letters of a country.
/// After `www.` every ending does.
const ENDINGS: [&str; 16] = [
    "biz", "com", "edu", "gov", "net", "org", "pro", "web", "aero", "asia", "coop", "info",
    "museum", "name", "shop", "app",
];

/// The countries and territories that have an ending, two letters each.
const COUNTRIES: &str = "ac ad ae af ag ai al am ao aq ar as at au aw ax az ba bb bd be bf bg bh \
    bi bj bm bn bo br bs bt bv bw by bz ca cc cd cf cg ch ci ck cl cm cn co cr cu cv cw cx cy cz \
    de dj dk dm do dz ec ee eg er es et eu fi fj fk fm fo fr ga gb gd ge gf gg gh gi gl gm gn gp \
    gq gr gs gt gu gw gy hk hm hn hr ht hu id ie il im in io iq ir is it je jm jo jp ke kg kh ki \
    km kn kp kr kw ky kz la lb lc li lk lr ls lt lu lv ly ma mc md me mg mh mk ml mm mn mo mp mq \
    mr ms mt mu mv mw mx my mz na nc ne nf ng ni nl no np nr nu nz om pa pe pf pg ph pk pl pm pn \
    pr ps pt pw py qa re ro rs ru rw sa sb sc sd se sg sh si sj sk sl sm sn so sr st su sv sx sy \
    sz tc td tf tg th tj tk tl tm tn to tr tt tv tw tz ua ug uk us uy uz va vc ve vg vi vn vu wf \
    ws ye yt za zm zw";

/// No real link is longer, and what is goes to no other program.
const LONGEST_LINK: usize = 2048;

/// How long the words before a colon may be and still name what follows it.
const LONGEST_LABEL: usize = 40;

/// A link inside a text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TextLink {
    /// What is opened, and shown: `www.x.com` is `http://www.x.com`, an address `mailto:…`.
    pub url: String,
    /// The link as it stands in the text.
    pub text: String,
    /// What the text calls the link, where it stands alone behind a name: `Join the meeting:
    /// https://…`. Read out, that says more than ninety characters of an address. In whatever
    /// language the text is written; `None` for a link inside a sentence.
    pub label: Option<String>,
}

/// Whether `url` is a link that is opened: a page, a mail address, a number to dial or the
/// address of a video system.
pub fn may_open(url: &str) -> bool {
    let Some((scheme, after)) = SCHEMES
        .iter()
        .find_map(|scheme| Some((*scheme, behind(url, scheme)?)))
    else {
        return false;
    };
    let names_something = match scheme {
        "https:" | "http:" => after
            .strip_prefix("//")
            .is_some_and(|host| host.starts_with(|c: char| c.is_alphanumeric() || c == '[')),
        "mailto:" => after.contains('@'),
        "tel:" => after.contains(|c: char| c.is_ascii_digit()),
        _ => after.starts_with(|c: char| c.is_alphanumeric() || c == '+'),
    };
    names_something && url.len() <= LONGEST_LINK && !url.contains(is_unseen)
}

/// Whether nobody sees `c`: a blank, a control character, or one that only breaks a line or
/// turns the direction. None of them is in a real address, and they have been used to hide a
/// second one. The two that join letters and pictures are in some.
fn is_unseen(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
        )
        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Whether `c` is in a word: a letter, a digit, or the dots of an „ü“ written as two characters.
fn is_in_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\u{300}'..='\u{36f}')
}

/// The links in `text`, in their order, each address once.
///
/// A frontend asks while it draws, for a text a stranger may have written. So nothing in here
/// reads a stretch of it again and again: what is no link is passed over whole.
pub fn links_in(text: &str) -> Vec<TextLink> {
    let mut found = Vec::new();
    let mut known = HashSet::new();
    let mut at = 0;
    while let Some(here) = text[at..].chars().next() {
        let rest = &text[at..];
        let mut back = text[..at].chars().rev();
        let before = back.next();
        let begins = here.is_alphanumeric() && !before.is_some_and(is_in_word);
        // The rest of a path, of an address, of a scheme that is none of ours: `o'kim@a.de`.
        let goes_on = match before {
            Some('\'' | '’') => back.next().is_some_and(is_in_word),
            Some(c) => "_.:/\\-@+&=".contains(c),
            None => false,
        };
        let scheme = SCHEMES
            .iter()
            .find(|scheme| begins && behind(rest, scheme).is_some());
        let link = match scheme {
            Some(scheme) => link_at(rest, scheme).map(|link| (link, link.to_owned())),
            None if begins && !goes_on => address_at(rest)
                .map(|address| (address, format!("mailto:{address}")))
                .or_else(|| page_at(rest).map(|page| (page, format!("http://{page}")))),
            None => None,
        };
        let is_like_one = scheme.is_some() || link.is_some();
        let Some((link, url)) = link.filter(|(_, url)| may_open(url)) else {
            // What begins like a link and is none is passed over whole: nothing in it is one.
            at += match is_like_one {
                true => word_at(rest).len(),
                false => here.len_utf8(),
            };
            continue;
        };
        let end = at + link.len();
        if known.insert(url.clone()) {
            found.push(TextLink {
                label: label_of(text, at, end),
                text: link.to_owned(),
                url,
            });
        }
        at = end;
    }
    found
}

/// The link `rest` begins with, which begins with `scheme`.
fn link_at<'a>(rest: &'a str, scheme: &str) -> Option<&'a str> {
    let link = match scheme {
        "https:" | "http:" => web_at(rest)?,
        _ => url_at(rest),
    };
    // `Tel:+49 30 1234567`, `Tel:030 / 1234567`: half a number would be dialled.
    let is_between = |c: char| c != '\n' && (c.is_whitespace() || "([/-–".contains(c));
    let goes_on = scheme == "tel:"
        && rest[link.len()..]
            .trim_start_matches(is_between)
            .starts_with(|c: char| c.is_ascii_digit());
    (!goes_on).then_some(link)
}

/// Everything up to the next blank, or to what surrounds a link in HTML.
fn word_at(text: &str) -> &str {
    let ends = |c: char| is_unseen(c) || matches!(c, '<' | '>' | '"');
    &text[..text.find(ends).unwrap_or(text.len())]
}

/// What follows `scheme` in `word`, in capitals or not.
fn behind<'a>(word: &'a str, scheme: &str) -> Option<&'a str> {
    let begin = word.get(..scheme.len())?;
    begin
        .eq_ignore_ascii_case(scheme)
        .then(|| &word[scheme.len()..])
}

/// The mail address `text` begins with.
fn address_at(text: &str) -> Option<&str> {
    let good = |c: &u8| c.is_ascii_alphanumeric() || b"._%+-&=".contains(c);
    // No name in front of the `@` is longer than this.
    let name = text.bytes().take(65).take_while(good).count();
    let host = host_at(text[name..].strip_prefix('@')?)?;
    let ending = host.rsplit('.').next()?;
    (ending.chars().count() >= 2 && ending.chars().all(char::is_alphabetic))
        .then(|| &text[..name + 1 + host.len()])
}

/// The address of a page `text` begins with, `https://…` or `http://…`.
pub(crate) fn web_at(text: &str) -> Option<&str> {
    let behind_scheme = behind(text, "https://").or_else(|| behind(text, "http://"))?;
    let begin = text.len() - behind_scheme.len();
    // An address of numbers stands in brackets: `[::1]`.
    let is_number = |c: &u8| c.is_ascii_alphanumeric() || b":.%".contains(c);
    let numbers = match behind_scheme.strip_prefix('[') {
        Some(inside) => {
            let count = inside.bytes().take_while(is_number).count();
            inside[count..].starts_with(']').then_some(count + 2)?
        }
        None => 0,
    };
    let ends = |c: char| is_unseen(c) || (c.is_ascii_punctuation() && !"-._~%:@".contains(c));
    let host = behind_scheme[numbers..]
        .find(ends)
        .map_or(behind_scheme.len(), |at| numbers + at);
    if host == 0 {
        return None;
    }
    Some(match behind_scheme[host..].starts_with(['/', '?', '#']) {
        true => page_of(text),
        false => page_of(&text[..begin + host]).trim_end_matches(['-', '_', '%', '~', '@']),
    })
}

/// The address of a page `text` begins with, written without its scheme.
fn page_at(text: &str) -> Option<&str> {
    let host = host_at(text)?;
    let ending = host.rsplit('.').next()?.to_lowercase();
    let is_page = behind(host, "www.").is_some()
        || ENDINGS.contains(&ending.as_str())
        || COUNTRIES.split(' ').any(|country| country == ending);
    if !is_page {
        return None;
    }
    let after = &text[host.len()..];
    let port = after.strip_prefix(':').map_or(0, |digits| {
        let count = digits.bytes().take_while(u8::is_ascii_digit).count();
        if count == 0 {
            0
        } else {
            count + 1
        }
    });
    Some(match after[port..].starts_with(['/', '?', '#']) {
        true => page_of(text),
        false => &text[..host.len() + port],
    })
}

/// [`url_at`] for a page, which `**https://…**` or a line of a table may surround.
fn page_of(text: &str) -> &str {
    url_at(text).trim_end_matches(|c| c == '*' || c == '|' || ENDS_A_SENTENCE.contains(&c))
}

/// The name of a computer `text` begins with, of two parts at least.
fn host_at(text: &str) -> Option<&str> {
    let in_name = |c: char| is_in_word(c) || c == '-' || c == '.';
    let end = text.find(|c| !in_name(c)).unwrap_or(text.len());
    if text[end..].starts_with(['_', '@']) {
        return None;
    }
    let host = text[..end].trim_end_matches(['.', '-']);
    let is_part = |part: &str| !part.is_empty() && !part.starts_with('-') && !part.ends_with('-');
    (host.contains('.') && host.split('.').all(is_part)).then_some(host)
}

/// What belongs to the sentence around a link where it stands at its end.
const ENDS_A_SENTENCE: [char; 6] = ['.', ',', ';', ':', '!', '?'];

/// What HTML writes for `<`, `>` and `"`.
const MARKS_IN_HTML: [&str; 3] = ["&lt;", "&gt;", "&quot;"];

/// The address `text` begins with, up to the first character that cannot be in one.
///
/// A bracket is in it only with its other half, so an address that ends in one survives, and
/// one in brackets, `(https://…)` or `[https://…](https://…)`, ends before theirs.
fn url_at(text: &str) -> &str {
    let mut open = Vec::new();
    let mut end = text.len();
    let mut rest = text.char_indices().peekable();
    while let Some((at, c)) = rest.next() {
        let is_over = match c {
            '(' | '[' | '{' => {
                open.push(c);
                false
            }
            ')' => open.pop() != Some('('),
            ']' => open.pop() != Some('['),
            '}' => open.pop() != Some('{'),
            // An apostrophe is in it (`/Joe's+Pizza`, `/Rock_'n'_Roll`, `/file('x')`), a closing
            // quotation mark is not.
            '\'' | '’' | '‘' => !rest.peek().is_some_and(|(_, next)| {
                next.is_alphanumeric()
                    || "_/%".contains(*next)
                    || (*next == ')' && open.last() == Some(&'('))
            }),
            // The next one of a list written without blanks.
            ',' | ';' | '|' => ["https://", "http://"]
                .iter()
                .any(|scheme| behind(&text[at + 1..], scheme).is_some()),
            '&' => MARKS_IN_HTML
                .iter()
                .any(|mark| text[at..].starts_with(mark)),
            '<' | '>' | '"' | '`' | '„' | '“' | '”' | '«' | '»' | '‹' | '›' | '…' => {
                true
            }
            _ => is_unseen(c),
        };
        if is_over {
            end = at;
            break;
        }
    }
    let url = text[..end].trim_end_matches(ENDS_A_SENTENCE);
    // `<https://…>` percent-encodes its closing bracket in some mailers.
    let closed = url.strip_suffix("%3E").or_else(|| url.strip_suffix("%3e"));
    closed
        .filter(|url| !url.contains("%3C") && !url.contains("%3c"))
        .unwrap_or(url)
}

/// What the line calls the link that stands in it from `start` to `end`: the words before a
/// colon, where nothing else is on the line. A name that is an address itself, or hides
/// something, would show another aim than the link has.
fn label_of(text: &str, start: usize, end: usize) -> Option<String> {
    let behind_it = text[end..]
        .chars()
        .find(|c| *c == '\n' || !c.is_whitespace());
    if behind_it.is_some_and(|c| c != '\n') {
        return None;
    }
    let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let label = text[line..start].trim_end().strip_suffix(':')?.trim();
    let is_unseen = |c: char| c != ' ' && c != '\u{a0}' && c != '\t' && is_unseen(c);
    let names = !label.is_empty()
        && label.chars().count() <= LONGEST_LABEL
        && !label.contains("://")
        && !label.contains(is_unseen)
        && links_in(label).is_empty();
    names.then(|| label.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(text: &str) -> Vec<String> {
        links_in(text).into_iter().map(|link| link.url).collect()
    }

    fn labels(text: &str) -> Vec<Option<String>> {
        links_in(text).into_iter().map(|link| link.label).collect()
    }

    #[test]
    fn a_text_without_a_link_has_none() {
        for text in [
            "",
            "no links here, just words",
            "z.B. am 3.4. um 9.30, d.h. ich.und.du",
            "plan.pdf und foo_bar",
            "kim@intern",
            "192.168.0.1",
        ] {
            assert_eq!(urls(text), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn whole_addresses_are_found_in_their_order_each_once() {
        assert_eq!(
            urls("first http://a.com then https://b.com/x?y=1#z, http://a.com again"),
            ["http://a.com", "https://b.com/x?y=1#z"]
        );
        assert_eq!(urls("HTTPS://A.DE/X"), ["HTTPS://A.DE/X"]);
        assert_eq!(urls("http://localhost:3000/x"), ["http://localhost:3000/x"]);
        assert_eq!(urls("https://a.de/ä?q=ö"), ["https://a.de/ä?q=ö"]);
        assert_eq!(urls("Hier:https://a.de/x"), ["https://a.de/x"]);
    }

    #[test]
    fn what_ends_the_sentence_is_no_part_of_the_link() {
        assert_eq!(urls("go to https://example.com."), ["https://example.com"]);
        assert_eq!(urls("(see https://example.com)"), ["https://example.com"]);
        assert_eq!(urls("<https://a.de/x>"), ["https://a.de/x"]);
        assert_eq!(
            urls("(https://de.wikipedia.org/wiki/Foo_(Bar))"),
            ["https://de.wikipedia.org/wiki/Foo_(Bar)"]
        );
    }

    #[test]
    fn what_stands_around_a_link_is_no_part_of_it() {
        for text in [
            "„https://a.de/x“",
            "»https://a.de/x«",
            "‘https://a.de/x’",
            "href='https://a.de/x'>",
            "https://a.de/x…",
            "**https://a.de/x**",
            "**https://a.de/x.**",
            "| https://a.de/x| b |",
            "`https://a.de/x`",
            "&lt;https://a.de/x&gt;",
            "{https://a.de/x}",
            "[https://a.de/x](https://a.de/x)",
            "[Karte](https://a.de/x)hier",
            "<https://a.de/x%3E",
        ] {
            assert_eq!(urls(text), ["https://a.de/x"], "{text}");
            let host = text.replace("/x", "");
            assert_eq!(urls(&host), ["https://a.de"], "{host}");
        }
        assert_eq!(
            urls("https://a.de,https://b.de;https://c.de(neu)"),
            ["https://a.de", "https://b.de", "https://c.de"]
        );
        assert_eq!(
            urls("https://a.de/x,https://b.de/x;https://c.de/x|HTTPS://d.de/x"),
            [
                "https://a.de/x",
                "https://b.de/x",
                "https://c.de/x",
                "HTTPS://d.de/x"
            ]
        );
        for end in ["-", "_", "%", "~", "@"] {
            assert_eq!(
                urls(&format!("https://a.de{end}")),
                ["https://a.de"],
                "{end}"
            );
        }
    }

    #[test]
    fn what_is_in_an_address_stays_in_it() {
        for text in [
            "https://www.google.com/maps/place/Joe's+Pizza/@40.73,-74.0",
            "https://a.de/Joe’s",
            "https://a.de/Rock_'n'_Roll",
            "https://a.de/_api/file('/sites/x/y.docx')/$value",
            "https://a.de/%3Cabc%40x%3E",
            "https://a.de/x?list[]=1&b={2}&c=3",
            "https://kim:secret@a.de:8080/x",
            "https://a.de:8080",
            "http://[::1]:8080/x",
            "http://foo_bar.a.de",
        ] {
            assert_eq!(urls(text), [text]);
        }
    }

    #[test]
    fn a_page_is_found_without_its_scheme() {
        assert_eq!(
            urls("visit www.example.com today"),
            ["http://www.example.com"]
        );
        assert_eq!(
            urls("siehe github.com/foo/bar."),
            ["http://github.com/foo/bar"]
        );
        assert_eq!(
            urls("(foo.example.de:8080/x), müller.de!"),
            ["http://foo.example.de:8080/x", "http://müller.de"]
        );
        assert_eq!(urls("www.firma.cloud"), ["http://www.firma.cloud"]);
    }

    #[test]
    fn a_mail_address_is_found_with_and_without_its_scheme() {
        assert_eq!(
            urls("kim@example.de,max.m@example.co.uk oder mailto:info@a.de?subject=x"),
            [
                "mailto:kim@example.de",
                "mailto:max.m@example.co.uk",
                "mailto:info@a.de?subject=x"
            ]
        );
    }

    /// What a meeting block is for: a number to dial, and the address of a video system, which
    /// is no mail address although it has an `@`.
    #[test]
    fn a_number_to_dial_and_a_video_system_are_links() {
        let links = links_in(
            "Einwahl: tel:+49-555-0100,,*01*25503113955%23626114%23*01*\n\
             Videosystem: sip:25503113955@example.webex.com",
        );
        assert_eq!(
            links
                .iter()
                .map(|link| (link.label.as_deref(), link.url.as_str()))
                .collect::<Vec<_>>(),
            [
                (
                    Some("Einwahl"),
                    "tel:+49-555-0100,,*01*25503113955%23626114%23*01*"
                ),
                (Some("Videosystem"), "sip:25503113955@example.webex.com"),
            ]
        );
    }

    /// `Tel:` in front of a number written with blanks is a word, and the link would dial `+49`.
    #[test]
    fn half_a_number_is_not_dialled() {
        for text in [
            "Tel:+49 30 1234567",
            "Tel:+49\u{a0}30 1234567",
            "Tel:+49\u{202f}30 1234567",
            "Tel:+49\t30 1234567",
            "Tel:+49  30 1234567",
            "Tel:+49 - 30 1234567",
            "Tel:030 123456",
            "Tel:030 / 123456",
            "Tel:030 – 123456",
            "tel:+49 (0)30 12",
            "tel:+49 [0]30 12",
        ] {
            assert_eq!(urls(text), Vec::<String>::new(), "{text}");
        }
        for text in [
            "tel:+49-30-1234567 (Kim)",
            "tel:+49-30-1234567 Kim",
            "tel:+49-30-1234567 – Kim",
            "tel:+49-30-1234567\r\n2 Personen",
        ] {
            assert_eq!(urls(text), ["tel:+49-30-1234567"], "{text}");
        }
    }

    /// A refused link is refused whole: no part of it is offered in its place.
    #[test]
    fn nothing_inside_a_refused_link_is_one() {
        for begin in ["https://a.de/", "a.de/", "www.a.de/"] {
            let long = format!("{begin}{}?u=b.de&v=kim@b.de", "a".repeat(LONGEST_LINK));
            assert_eq!(urls(&long), Vec::<String>::new(), "{begin}");
        }
        assert_eq!(urls("sip:@kim@a.de c.de"), ["http://c.de"]);
    }

    #[test]
    fn the_rest_of_something_else_is_no_link() {
        for before in [
            "_", ".", ":", "/", "\\", "-", "@", "+", "&", "=", "o'", "o’",
        ] {
            assert_eq!(
                urls(&format!("{before}www.a.de")),
                Vec::<String>::new(),
                "{before}"
            );
        }
        for text in ["conor.o'brien@example.com", "müller+termin@firma.de"] {
            assert_eq!(urls(text), Vec::<String>::new(), "{text}");
        }
        assert_eq!(urls("'www.a.de'"), ["http://www.a.de"]);
    }

    /// An invisible character behind a link is no part of it: it would be a wrong password.
    #[test]
    fn what_nobody_sees_ends_a_link() {
        for unseen in [
            "\u{200b}", "\u{feff}", "\u{2060}", "\u{200e}", "\u{ad}", "\u{202e}",
        ] {
            for link in ["https://zoom.us/j/123?pwd=abc", "https://zoom.us"] {
                assert_eq!(
                    urls(&format!("{unseen}{link}{unseen}")),
                    [link],
                    "{unseen:?}"
                );
                assert!(!may_open(&format!("{link}{unseen}/x")), "{unseen:?}");
            }
        }
    }

    /// Some programs write „ü“ as a „u“ and two dots.
    #[test]
    fn a_letter_of_two_characters_is_a_letter() {
        for host in ["mu\u{308}ller.de", "www.mu\u{308}ller.de"] {
            assert_eq!(urls(host), [format!("http://{host}")]);
        }
    }

    /// Fails where `work` takes longer than anybody would wait.
    fn in_time(what: &str, work: impl FnOnce() + Send + 'static) {
        let (done, is_done) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            work();
            done.send(()).ok();
        });
        let limit = std::time::Duration::from_secs(15);
        assert!(is_done.recv_timeout(limit).is_ok(), "too slow: {what}");
    }

    /// The text can be a stranger's, and is read while the app draws. Each of these takes a few
    /// milliseconds, and minutes where a part of it is read again for each link.
    #[test]
    fn a_text_made_to_be_slow_is_not() {
        const LENGTH: usize = 400_000;
        for piece in [
            ")",
            "]",
            "(",
            ".",
            "-",
            "=",
            "_",
            "'",
            "a.",
            "a-",
            "a,",
            "a&",
            "a'",
            "a%",
            "a@",
            "a:",
            "a.de/(",
            "a.de/,",
            "a.de/=",
            "a.de?&",
            "www.a/(",
            "kim@a.de,",
            "https:",
            "https://",
            "https://[",
            "https://[ ",
            "https://a.de,",
            "https://a.de/x)",
            "https://a.de/(",
            "https://a.de/x,",
            "tel:1 ",
            "tel:1 - ",
        ] {
            let text = piece.repeat(LENGTH / piece.len());
            in_time(piece, move || {
                links_in(&text);
                links_in(&format!("https://a.de/{text}"));
                crate::conferencing::extract_urls(&text);
            });
        }
        for (begin, end) in [("x", ".de "), ("tel:", "\n"), ("Raum: https://a.de/", "\n")] {
            let text: String = (0..LENGTH / 10)
                .map(|n| format!("{begin}{n}{end}"))
                .collect();
            in_time(begin, move || {
                assert_eq!(links_in(&text).len(), LENGTH / 10)
            });
        }
    }

    #[test]
    fn nothing_else_is_a_link() {
        assert_eq!(
            urls("ftp://f.com file:///etc/passwd javascript:alert(1) app://x //cdn.example.com/x"),
            Vec::<String>::new()
        );
        assert_eq!(
            urls("tel: sip: mailto: https:// https://."),
            Vec::<String>::new()
        );
        assert_eq!(
            urls("bad file:///x but good https://ok.com"),
            ["https://ok.com"]
        );
    }

    #[test]
    fn what_is_opened_begins_with_a_scheme_and_names_something() {
        for good in [
            "http://example.com",
            "https://example.com/path?q=1#frag",
            "HTTPS://Example.com",
            "https://[::1]:8080/",
            "mailto:user@example.com?subject=Hi",
            "tel:+49-555-0100,,*01*25503113955%23",
            "sip:25503113955@example.webex.com",
            "sip:+4930123456@example.com",
            "sips:25503113955@example.webex.com",
        ] {
            assert!(may_open(good), "{good}");
        }
        for bad in [
            "",
            "   ",
            "noscheme",
            "http://",
            "https:example.com",
            "mailto:",
            "mailto:kim",
            "tel:",
            "sip:",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<script>",
            "ftp://example.com",
            "smb://server/share",
            "custom-app://do-something",
            "\\\\server\\share",
        ] {
            assert!(!may_open(bad), "{bad}");
        }
    }

    #[test]
    fn nothing_is_hidden_in_what_is_opened() {
        for bad in [
            "https://example.com\nfile:///etc/passwd",
            "https://exa mple.com",
            "https://example.com\r\nHost: evil",
            "http://example.com\u{0000}",
        ] {
            assert!(!may_open(bad), "{bad:?}");
        }
        let long = format!("https://example.com/{}", "a".repeat(LONGEST_LINK));
        assert!(!may_open(&long));
        assert_eq!(urls(&long), Vec::<String>::new());
    }

    #[test]
    fn a_link_alone_behind_a_name_is_called_by_it() {
        assert_eq!(
            labels(
                "Join the meeting: https://x.webex.com/j.php?MTID=m1\n\
                 Meeting number (access code): 2731 234 5678\r\n\
                 Einwahlnummern:   https://x.webex.com/globalcallin.php?MTID=m1  \r\n\
                 Webseite: www.example.com"
            ),
            [
                Some("Join the meeting".to_owned()),
                Some("Einwahlnummern".to_owned()),
                Some("Webseite".to_owned())
            ]
        );
    }

    #[test]
    fn a_link_in_a_sentence_has_no_name() {
        for text in [
            "https://example.com",
            "see https://example.com for the agenda",
            "Notes: https://example.com and bring coffee",
            ": https://example.com",
            "file://server/x: https://example.com",
            "www.sparkasse.de: https://example.com",
            "Bank\u{202e}: https://example.com",
            "Everything there is to know about the way to the office: https://example.com",
        ] {
            assert_eq!(labels(text).last(), Some(&None), "{text}");
        }
    }
}
