//! The window's language. Every visible text is an `(en, uk)` pair at the call site, through
//! `Lang::t`; the field table's labels already carry both. Also the numbers' shared forms.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Uk,
    En,
}

impl Lang {
    /// Ukrainian when the locale is Ukrainian or Russian, otherwise English. The locale: LC_ALL,
    /// else LC_MESSAGES, else LANG; with none of them set (Windows, a macOS app started from
    /// Finder), the system's own (`sys_locale`).
    pub fn from_env() -> Lang {
        Lang::from_vars(|k| std::env::var(k).ok(), sys_locale::get_locale())
    }

    /// `from_env` with the variables read through `get` and the system's locale `os` (tests).
    fn from_vars(get: impl Fn(&str) -> Option<String>, os: Option<String>) -> Lang {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|k| get(k).filter(|v| !v.is_empty()))
            .or(os)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if locale.starts_with("uk") || locale.starts_with("ru") { Lang::Uk } else { Lang::En }
    }

    /// This language's code, as the file of what the window remembers has it (`prefs`).
    pub fn code(self) -> &'static str {
        self.t("en", "uk")
    }

    /// The language of a `code`.
    pub fn from_code(code: &str) -> Option<Lang> {
        [Lang::En, Lang::Uk].into_iter().find(|l| l.code() == code)
    }

    pub fn t<'a>(self, en: &'a str, uk: &'a str) -> &'a str {
        match self {
            Lang::En => en,
            Lang::Uk => uk,
        }
    }

    /// A unit of the field table ("V", "mΩ") as this language writes it.
    pub fn unit(self, u: &str) -> &str {
        self.t(u, jkpulse::fields::unit_uk(u))
    }

    /// A value `Field::show` gave ("53.229 V", "-5.0 °C") with this language's unit and a
    /// typographic minus, and an absent sensor's "NA" as «немає».
    pub fn shown(self, v: &str, unit: &str) -> String {
        if v == "NA" {
            return self.t("NA", "немає").into();
        }
        let v = match v.strip_suffix(unit) {
            Some(n) if !unit.is_empty() => format!("{n}{}", self.unit(unit)),
            _ => v.to_string(),
        };
        v.replace('-', "\u{2212}")
    }

    /// A duration as FlatJack writes it: "3 d 4 h", "2 h 15 min", "8 min", "< 1 min".
    pub fn dur(self, d: Duration) -> String {
        let s = d.as_secs();
        let (days, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
        let (d_, h_, m_) = (self.t("d", "д"), self.t("h", "год"), self.t("min", "хв"));
        match () {
            _ if days > 0 => format!("{days} {d_} {h} {h_}"),
            _ if h > 0 => format!("{h} {h_} {m} {m_}"),
            _ if m > 0 => format!("{m} {m_}"),
            _ => format!("< 1 {m_}"),
        }
    }

    /// A group name of the field table (English) in this language (`fields::group_uk`).
    pub fn group(self, g: &str) -> &str {
        match self {
            Lang::En => g,
            Lang::Uk => jkpulse::fields::group_uk(g),
        }
    }
}

/// `x` with `d` decimals and its sign: "+1.50", "−1.50" (U+2212), and "0.00" for what rounds
/// to zero.
pub fn signed(x: f64, d: usize) -> String {
    let s = format!("{:.d$}", x.abs());
    if s.bytes().all(|b| b == b'0' || b == b'.') {
        s
    } else if x > 0.0 {
        format!("+{s}")
    } else {
        format!("\u{2212}{s}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkpulse::fields::FIELDS;

    #[test]
    fn numbers_as_the_pages_write_them() {
        let m = |s: u64| Lang::Uk.dur(Duration::from_secs(s));
        assert_eq!(m(8 * 60 + 59), "8 хв");
        assert_eq!((m(59), Lang::En.dur(Duration::ZERO)), ("< 1 хв".into(), "< 1 min".into()));
        assert_eq!(m(2 * 3600 + 15 * 60), "2 год 15 хв");
        assert_eq!(Lang::En.dur(Duration::from_secs(3 * 86400 + 4 * 3600 + 7)), "3 d 4 h");
        assert_eq!(signed(1.5, 2), "+1.50");
        assert_eq!(signed(-1.0, 0), "\u{2212}1");
        assert_eq!((signed(-0.004, 2), signed(0.0, 0)), ("0.00".into(), "0".into()));
        assert_eq!(Lang::Uk.shown("53.229 V", "V"), "53.229 В");
        assert_eq!(Lang::Uk.shown("-5.0 °C", "°C"), "\u{2212}5.0 °C");
        assert_eq!(Lang::En.shown("98 %", "%"), "98 %");
        let na = (Lang::Uk.shown("NA", "°C"), Lang::En.shown("NA", "°C"));
        assert_eq!(na, ("немає".into(), "NA".into()));
    }

    #[test]
    fn lang_from_env() {
        let with = |lang: &'static str| {
            Lang::from_vars(move |k| (k == "LANG").then(|| lang.to_string()), None)
        };
        assert_eq!(with("uk_UA.UTF-8"), Lang::Uk);
        assert_eq!(with("ru_RU.UTF-8"), Lang::Uk);
        assert_eq!(with("en_US.UTF-8"), Lang::En);
        assert_eq!(Lang::from_vars(|_| None, None), Lang::En);
        // LC_ALL comes first; an empty one counts as unset.
        let vars = |all: &'static str| {
            move |k: &str| match k {
                "LC_ALL" => Some(all.to_string()),
                "LANG" => Some("uk_UA.UTF-8".to_string()),
                _ => None,
            }
        };
        assert_eq!(Lang::from_vars(vars("en_GB.UTF-8"), None), Lang::En);
        assert_eq!(Lang::from_vars(vars(""), None), Lang::Uk);
    }

    /// Windows and a Finder-started macOS app set none of the variables: the system's locale
    /// (a BCP 47 tag) decides. A variable that is set still wins over it.
    #[test]
    fn lang_from_os_locale() {
        let os = |tag: Option<&str>| Lang::from_vars(|_| None, tag.map(String::from));
        assert_eq!(os(Some("uk-UA")), Lang::Uk);
        assert_eq!(os(Some("ru-RU")), Lang::Uk);
        assert_eq!(os(Some("en-US")), Lang::En);
        assert_eq!(os(None), Lang::En);
        let lang = |v: &'static str| move |k: &str| (k == "LANG").then(|| v.to_string());
        assert_eq!(Lang::from_vars(lang("en_US.UTF-8"), Some("uk-UA".into())), Lang::En);
        assert_eq!(Lang::from_vars(lang("uk_UA.UTF-8"), Some("en-US".into())), Lang::Uk);
        // An empty variable counts as unset: the system's locale then.
        assert_eq!(Lang::from_vars(lang(""), Some("uk-UA".into())), Lang::Uk);
    }

    #[test]
    fn every_group_has_ukrainian_name() {
        for f in FIELDS {
            let uk = Lang::Uk.group(f.group);
            assert!(!uk.is_empty() && uk != f.group, "{}: {:?} → {uk:?}", f.key, f.group);
            assert_eq!(Lang::En.group(f.group), f.group);
        }
    }
}
