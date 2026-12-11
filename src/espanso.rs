//! Import from espanso (TEX-28): the `matches` of espanso's YAML match files (`base.yml` and the
//! others in `~/.config/espanso/match/`) become snippets, in a group named after their file.
//!
//! - `trigger` / `triggers`: one snippet per trigger. `label` is the name.
//! - `replace`: the text. `html` makes a rich text snippet (TEX-24). `markdown` is kept as plain
//!   text. `form` asks each `[[field]]` in the picker, like `#{input:field}`.
//! - `word: true` expands after a space or punctuation (strict); espanso's default, at once, is
//!   loose. `propagate_case` makes the trigger match any case (the case of the text is not changed).
//! - `$|$` is `#{cursor}`. Variables (`{{name}}`, from the match's `vars` or `global_vars`):
//!   `date` (with its strftime `format`), `clipboard`, `shell` (its `cmd`, which runs only once
//!   `#{shell:…}` is switched on), `echo`, `match` (another trigger: `#{combo:…}`) and form fields
//!   (`{{form.field}}`). Others, such as `random` or `choice`, are left as written and counted.
//! - `regex` and `image_path` matches are skipped and counted.

use crate::store::{Group, Matching, Snippet, Store};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use yaml_rust2::{Yaml, YamlLoader};

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub files: usize,
    pub added: usize,
    /// Triggers already in the store, which are left as they are.
    pub skipped: Vec<String>,
    /// Matches that can't be imported: regex triggers, images, no text.
    pub unsupported_matches: usize,
    /// Variables left as written, by name.
    pub unsupported_vars: Vec<String>,
    pub groups_added: usize,
}

/// The YAML files to read: `path` itself, or every `.yml` / `.yaml` under it.
pub fn files(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut out = vec![];
    let mut dirs = vec![path.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir)? {
            let p = e?.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "yml" || x == "yaml") {
                out.push(p);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Import the matches of one file's YAML `text`, into group `group`.
pub fn import(text: &str, group: &str, store: &mut Store, report: &mut Report) -> Result<(), String> {
    let docs = YamlLoader::load_from_str(text).map_err(|e| format!("not YAML: {e}"))?;
    let Some(doc) = docs.first() else { return Ok(()) };
    report.files += 1;
    let globals = vars_of(&doc["global_vars"]);
    let Some(matches) = doc["matches"].as_vec() else { return Ok(()) };
    if !matches.is_empty() && !group.is_empty() && store.group(group).is_none() {
        store.groups.push(Group { name: group.into(), ..Default::default() });
        report.groups_added += 1;
    }
    for m in matches {
        let triggers: Vec<String> = match (&m["trigger"], &m["triggers"]) {
            (Yaml::String(t), _) => vec![t.clone()],
            (_, Yaml::Array(ts)) => ts.iter().filter_map(|t| t.as_str().map(str::to_string)).collect(),
            _ => vec![],
        };
        let (body, html) = match (&m["replace"], &m["html"], &m["markdown"], &m["form"]) {
            (Yaml::String(r), ..) => (r.clone(), false),
            (_, Yaml::String(h), ..) => (h.clone(), true),
            (_, _, Yaml::String(md), _) => (md.clone(), false),
            (.., Yaml::String(f)) => (form_fields(f), false),
            _ => (String::new(), false),
        };
        let triggers: Vec<String> = triggers.into_iter().filter(|t| !t.trim().is_empty()).collect();
        if triggers.is_empty() || body.is_empty() {
            report.unsupported_matches += 1; // regex, image_path, or nothing to insert
            continue;
        }
        let mut vars = globals.clone();
        vars.extend(vars_of(&m["vars"]));
        let content = convert(&body, &vars, html, &mut report.unsupported_vars);
        let name = m["label"].as_str().unwrap_or_default().to_string();
        let matching = Some(if m["word"].as_bool() == Some(true) { Matching::Strict } else { Matching::Loose });
        let case_sensitive = (m["propagate_case"].as_bool() == Some(true)).then_some(false);
        for keyword in triggers {
            if store.find(&keyword).is_some() {
                report.skipped.push(keyword);
                continue;
            }
            let snippet = Snippet {
                keyword,
                name: name.clone(),
                content: content.clone(),
                group: group.into(),
                matching,
                case_sensitive,
                html,
                ..Default::default()
            };
            store.add(snippet).map_err(|e| e.to_string())?;
            report.added += 1;
        }
    }
    report.unsupported_vars.sort();
    report.unsupported_vars.dedup();
    Ok(())
}

/// A variable from `vars` or `global_vars`: its type and params.
#[derive(Clone, Debug)]
struct Var {
    kind: String,
    params: Yaml,
}

fn vars_of(list: &Yaml) -> HashMap<String, Var> {
    let mut out = HashMap::new();
    for v in list.as_vec().map(Vec::as_slice).unwrap_or_default() {
        if let (Some(name), Some(kind)) = (v["name"].as_str(), v["type"].as_str()) {
            out.insert(name.to_string(), Var { kind: kind.to_string(), params: v["params"].clone() });
        }
    }
    out
}

/// A form's `[[field]]`s as texpander prompts.
fn form_fields(form: &str) -> String {
    let mut out = String::new();
    let mut rest = form;
    while let Some(start) = rest.find("[[") {
        let Some(len) = rest[start + 2..].find("]]") else { break };
        out.push_str(&rest[..start]);
        out.push_str(&format!("#{{input:{}}}", rest[start + 2..start + 2 + len].trim()));
        rest = &rest[start + 4 + len..];
    }
    out.push_str(rest);
    out
}

/// espanso's `$|$` and `{{var}}` in texpander's syntax. Text that is not a variable is kept; in
/// an HTML match it is HTML already.
fn convert(body: &str, vars: &HashMap<String, Var>, html: bool, unsupported: &mut Vec<String>) -> String {
    let body = body.replace("$|$", "#{cursor}");
    let mut out = String::new();
    let mut rest = body.as_str();
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start + 2..].find("}}") else { break };
        out.push_str(&rest[..start]);
        let raw = &rest[start..start + 4 + len];
        let name = rest[start + 2..start + 2 + len].trim();
        match var(name, vars, html) {
            Some(v) => out.push_str(&v),
            None => {
                unsupported.push(name.to_string());
                out.push_str(raw);
            }
        }
        rest = &rest[start + 4 + len..];
    }
    out.push_str(rest);
    out
}

fn var(name: &str, vars: &HashMap<String, Var>, html: bool) -> Option<String> {
    // A form field: {{form1.name}}.
    if let Some((form, field)) = name.split_once('.') {
        return (vars.get(form)?.kind == "form" && !field.contains('}')).then(|| format!("#{{input:{field}}}"));
    }
    let v = vars.get(name)?;
    let p = &v.params;
    let arg = |s: &str| (!s.contains('}')).then(|| s.to_string());
    match v.kind.as_str() {
        "clipboard" => Some("#{clipboard}".into()),
        "date" => {
            let fmt = qt_from_strftime(p["format"].as_str().unwrap_or("%x"))?;
            Some(if fmt.is_empty() { String::new() } else { format!("#{{dateTime:{}}}", arg(&fmt)?) })
        }
        "shell" => Some(format!("#{{shell:{}}}", arg(p["cmd"].as_str()?)?)),
        "echo" => {
            let s = p["echo"].as_str()?;
            Some(if html { crate::vars::escape_html(s) } else { s.to_string() })
        }
        "match" => Some(format!("#{{combo:{}}}", arg(p["trigger"].as_str()?)?)),
        _ => None,
    }
}

/// A strftime format (espanso's, from chrono) as a Qt format (texpander's `#{dateTime:…}`);
/// `None` when it has a field Qt has no match for.
fn qt_from_strftime(f: &str) -> Option<String> {
    let mut out = String::new();
    let mut literal = String::new();
    let mut chars = f.chars().peekable();
    let flush = |literal: &mut String, out: &mut String| {
        if literal.is_empty() {
            return;
        }
        if literal.chars().any(|c| c.is_ascii_alphabetic() || c == '\'') {
            out.push('\'');
            out.push_str(&literal.replace('\'', "''"));
            out.push('\'');
        } else {
            out.push_str(literal);
        }
        literal.clear();
    };
    while let Some(c) = chars.next() {
        if c != '%' {
            literal.push(c);
            continue;
        }
        let pad = chars.next_if_eq(&'-').is_none();
        let field = match chars.next()? {
            '%' => {
                literal.push('%');
                continue;
            }
            'Y' => "yyyy",
            'y' => "yy",
            'm' => {
                if pad {
                    "MM"
                } else {
                    "M"
                }
            }
            'd' => {
                if pad {
                    "dd"
                } else {
                    "d"
                }
            }
            'e' => "d",
            'H' => {
                if pad {
                    "HH"
                } else {
                    "H"
                }
            }
            'I' => {
                if pad {
                    "hh"
                } else {
                    "h"
                }
            }
            'M' => {
                if pad {
                    "mm"
                } else {
                    "m"
                }
            }
            'S' => {
                if pad {
                    "ss"
                } else {
                    "s"
                }
            }
            'p' => "AP",
            'P' => "ap",
            'B' => "MMMM",
            'b' | 'h' => "MMM",
            'A' => "dddd",
            'a' => "ddd",
            'Z' => "t",
            'F' => "yyyy-MM-dd",
            'T' | 'X' => "HH:mm:ss",
            'R' => "HH:mm",
            'D' | 'x' => "MM/dd/yy",
            _ => return None,
        };
        flush(&mut literal, &mut out);
        out.push_str(field);
    }
    flush(&mut literal, &mut out);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"
global_vars:
  - name: today
    type: date
    params:
      format: "%d/%m/%Y at %-H:%M"
matches:
  - trigger: ":sig"
    replace: "Best,\nDo"
    label: Signature
  - triggers: [":hi", ":hello"]
    replace: "Hello $|$!"
    word: true
    propagate_case: true
  - trigger: ":now"
    replace: "{{today}} {{ clip }} {{out}} {{n}} {{other}} {{dice}}"
    vars:
      - name: clip
        type: clipboard
      - name: out
        type: shell
        params:
          cmd: "echo hi"
      - name: n
        type: echo
        params:
          echo: "<x>"
      - name: other
        type: match
        params:
          trigger: ":sig"
      - name: dice
        type: random
        params:
          choices: [a, b]
  - trigger: ":b"
    html: "<b>{{n}}</b>"
    vars:
      - name: n
        type: echo
        params:
          echo: "a<b"
  - trigger: ":f"
    form: "Dear [[name]], [[ msg ]]"
  - trigger: ":ff"
    replace: "To {{form1.name}}"
    vars:
      - name: form1
        type: form
        params:
          layout: "[[name]]"
  - regex: "(?P<x>\\d+)x"
    replace: "{{x}}"
  - trigger: ":img"
    image_path: "/tmp/a.png"
  - trigger: ":dup"
    replace: "theirs"
"#;

    #[test]
    fn imports_matches_vars_and_options() {
        let mut store = Store::default();
        store.add(Snippet { keyword: ":dup".into(), content: "mine".into(), ..Default::default() }).unwrap();
        let mut r = Report::default();
        import(BASE, "base", &mut store, &mut r).unwrap();
        assert_eq!(
            r,
            Report {
                files: 1,
                added: 7,
                skipped: vec![":dup".into()],
                unsupported_matches: 2,
                unsupported_vars: vec!["dice".into()],
                groups_added: 1,
            }
        );
        let get = |k: &str| store.snippets[store.find(k).unwrap()].clone();
        let sig = get(":sig");
        assert_eq!((sig.content.as_str(), sig.name.as_str(), sig.group.as_str()), ("Best,\nDo", "Signature", "base"));
        assert_eq!((sig.matching, sig.case_sensitive), (Some(Matching::Loose), None));
        for k in [":hi", ":hello"] {
            let s = get(k);
            assert_eq!(s.content, "Hello #{cursor}!");
            assert_eq!((s.matching, s.case_sensitive), (Some(Matching::Strict), Some(false)));
        }
        assert_eq!(
            get(":now").content,
            "#{dateTime:dd/MM/yyyy' at 'H:mm} #{clipboard} #{shell:echo hi} <x> #{combo::sig} {{dice}}"
        );
        let b = get(":b");
        assert_eq!((b.content.as_str(), b.html), ("<b>a&lt;b</b>", true));
        assert_eq!(get(":f").content, "Dear #{input:name}, #{input:msg}");
        assert_eq!(get(":ff").content, "To #{input:name}");
        assert_eq!(get(":dup").content, "mine");
        assert!(import("matches: [", "x", &mut store, &mut r).is_err());
        let mut empty = Report::default();
        import("# only a comment\n", "x", &mut store, &mut empty).unwrap();
        assert_eq!(empty.added, 0);
    }

    #[test]
    fn strftime_to_qt() {
        assert_eq!(qt_from_strftime("%Y-%m-%d %H:%M:%S").unwrap(), "yyyy-MM-dd HH:mm:ss");
        assert_eq!(qt_from_strftime("%A, %-d %B %y, %I:%M %p").unwrap(), "dddd, d MMMM yy, hh:mm AP");
        assert_eq!(qt_from_strftime("Week of %x 100%% o'clock").unwrap(), "'Week of 'MM/dd/yy' 100% o''clock'");
        assert_eq!(qt_from_strftime("%j"), None);
        assert_eq!(qt_from_strftime("%"), None);
        let now: jiff::ZonedDateTime = "2026-03-07T14:05:09+07:00[Asia/Ho_Chi_Minh]".parse().unwrap();
        let qt = qt_from_strftime("Week of %x 100%% o'clock").unwrap();
        assert_eq!(crate::vars::qt_format(&now, &qt), "Week of 03/07/26 100% o'clock");
    }

    #[test]
    fn files_finds_yaml_under_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        for f in ["base.yml", "sub/more.yaml", "notes.txt"] {
            std::fs::write(dir.path().join(f), "matches: []").unwrap();
        }
        let found = files(dir.path()).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(files(&dir.path().join("base.yml")).unwrap().len(), 1);
    }
}
