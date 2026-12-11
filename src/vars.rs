//! Snippet variables (TEX-11), in Beeftext's `#{name}` / `#{name:arg}` syntax so imported
//! Beeftext snippets keep working:
//!
//! - `#{clipboard}`: the clipboard text at insert time.
//! - `#{date}`, `#{time}`, `#{dateTime}`: now, as `yyyy-MM-dd`, `HH:mm:ss` and both.
//! - `#{dateTime:fmt}`: now, in a Qt date format such as `dd/MM/yyyy HH:mm` (Beeftext's).
//! - `#{cursor}`: where the cursor is left after inserting. Only the first one counts.
//! - `#{input:prompt}`: asks for a value when the snippet is picked. One answer per prompt text.
//! - `#{combo:kw}`: the content of the snippet with keyword `kw`, its own variables expanded.
//!
//! Unknown variables are left as they are. A variable ends at the first `}`.

use crate::store::Store;
use jiff::ZonedDateTime as Zoned;
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

/// How deep `#{combo:…}` may nest; also stops a combo that includes itself.
const MAX_DEPTH: usize = 8;

pub struct Context<'a> {
    pub store: &'a Store,
    pub now: Zoned,
    pub clipboard: String,
    /// Answers to `#{input:…}` prompts, by prompt text. A missing answer inserts nothing.
    pub answers: &'a HashMap<String, String>,
}

#[derive(Debug, PartialEq)]
pub struct Expansion {
    pub text: String,
    /// Grapheme clusters after the `#{cursor}` mark: how many times to press Left after
    /// inserting. 0 when there is no mark.
    pub cursor_back: usize,
}

enum Token<'a> {
    Text(&'a str),
    Var { name: &'a str, arg: Option<&'a str>, raw: &'a str },
}

fn tokens(mut s: &str) -> impl Iterator<Item = Token<'_>> {
    std::iter::from_fn(move || {
        if s.is_empty() {
            return None;
        }
        let Some(start) = s.find("#{") else {
            return Some(Token::Text(std::mem::take(&mut s)));
        };
        if start > 0 {
            let (text, rest) = s.split_at(start);
            s = rest;
            return Some(Token::Text(text));
        }
        let Some(end) = s.find('}') else {
            return Some(Token::Text(std::mem::take(&mut s)));
        };
        let (raw, rest) = s.split_at(end + 1);
        s = rest;
        let body = &raw[2..raw.len() - 1];
        let (name, arg) = match body.split_once(':') {
            Some((n, a)) => (n, Some(a)),
            None => (body, None),
        };
        Some(Token::Var { name, arg, raw })
    })
}

/// Distinct `#{input:…}` prompts in the order the user meets them, nested combos included.
pub fn prompts(content: &str, store: &Store) -> Vec<String> {
    let mut out = Vec::new();
    collect_prompts(content, store, 0, &mut out);
    out
}

fn collect_prompts(content: &str, store: &Store, depth: usize, out: &mut Vec<String>) {
    for t in tokens(content) {
        match t {
            Token::Var { name: "input", arg: Some(p), .. } => {
                if !out.iter().any(|q| q == p) {
                    out.push(p.to_string());
                }
            }
            Token::Var { name: "combo", arg: Some(kw), .. } if depth < MAX_DEPTH => {
                if let Some(i) = store.find(kw) {
                    collect_prompts(&store.snippets[i].content, store, depth + 1, out);
                }
            }
            _ => {}
        }
    }
}

pub fn expand(content: &str, cx: &Context) -> Expansion {
    let mut text = String::new();
    let mut cursor = None;
    expand_into(content, cx, 0, &mut text, &mut cursor);
    let cursor_back = cursor.map_or(0, |at| text[at..].graphemes(true).count());
    Expansion { text, cursor_back }
}

fn expand_into(content: &str, cx: &Context, depth: usize, out: &mut String, cursor: &mut Option<usize>) {
    for t in tokens(content) {
        let Token::Var { name, arg, raw } = t else {
            if let Token::Text(s) = t {
                out.push_str(s);
            }
            continue;
        };
        match (name, arg) {
            ("clipboard", None) => out.push_str(&cx.clipboard),
            ("date", None) => out.push_str(&qt_format(&cx.now, "yyyy-MM-dd")),
            ("time", None) => out.push_str(&qt_format(&cx.now, "HH:mm:ss")),
            ("dateTime", None) => out.push_str(&qt_format(&cx.now, "yyyy-MM-dd HH:mm:ss")),
            ("dateTime", Some(fmt)) => out.push_str(&qt_format(&cx.now, fmt)),
            ("cursor", None) => {
                cursor.get_or_insert(out.len());
            }
            ("input", Some(p)) => out.push_str(cx.answers.get(p).map_or("", String::as_str)),
            ("combo", Some(kw)) => {
                if let Some(i) = cx.store.find(kw).filter(|_| depth < MAX_DEPTH) {
                    expand_into(&cx.store.snippets[i].content, cx, depth + 1, out, cursor);
                }
            }
            _ => out.push_str(raw),
        }
    }
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Format `t` with a Qt date-time format string (what Beeftext uses): d dd ddd dddd, M MM MMM
/// MMMM, yy yyyy, h hh H HH, m mm, s ss, z zzz, AP ap A a, t, and 'quoted text'.
/// Day and month names are English.
/// Whether `fmt` has an AP/ap/A/a field outside quoted text, which switches h to 12-hour.
fn has_am_pm(chars: &[char]) -> bool {
    let mut quoted = false;
    for &c in chars {
        match c {
            // '' toggles twice, so it leaves the state as it was, as the formatter does.
            '\'' => quoted = !quoted,
            'A' | 'a' if !quoted => return true,
            _ => {}
        }
    }
    false
}

pub fn qt_format(t: &Zoned, fmt: &str) -> String {
    let chars: Vec<char> = fmt.chars().collect();
    let twelve = has_am_pm(&chars);
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            // 'text' is literal; '' is a quote, outside or inside quoted text.
            if chars.get(i + 1) == Some(&'\'') {
                out.push('\'');
                i += 2;
                continue;
            }
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        out.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }
        let run = chars[i..].iter().take_while(|&&x| x == c).count();
        let (n, s) = match c {
            'd' => {
                let n = run.min(4);
                let day = t.day();
                let wd = DAYS[t.weekday().to_monday_zero_offset() as usize];
                (
                    n,
                    match n {
                        1 => day.to_string(),
                        2 => format!("{day:02}"),
                        3 => wd[..3].to_string(),
                        _ => wd.to_string(),
                    },
                )
            }
            'M' => {
                let n = run.min(4);
                let m = t.month();
                let name = MONTHS[m as usize - 1];
                (
                    n,
                    match n {
                        1 => m.to_string(),
                        2 => format!("{m:02}"),
                        3 => name[..3].to_string(),
                        _ => name.to_string(),
                    },
                )
            }
            'y' if run >= 4 => (4, format!("{:04}", t.year())),
            'y' if run >= 2 => (2, format!("{:02}", t.year().rem_euclid(100))),
            'h' | 'H' => {
                let n = run.min(2);
                let h = t.hour();
                let h = if c == 'h' && twelve { (h + 11) % 12 + 1 } else { h };
                (n, if n == 1 { h.to_string() } else { format!("{h:02}") })
            }
            'm' | 's' => {
                let n = run.min(2);
                let v = if c == 'm' { t.minute() } else { t.second() };
                (n, if n == 1 { v.to_string() } else { format!("{v:02}") })
            }
            'z' if run >= 3 => (3, format!("{:03}", t.millisecond())),
            'z' => (1, t.millisecond().to_string()),
            'A' | 'a' => {
                let pm = t.hour() >= 12;
                let n = if chars.get(i + 1) == Some(&if c == 'A' { 'P' } else { 'p' }) { 2 } else { 1 };
                let s = if pm { "PM" } else { "AM" };
                (n, if c == 'A' { s.to_string() } else { s.to_lowercase() })
            }
            't' => (1, t.strftime("%Z").to_string()),
            _ => (1, c.to_string()),
        };
        out.push_str(&s);
        i += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Snippet;

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    fn store() -> Store {
        let s = |k: &str, c: &str| Snippet { keyword: k.into(), content: c.into(), ..Default::default() };
        Store {
            snippets: vec![
                s(";sig", "Best,\n#{input:Your name}"),
                s(";loop", "x#{combo:;loop}"),
                s(";hi", "Hi #{input:To}, #{combo:;sig}"),
            ],
            ..Default::default()
        }
    }

    fn run(content: &str, answers: &[(&str, &str)]) -> Expansion {
        let store = store();
        let answers = answers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let cx = Context {
            store: &store,
            now: at("2026-03-07T14:05:09.042+07:00[Asia/Ho_Chi_Minh]"),
            clipboard: "CLIP".into(),
            answers: &answers,
        };
        expand(content, &cx)
    }

    #[test]
    fn qt_formats() {
        let t = at("2026-03-07T14:05:09.042+07:00[Asia/Ho_Chi_Minh]");
        assert_eq!(qt_format(&t, "dd/MM/yyyy HH:mm:ss.zzz"), "07/03/2026 14:05:09.042");
        assert_eq!(qt_format(&t, "d M yy h:m:s"), "7 3 26 14:5:9");
        assert_eq!(qt_format(&t, "dddd, d MMMM yyyy"), "Saturday, 7 March 2026");
        assert_eq!(qt_format(&t, "ddd MMM h:mm AP"), "Sat Mar 2:05 PM");
        assert_eq!(qt_format(&t, "h:mm ap"), "2:05 pm");
        assert_eq!(qt_format(&t, "'Today is' dd 'o''clock' ''"), "Today is 07 o'clock '");
        assert_eq!(qt_format(&t, "t"), "+07");
        // An "a" in quoted text is a letter, not the AM/PM field, so h stays 24-hour.
        assert_eq!(qt_format(&t, "'at' h:mm"), "at 14:05");
        assert_eq!(qt_format(&t, "'it''s at' h:mm"), "it's at 14:05");
        assert_eq!(qt_format(&t, "'at' h:mm a"), "at 2:05 pm");
    }

    #[test]
    fn expands_builtins() {
        assert_eq!(run("#{date} #{time}", &[]).text, "2026-03-07 14:05:09");
        assert_eq!(run("#{dateTime}", &[]).text, "2026-03-07 14:05:09");
        assert_eq!(run("[#{clipboard}]", &[]).text, "[CLIP]");
        assert_eq!(run("#{dateTime:yyyy}", &[]).text, "2026");
    }

    #[test]
    fn unknown_and_broken_variables_stay() {
        assert_eq!(run("#{nope} #{upper:x} #{combo:;missing}| #{open", &[]).text, "#{nope} #{upper:x} | #{open");
    }

    #[test]
    fn cursor_counts_graphemes_after_it() {
        let e = run("<b>#{cursor}địa chỉ</b>", &[]);
        assert_eq!(e.text, "<b>địa chỉ</b>");
        assert_eq!(e.cursor_back, 11);
        let e = run("a#{cursor}b#{cursor}c", &[]);
        assert_eq!((e.text.as_str(), e.cursor_back), ("abc", 2));
        assert_eq!(run("plain", &[]).cursor_back, 0);
    }

    #[test]
    fn combos_nest_and_stop_on_loops() {
        assert_eq!(run("#{combo:;hi}", &[("To", "An"), ("Your name", "Do")]).text, "Hi An, Best,\nDo");
        assert_eq!(run("#{combo:;loop}", &[]).text, "x".repeat(MAX_DEPTH));
    }

    #[test]
    fn prompts_are_distinct_and_include_combos() {
        assert_eq!(prompts("#{input:To} #{combo:;hi} #{input:To}", &store()), vec!["To", "Your name"]);
        assert!(prompts("#{combo:;loop}", &store()).is_empty());
        assert_eq!(run("#{input:Missing}!", &[]).text, "!");
    }
}
