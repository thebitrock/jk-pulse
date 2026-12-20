//! The window's language. Every visible text is an `(en, uk)` pair at the call site, through
//! `Lang::t`; the field table's labels already carry both.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Uk,
    En,
}

impl Lang {
    /// Ukrainian when the locale (LC_ALL, else LC_MESSAGES, else LANG) is Ukrainian or Russian,
    /// otherwise English.
    pub fn from_env() -> Lang {
        Lang::from_vars(|k| std::env::var(k).ok())
    }

    /// `from_env` with the variables read through `get` (tests).
    fn from_vars(get: impl Fn(&str) -> Option<String>) -> Lang {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|k| get(k).filter(|v| !v.is_empty()))
            .unwrap_or_default();
        if locale.starts_with("uk") || locale.starts_with("ru") { Lang::Uk } else { Lang::En }
    }

    pub fn t<'a>(self, en: &'a str, uk: &'a str) -> &'a str {
        match self {
            Lang::En => en,
            Lang::Uk => uk,
        }
    }

    /// A group name of the field table (English) in this language; the settings groups' short
    /// Ukrainian names are the approved mock-up's.
    #[allow(dead_code)] // until the Settings page uses it
    pub fn group(self, g: &str) -> &str {
        if self == Lang::En {
            return g;
        }
        match g {
            "Cells" => "Комірки",
            "Status" => "Стан",
            "Basic" => "Основні",
            "Active Balancer" => "Балансир",
            "Voltage" => "Напруга",
            "Current" => "Струм",
            "Temperature" => "Температура",
            "Short Circuit" => "Коротке замикання",
            "Heating" => "Нагрів",
            "Alarm and Emergency" => "Тривоги, аварійний пуск",
            "Smart Sleep" => "Сон",
            "Data and Communication" => "Зв'язок",
            "Charge Control" => "Заряд",
            "Factory" => "Заводські",
            "Wire Resistance" => "Опір дротів",
            "Device" => "Пристрій",
            _ => g,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkble::fields::FIELDS;

    #[test]
    fn lang_from_env() {
        let with = |lang: &'static str| {
            Lang::from_vars(move |k| (k == "LANG").then(|| lang.to_string()))
        };
        assert_eq!(with("uk_UA.UTF-8"), Lang::Uk);
        assert_eq!(with("ru_RU.UTF-8"), Lang::Uk);
        assert_eq!(with("en_US.UTF-8"), Lang::En);
        assert_eq!(Lang::from_vars(|_| None), Lang::En);
        // LC_ALL comes first; an empty one counts as unset.
        let vars = |all: &'static str| {
            move |k: &str| match k {
                "LC_ALL" => Some(all.to_string()),
                "LANG" => Some("uk_UA.UTF-8".to_string()),
                _ => None,
            }
        };
        assert_eq!(Lang::from_vars(vars("en_GB.UTF-8")), Lang::En);
        assert_eq!(Lang::from_vars(vars("")), Lang::Uk);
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
