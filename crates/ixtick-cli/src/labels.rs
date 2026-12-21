//! Command-line options that add the labels of the taxonomy to extracted facts.

use clap::Args;
use ixtick_core::{Label, Labeler, QName, Taxonomy};

#[derive(Debug, Default, Args)]
pub(crate) struct LabelArgs {
    /// Add the label of each concept and dimension, from the taxonomy files in the
    /// folder of the document.
    #[arg(long)]
    labels: bool,
    /// The label role: `standard`, `terse`, `verbose`, `total`, `documentation` or a
    /// role URI. Concepts without a label in it get their standard label.
    #[arg(long, value_name = "ROLE", requires = "labels", value_parser = role)]
    label_role: Option<String>,
    /// The label language, such as `en-US`; by default, the first one each concept has.
    #[arg(long, value_name = "TAG", requires = "labels")]
    language: Option<String>,
}

impl LabelArgs {
    /// Whether labels were asked for.
    pub(crate) fn wanted(&self) -> bool {
        self.labels
    }

    /// The labels these options choose from `taxonomy`.
    pub(crate) fn of<'t>(&self, taxonomy: &'t Taxonomy) -> Labels<'t> {
        Labels {
            labeler: taxonomy.labeler(self.language.as_deref()),
            role: self.label_role.clone(),
        }
    }
}

/// The labels a fact output is written with.
pub(crate) struct Labels<'t> {
    labeler: Labeler<'t>,
    role: Option<String>,
}

impl<'t> Labels<'t> {
    /// The label of a fact's concept, in the role asked.
    pub(crate) fn concept(&self, concept: &QName) -> Option<&'t str> {
        self.labeler.text(concept, self.role.as_deref())
    }

    /// The standard label of a dimension or member: the role asked is meant for
    /// concepts, and a terse or total label of an axis reads oddly.
    pub(crate) fn standard(&self, name: &QName) -> Option<&'t str> {
        self.labeler.text(name, None)
    }
}

fn role(name: &str) -> Result<String, String> {
    let role = match name {
        "standard" => Label::STANDARD_ROLE,
        "terse" => Label::TERSE_ROLE,
        "verbose" => Label::VERBOSE_ROLE,
        "total" => Label::TOTAL_ROLE,
        "documentation" => Label::DOCUMENTATION_ROLE,
        uri if uri.contains(':') => uri,
        _ => {
            return Err(
                "expected standard, terse, verbose, total, documentation or a role URI".to_owned(),
            );
        }
    };
    Ok(role.to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

    use clap::Parser;

    use super::*;

    #[derive(Parser)]
    struct Command {
        #[command(flatten)]
        labels: LabelArgs,
    }

    fn parse(args: &[&str]) -> Result<LabelArgs, clap::Error> {
        Command::try_parse_from(std::iter::once("ixtick").chain(args.iter().copied()))
            .map(|command| command.labels)
    }

    #[test]
    fn roles_have_short_names_and_need_labels() {
        let args = parse(&["--labels", "--label-role", "terse"]).unwrap();
        assert_eq!(args.label_role.as_deref(), Some(Label::TERSE_ROLE));
        let uri = "http://example.com/role/custom";
        let args = parse(&["--labels", "--label-role", uri]).unwrap();
        assert_eq!(args.label_role.as_deref(), Some(uri));
        assert!(parse(&["--labels", "--label-role", "short"]).is_err());
        assert!(parse(&["--label-role", "terse"]).is_err());
        assert!(parse(&["--language", "en"]).is_err());
        assert!(!parse(&[]).unwrap().wanted());
    }
}
