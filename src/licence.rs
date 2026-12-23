//! What the user says about a resource's licence. Never guessed: an item
//! without a choice isn't converted.

/// Every use Sheaf names (`license.permitted_uses`).
pub const ALL_USES: &str = "display,redistribute,modify,commercial,ai-ingest";

/// The note kept with a personal copy (the same words as `sheaf-epub --personal`).
pub const PERSONAL_NOTE: &str = "Converted from the owner's own copy for their personal reading. Not to be shared.";

/// Licences offered in the list; any other SPDX id can be typed.
pub const COMMON: &[&str] = &[
    "CC0-1.0",
    "CC-BY-4.0",
    "CC-BY-SA-4.0",
    "CC-BY-NC-4.0",
    "CC-BY-NC-SA-4.0",
    "CC-BY-ND-4.0",
    "CC-BY-NC-ND-4.0",
    "CC-BY-3.0",
    "CC-BY-SA-3.0",
    "GFDL-1.3-or-later",
    "GPL-2.0-or-later",
    "MIT",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Nothing chosen yet.
    Unset,
    /// The licence the source states plainly (SWORD's `DistributionLicense`).
    Stated,
    PublicDomain,
    /// The user's own copy, for their own reading only.
    Personal,
    /// An SPDX licence the user types or picks.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uses {
    pub redistribute: bool,
    pub modify: bool,
    pub commercial: bool,
    /// `ai-ingest`: study assistants may read it.
    pub ai: bool,
}

impl Uses {
    pub const ALL: Uses = Uses { redistribute: true, modify: true, commercial: true, ai: true };

    /// What a licence usually allows, as a starting point the user can change.
    pub fn for_spdx(spdx: &str) -> Uses {
        let s = spdx.to_ascii_uppercase();
        Uses { redistribute: true, modify: !s.contains("-ND"), commercial: !s.contains("-NC"), ai: true }
    }

    pub fn as_list(&self) -> String {
        let mut v = vec!["display"];
        for (on, name) in [(self.redistribute, "redistribute"), (self.modify, "modify"), (self.commercial, "commercial"), (self.ai, "ai-ingest")] {
            if on {
                v.push(name);
            }
        }
        v.join(",")
    }
}

/// The licence part of an item, as edited in the window.
#[derive(Debug, Clone, PartialEq)]
pub struct LicenceEdit {
    pub choice: Choice,
    /// With [`Choice::Other`].
    pub spdx: String,
    pub uses: Uses,
    /// Why the licence applies; kept with the file (`license.notes`).
    pub notes: String,
    /// The SPDX id the source states plainly, if it does.
    pub stated: Option<String>,
}

/// A resolved licence, ready for an importer.
#[derive(Debug, Clone, PartialEq)]
pub struct Licence {
    pub spdx: String,
    pub permitted_uses: String,
    pub notes: Option<String>,
}

impl LicenceEdit {
    pub fn new(stated: Option<String>) -> Self {
        let choice = if stated.is_some() { Choice::Stated } else { Choice::Unset };
        LicenceEdit { choice, spdx: String::new(), uses: Uses::ALL, notes: String::new(), stated }
    }

    pub fn resolve(&self) -> Result<Licence, String> {
        let notes = Some(self.notes.trim().to_string()).filter(|n| !n.is_empty());
        match self.choice {
            Choice::Unset => Err("choose a licence first".into()),
            Choice::Stated => match &self.stated {
                Some(s) => Ok(Licence { spdx: s.clone(), permitted_uses: ALL_USES.into(), notes }),
                None => Err("the source states no licence: choose one".into()),
            },
            Choice::PublicDomain => Ok(Licence { spdx: "LicenseRef-public-domain".into(), permitted_uses: ALL_USES.into(), notes }),
            Choice::Personal => Ok(Licence {
                spdx: "LicenseRef-personal-copy".into(),
                permitted_uses: "display".into(),
                notes: Some(notes.unwrap_or_else(|| PERSONAL_NOTE.into())),
            }),
            Choice::Other => {
                let spdx = self.spdx.trim();
                check_spdx(spdx)?;
                Ok(Licence { spdx: spdx.to_string(), permitted_uses: self.uses.as_list(), notes })
            }
        }
    }

    /// One line for the item's summary.
    pub fn summary(&self) -> String {
        match self.choice {
            Choice::Unset => "no licence chosen".into(),
            Choice::Stated => match self.stated.as_deref() {
                Some("LicenseRef-public-domain") => "public domain (as the source states)".into(),
                s => format!("{} (as the source states)", s.unwrap_or("?")),
            },
            Choice::PublicDomain => "public domain".into(),
            Choice::Personal => "my own copy, not to be shared".into(),
            Choice::Other if self.spdx.trim().is_empty() => "no licence chosen".into(),
            Choice::Other => self.spdx.trim().to_string(),
        }
    }
}

/// A plausible SPDX expression: ids, `LicenseRef-…`, `AND`/`OR`/`WITH` and
/// brackets. Not the full grammar, but it refuses prose like "free to use".
pub fn check_spdx(s: &str) -> Result<(), String> {
    if s.is_empty() {
        return Err("type the licence's SPDX identifier, e.g. CC-BY-SA-4.0".into());
    }
    let spaced = s.replace('(', " ( ").replace(')', " ) ");
    let mut want_id = true;
    for t in spaced.split_whitespace() {
        match t {
            "(" | ")" => {}
            "AND" | "OR" | "WITH" if !want_id => want_id = true,
            _ if want_id && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')) && t.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) => {
                want_id = false
            }
            _ => return Err(format!("{s:?} isn't an SPDX licence identifier (e.g. CC-BY-SA-4.0; see spdx.org/licenses)")),
        }
    }
    if want_id {
        return Err(format!("{s:?} is unfinished: an identifier must follow AND, OR or WITH"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_guessed() {
        assert!(LicenceEdit::new(None).resolve().is_err());
        let mut e = LicenceEdit::new(None);
        e.choice = Choice::Other;
        assert!(e.resolve().is_err(), "an empty SPDX id is refused");
        e.spdx = "free to use".into();
        assert!(e.resolve().is_err());
        e.spdx = "CC-BY-NC-SA-4.0".into();
        e.uses = Uses::for_spdx(&e.spdx);
        let l = e.resolve().unwrap();
        assert_eq!(l.permitted_uses, "display,redistribute,modify,ai-ingest");
    }

    #[test]
    fn personal_copy_is_display_only() {
        let mut e = LicenceEdit::new(Some("CC0-1.0".into()));
        assert_eq!(e.resolve().unwrap().spdx, "CC0-1.0");
        e.choice = Choice::Personal;
        let l = e.resolve().unwrap();
        assert_eq!((l.spdx.as_str(), l.permitted_uses.as_str()), ("LicenseRef-personal-copy", "display"));
        assert_eq!(l.notes.as_deref(), Some(PERSONAL_NOTE));
    }

    #[test]
    fn spdx_shapes() {
        for ok in ["MIT", "GPL-2.0-or-later", "LicenseRef-public-domain", "MIT OR Apache-2.0", "(MIT AND CC-BY-4.0)", "GPL-2.0-only WITH Classpath-exception-2.0"] {
            assert!(check_spdx(ok).is_ok(), "{ok}");
        }
        for bad in ["", "Public Domain", "MIT OR", "AND MIT", "-x", "copyrighted, free"] {
            assert!(check_spdx(bad).is_err(), "{bad}");
        }
    }
}
