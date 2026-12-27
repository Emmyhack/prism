//! The font families Prism draws text in (`docs/QUESTIONS.md`, "Caption and
//! title fonts"). Each is packaged with Prism in regular and bold under the
//! SIL Open Font License, so a project draws the same on every computer
//! without asking the system for fonts.

/// A packaged font family.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum FontFamily {
    /// Inter, a plain sans serif: the default.
    #[default]
    Inter,
    /// Montserrat, a wide geometric sans serif.
    Montserrat,
    /// Oswald, a tall condensed sans serif.
    Oswald,
    /// Merriweather, a sturdy serif.
    Merriweather,
    /// `JetBrains Mono`, with every letter the same width.
    JetBrainsMono,
}

impl FontFamily {
    /// Every packaged family, in the order menus list them.
    pub const ALL: [Self; 5] = [
        Self::Inter,
        Self::Montserrat,
        Self::Oswald,
        Self::Merriweather,
        Self::JetBrainsMono,
    ];

    /// The family's name, as saved in projects and shown in menus.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Inter => "Inter",
            Self::Montserrat => "Montserrat",
            Self::Oswald => "Oswald",
            Self::Merriweather => "Merriweather",
            Self::JetBrainsMono => "JetBrains Mono",
        }
    }

    /// The packaged family with this name, ignoring case and spaces; none
    /// for a family Prism does not package.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let squeezed = |text: &str| {
            text.chars()
                .filter(|letter| !letter.is_whitespace())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        let wanted = squeezed(name);
        Self::ALL
            .into_iter()
            .find(|family| squeezed(family.name()) == wanted)
    }

    /// The family a title's saved name draws in: Inter when Prism does not
    /// package it.
    #[must_use]
    pub fn resolve(name: &str) -> Self {
        Self::from_name(name).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::FontFamily;

    #[test]
    fn names_round_trip_and_unknown_families_draw_in_inter() {
        for family in FontFamily::ALL {
            assert_eq!(FontFamily::from_name(family.name()), Some(family));
        }
        assert_eq!(
            FontFamily::from_name("jetbrainsmono"),
            Some(FontFamily::JetBrainsMono)
        );
        assert_eq!(FontFamily::from_name(" OSWALD "), Some(FontFamily::Oswald));
        assert_eq!(FontFamily::from_name("Comic Sans"), None);
        assert_eq!(FontFamily::resolve("Comic Sans"), FontFamily::Inter);
    }
}
