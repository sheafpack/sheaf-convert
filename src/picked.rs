//! Answers from Android's `MainActivity` (see [`crate::android`]): files
//! it writes into the inbox when a picker or a save finishes. Kept apart
//! from the JNI calls so the checks are tested on any computer.

use std::path::{Path, PathBuf};

/// What a picker or a save brought back.
#[derive(Debug, PartialEq, Eq)]
pub enum Picked {
    Sources(Vec<PathBuf>),
    Reference(usize, PathBuf),
    Saved(String),
    Error(String),
}

/// What has come back since the last call, oldest first.
pub fn take(inbox: &Path, references: &Path) -> Vec<Picked> {
    let Ok(dir) = std::fs::read_dir(inbox) else { return vec![] };
    let mut names: Vec<(u128, PathBuf)> = dir
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix(".picked-").and_then(|t| t.parse().ok()).map(|t| (t, e.path()))
        })
        .collect();
    names.sort();
    let mut out = vec![];
    for (_, p) in names {
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let _ = std::fs::remove_file(&p);
        out.push(parse(&text, inbox, references));
    }
    out
}

fn inside(p: &Path, dir: &Path) -> bool {
    match (p.canonicalize(), dir.canonicalize()) {
        (Ok(p), Ok(d)) => p.starts_with(&d) && p != d,
        _ => false,
    }
}

fn parse(text: &str, inbox: &Path, references: &Path) -> Picked {
    let mut lines = text.lines();
    let kind = lines.next().unwrap_or("");
    let rest: Vec<&str> = lines.collect();
    let own = |p: &str, dir: &Path| -> Result<PathBuf, String> {
        let p = PathBuf::from(p);
        if inside(&p, dir) { Ok(p) } else { Err(format!("not one of the converter's copies: {}", p.display())) }
    };
    match kind {
        "sources" => match rest.iter().filter(|l| !l.is_empty()).map(|l| own(l, inbox)).collect::<Result<Vec<_>, _>>() {
            Ok(paths) => Picked::Sources(paths),
            Err(e) => Picked::Error(e),
        },
        "reference" => match (rest.first().and_then(|r| r.parse().ok()), rest.get(1).map(|p| own(p, references))) {
            (Some(row), Some(Ok(p))) => Picked::Reference(row, p),
            (_, Some(Err(e))) => Picked::Error(e),
            _ => Picked::Error("a Bible was chosen, but the converter lost track of which item it was for".into()),
        },
        "saved" => Picked::Saved(rest.join(" ")),
        "error" => Picked::Error(rest.join(" ")),
        other => Picked::Error(format!("an unexpected answer from the system: {other}")),
    }
}

/// The keyboard's events (`TextInput.java`) as egui's: `tTEXT`, `bN`
/// (delete N before the cursor), `dN` (after it), `e` (Enter).
pub fn typed_events(got: &[String]) -> Vec<eframe::egui::Event> {
    use eframe::egui::{Event, Key, Modifiers};
    let key = |k: Key, out: &mut Vec<Event>| {
        for pressed in [true, false] {
            out.push(Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
        }
    };
    let mut out = vec![];
    for g in got {
        let (kind, rest) = g.split_at(g.chars().next().map_or(0, char::len_utf8));
        match kind {
            "t" if !rest.is_empty() => out.push(Event::Text(rest.to_string())),
            "b" | "d" => {
                let n: usize = rest.parse().unwrap_or(0).min(10_000);
                for _ in 0..n {
                    key(if kind == "b" { Key::Backspace } else { Key::Delete }, &mut out);
                }
            }
            "e" => key(Key::Enter, &mut out),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing() {
        use eframe::egui::{Event, Key};
        let ev = typed_events(&["téx".into(), "b2".into(), "d1".into(), "e".into(), "t".into(), "zz".into()]);
        assert_eq!(ev[0], Event::Text("éx".into()));
        let keys: Vec<(Key, bool)> = ev[1..].iter().map(|e| if let Event::Key { key, pressed, .. } = e { (*key, *pressed) } else { panic!("{e:?}") }).collect();
        use Key::*;
        assert_eq!(keys, [(Backspace, true), (Backspace, false), (Backspace, true), (Backspace, false), (Delete, true), (Delete, false), (Enter, true), (Enter, false)]);
    }

    #[test]
    fn answers_are_read_and_checked() {
        let d = std::env::temp_dir().join(format!("sheaf-convert-android-{}", std::process::id()));
        let inbox = d.join("inbox");
        let refs = d.join("references");
        std::fs::create_dir_all(inbox.join("1")).unwrap();
        std::fs::create_dir_all(&refs).unwrap();
        std::fs::write(inbox.join("1/a.epub"), "x").unwrap();
        std::fs::write(refs.join("kjv.sheaf"), "x").unwrap();
        let a = inbox.join("1/a.epub");
        assert_eq!(parse(&format!("sources\n{}", a.display()), &inbox, &refs), Picked::Sources(vec![a.clone()]));
        assert!(matches!(parse("sources\n/etc/passwd", &inbox, &refs), Picked::Error(_)));
        assert!(matches!(parse(&format!("sources\n{}/1/../../x", inbox.display()), &inbox, &refs), Picked::Error(_)));
        let k = refs.join("kjv.sheaf");
        assert_eq!(parse(&format!("reference\n2\n{}", k.display()), &inbox, &refs), Picked::Reference(2, k));
        assert!(matches!(parse(&format!("reference\n2\n{}", a.display()), &inbox, &refs), Picked::Error(_)));
        assert_eq!(parse("saved\nkjv.sheaf", &inbox, &refs), Picked::Saved("kjv.sheaf".into()));
        assert_eq!(parse("error\nno", &inbox, &refs), Picked::Error("no".into()));
        let _ = std::fs::remove_dir_all(&d);
    }
}
