use std::collections::HashMap;

use super::{Label, QName, Taxonomy};

/// The labels of a taxonomy indexed by concept, to look up the label of each fact in
/// a chosen language. Build it once with [`Taxonomy::labeler`].
///
/// ```
/// use ixtick_core::{Label, QName, Taxonomy};
///
/// let assets = QName::new("urn:ex", "Assets");
/// let label = |role: &str, language: &str, text: &str| Label {
///     concept: assets.clone(),
///     role: role.into(),
///     language: Some(language.into()),
///     text: text.into(),
/// };
/// let taxonomy = Taxonomy {
///     labels: vec![
///         label(Label::STANDARD_ROLE, "es", "Activos"),
///         label(Label::STANDARD_ROLE, "en-US", "Assets"),
///         label(Label::TOTAL_ROLE, "en-US", "Total assets"),
///     ],
///     ..Taxonomy::default()
/// };
/// let labeler = taxonomy.labeler(Some("en"));
/// assert_eq!(labeler.text(&assets, None), Some("Assets"));
/// assert_eq!(labeler.text(&assets, Some(Label::TOTAL_ROLE)), Some("Total assets"));
/// assert_eq!(labeler.text(&assets, Some(Label::TERSE_ROLE)), Some("Assets"));
/// ```
#[derive(Debug, Clone)]
pub struct Labeler<'t> {
    language: Option<String>,
    labels: HashMap<&'t QName, Vec<&'t Label>>,
}

impl Taxonomy {
    /// The labels of this taxonomy in `language`, a BCP 47 tag such as `en-US`
    /// compared case-insensitively, or in the first language each concept has when
    /// `None`.
    #[must_use]
    pub fn labeler(&self, language: Option<&str>) -> Labeler<'_> {
        let mut labels: HashMap<&QName, Vec<&Label>> = HashMap::new();
        for label in &self.labels {
            labels.entry(&label.concept).or_default().push(label);
        }
        Labeler {
            language: language.map(str::to_lowercase),
            labels,
        }
    }
}

impl<'t> Labeler<'t> {
    /// The label of `concept` in `role`, or its standard label when it has none in
    /// that role or `role` is `None`. Of the labels in the role, the one in the
    /// language asked wins; then one in a more general language (`en` for `en-US`),
    /// a more specific one (`en-US` for `en`), another region of the same language,
    /// and finally any language. Ties go to the first in document order.
    #[must_use]
    pub fn label(&self, concept: &QName, role: Option<&str>) -> Option<&'t Label> {
        let labels = self.labels.get(concept)?;
        role.and_then(|role| self.in_role(labels, role))
            .or_else(|| self.in_role(labels, Label::STANDARD_ROLE))
    }

    /// The text of [`Labeler::label`].
    #[must_use]
    pub fn text(&self, concept: &QName, role: Option<&str>) -> Option<&'t str> {
        self.label(concept, role).map(|label| label.text.as_str())
    }

    fn in_role(&self, labels: &[&'t Label], role: &str) -> Option<&'t Label> {
        labels
            .iter()
            .filter(|label| label.role == role)
            .min_by_key(|label| self.closeness(label.language.as_deref()))
            .copied()
    }

    /// How far a label's language is from the one asked: lower is closer.
    fn closeness(&self, language: Option<&str>) -> (u8, usize) {
        let Some(asked) = self.language.as_deref() else {
            return (0, 0);
        };
        let Some(language) = language.map(str::to_lowercase) else {
            return (5, 0);
        };
        let distance = asked.len().abs_diff(language.len());
        if language == asked {
            (0, 0)
        } else if is_subtag_prefix(&language, asked) {
            (1, distance)
        } else if is_subtag_prefix(asked, &language) {
            (2, distance)
        } else if primary(&language) == primary(asked) {
            (3, 0)
        } else {
            (4, 0)
        }
    }
}

/// Whether `general` is `specific` without some of its last subtags.
fn is_subtag_prefix(general: &str, specific: &str) -> bool {
    specific
        .strip_prefix(general)
        .is_some_and(|rest| rest.starts_with('-'))
}

fn primary(language: &str) -> &str {
    language.split('-').next().unwrap_or(language)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(local: &str) -> QName {
        QName::new("urn:ex", local)
    }

    fn label(role: &str, language: Option<&str>, text: &str) -> Label {
        Label {
            concept: name("Assets"),
            role: role.to_owned(),
            language: language.map(str::to_owned),
            text: text.to_owned(),
        }
    }

    fn taxonomy(languages: &[Option<&str>]) -> Taxonomy {
        Taxonomy {
            labels: languages
                .iter()
                .map(|language| label(Label::STANDARD_ROLE, *language, language.unwrap_or("none")))
                .collect(),
            ..Taxonomy::default()
        }
    }

    fn text(languages: &[Option<&str>], asked: Option<&str>) -> Option<String> {
        let taxonomy = taxonomy(languages);
        let found = taxonomy.labeler(asked).text(&name("Assets"), None);
        found.map(str::to_owned)
    }

    #[test]
    fn the_closest_language_wins() {
        let all = [
            Some("fr"),
            Some("en-GB"),
            Some("en-US-x-a"),
            Some("en"),
            Some("en-US"),
        ];
        assert_eq!(text(&all, Some("EN-us")).as_deref(), Some("en-US"));
        assert_eq!(text(&all[..4], Some("en-US")).as_deref(), Some("en"));
        assert_eq!(text(&all[..3], Some("en-US")).as_deref(), Some("en-US-x-a"));
        assert_eq!(text(&all[..2], Some("en-US")).as_deref(), Some("en-GB"));
        assert_eq!(text(&all[..1], Some("en-US")).as_deref(), Some("fr"));
        assert_eq!(text(&[None, Some("fr")], Some("en")).as_deref(), Some("fr"));
        assert_eq!(text(&[None], Some("en")).as_deref(), Some("none"));
        assert_eq!(text(&all, None).as_deref(), Some("fr"));
        assert_eq!(
            text(&[Some("english")], Some("en")).as_deref(),
            Some("english")
        );
    }

    #[test]
    fn a_missing_role_falls_back_to_the_standard_label() {
        let taxonomy = Taxonomy {
            labels: vec![
                label(Label::TERSE_ROLE, Some("en"), "Terse"),
                label(Label::STANDARD_ROLE, Some("en"), "Standard"),
            ],
            ..Taxonomy::default()
        };
        let labeler = taxonomy.labeler(Some("en"));
        let assets = name("Assets");
        assert_eq!(
            labeler.text(&assets, Some(Label::TERSE_ROLE)),
            Some("Terse")
        );
        assert_eq!(
            labeler.text(&assets, Some(Label::VERBOSE_ROLE)),
            Some("Standard")
        );
        assert_eq!(labeler.text(&assets, None), Some("Standard"));
        assert_eq!(labeler.text(&name("Cash"), None), None);
        let terse_only = Taxonomy {
            labels: vec![label(Label::TERSE_ROLE, Some("en"), "Terse")],
            ..Taxonomy::default()
        };
        assert_eq!(terse_only.labeler(None).text(&assets, None), None);
    }
}
