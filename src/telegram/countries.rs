//! Calling codes for the introduction screen. Telegram supplies localized names
//! and number patterns; AyuGram's bundled numbers.txt works while connecting.
use grammers_tl_types as tl;

#[derive(Clone, Debug)]
pub struct CallingCode {
    pub iso: String,
    pub name: String,
    pub code: String,
    pub pattern: String,
    prefixes: Vec<String>,
}

pub fn fallback() -> Vec<CallingCode> {
    include_str!("../../.upstream/AyuGramDesktop/Telegram/Resources/numbers.txt")
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(';');
            let code = fields.next()?;
            let iso = fields.next()?;
            let name = fields.next()?;
            let pattern = fields.next().unwrap_or_default();
            Some(CallingCode {
                name: name.into(),
                iso: iso.into(),
                code: code.into(),
                pattern: pattern.split_once(' ').map_or("", |(_, tail)| tail).into(),
                prefixes: Vec::new(),
            })
        })
        .collect()
}

pub fn from_telegram(list: tl::types::help::CountriesList) -> Vec<CallingCode> {
    let mut entries = Vec::new();
    for tl::enums::help::Country::Country(country) in list.countries {
        if country.hidden {
            continue;
        }
        let name = country
            .name
            .filter(|s| !s.is_empty())
            .unwrap_or(country.default_name);
        for tl::enums::help::CountryCode::Code(code) in country.country_codes {
            entries.push(CallingCode {
                iso: country.iso2.clone(),
                name: name.clone(),
                code: code.country_code,
                pattern: code
                    .patterns
                    .unwrap_or_default()
                    .into_iter()
                    .next()
                    .unwrap_or_default(),
                prefixes: code.prefixes.unwrap_or_default(),
            });
        }
    }
    entries
}

pub struct PhoneInput {
    pub countries: Vec<CallingCode>,
    pub iso: String,
    pub code: String,
    pub number: String,
    pub edited: bool,
}

impl Default for PhoneInput {
    fn default() -> Self {
        let mut countries = fallback();
        countries.sort_by_cached_key(|country| country.name.to_lowercase());
        Self {
            countries,
            iso: "US".into(),
            code: "+1".into(),
            number: String::new(),
            edited: false,
        }
    }
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

impl PhoneInput {
    pub fn selected(&self) -> Option<&CallingCode> {
        self.countries
            .iter()
            .find(|c| c.iso == self.iso && self.code.strip_prefix('+') == Some(&c.code))
    }

    pub fn select(&mut self, index: usize) {
        let country = &self.countries[index];
        self.iso.clone_from(&country.iso);
        self.code = format!("+{}", country.code);
    }

    pub fn refresh(&mut self, mut countries: Vec<CallingCode>, nearest: Option<String>) {
        let previous_dial_code = self.selected().map(|c| c.code.clone());
        if !countries.is_empty() {
            countries.sort_by_cached_key(|country| country.name.to_lowercase());
            self.countries = countries;
        }
        if !self.edited
            && let Some(index) =
                nearest.and_then(|iso| self.countries.iter().position(|c| c.iso == iso))
        {
            self.select(index);
        } else if self.edited
            && self.selected().is_none()
            && let Some(previous) = previous_dial_code
        {
            // The bundled list uses some longer codes that Telegram expresses as
            // a shared calling code plus a national prefix.
            self.number = format!("+{previous}{}", digits(&self.number));
            self.update(false);
        }
    }

    pub fn update(&mut self, code_changed: bool) {
        self.edited = true;
        let pasted = self.number.trim_start().starts_with('+');
        let code = digits(&self.code);
        let mut local = digits(&self.number);
        let incoming = if pasted { local.clone() } else { code.clone() };
        // Keep an incomplete calling code in the left field (e.g. +12 on the way to +1242).
        if code_changed
            && !pasted
            && self.countries.iter().any(|c| c.code.starts_with(&incoming))
            && !self.countries.iter().any(|c| c.code == incoming)
        {
            self.iso.clear();
            self.code = format!("+{incoming}");
            return;
        }
        let full = if pasted {
            incoming.clone()
        } else {
            format!("{code}{local}")
        };
        let best = self
            .countries
            .iter()
            .filter(|c| incoming.starts_with(&c.code))
            .max_by_key(|c| {
                let prefix = c
                    .prefixes
                    .iter()
                    .filter(|p| full[c.code.len()..].starts_with(p.as_str()))
                    .map(String::len)
                    .max()
                    .unwrap_or(0);
                (
                    c.code.len() + prefix,
                    c.code.len(),
                    c.iso == self.iso,
                    c.iso == "US" || c.iso == "RU",
                )
            });
        if let Some(c) = best {
            self.iso.clone_from(&c.iso);
            if pasted {
                local = incoming[c.code.len()..].into();
            } else if code_changed && incoming.len() > c.code.len() {
                local.insert_str(0, &incoming[c.code.len()..]);
            }
            self.code = format!("+{}", c.code);
        } else {
            self.iso.clear();
            self.code = format!("+{}", if pasted { &incoming } else { &code });
            if pasted {
                local.clear();
            }
        }
        self.number = local;
    }

    pub fn international(&self) -> Option<String> {
        self.selected()?;
        let local = digits(&self.number);
        let phone = format!("{}{local}", self.code);
        (!local.is_empty() && (7..=15).contains(&(phone.len() - 1))).then_some(phone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn international_paste_and_shared_code_selection() {
        let mut form = PhoneInput::default();
        form.number = "+44 (7700) 900123".into();
        form.update(false);
        assert_eq!(form.code, "+44");
        assert_eq!(form.international().as_deref(), Some("+447700900123"));
        let kz = form.countries.iter().position(|c| c.iso == "KZ").unwrap();
        form.select(kz);
        form.number = "700 123 4567".into();
        form.update(false);
        form.refresh(vec![], Some("RU".into()));
        assert_eq!(form.iso, "KZ");
        assert_eq!(form.international().as_deref(), Some("+77001234567"));
    }
}
