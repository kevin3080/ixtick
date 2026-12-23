//! Command-line options that select facts. They only translate to
//! [`FactFilter`], so the command line selects exactly what the library does.

use clap::Args;
use ixtick_core::{ConceptName, FactFilter, FactKind, QueryError, Report};
use jiff::civil;

#[derive(Debug, Default, Args)]
pub(crate) struct FilterArgs {
    /// Keep facts of this concept, such as `Assets` or `us-gaap:Assets`. Repeat it to
    /// keep several concepts.
    #[arg(long = "concept", value_name = "NAME")]
    concepts: Vec<String>,
    /// Keep facts whose concept name contains this text, ignoring case.
    #[arg(long, value_name = "TEXT")]
    contains: Option<String>,
    /// Keep facts at this date, or for a period that ends on it, such as `2026-09-26`.
    #[arg(long, value_name = "DATE")]
    period: Option<civil::Date>,
    /// Keep only numeric facts.
    #[arg(long, conflicts_with = "text")]
    numeric: bool,
    /// Keep only text facts.
    #[arg(long)]
    text: bool,
    /// Keep only facts without dimensions: the statement totals, not their breakdowns.
    #[arg(long)]
    no_dimensions: bool,
}

impl FilterArgs {
    /// The filter these options describe, with concept prefixes resolved in `report`.
    pub(crate) fn to_filter(&self, report: &Report) -> Result<FactFilter, QueryError> {
        let mut filter = FactFilter::new();
        for name in &self.concepts {
            filter = filter.concept(ConceptName::parse(name, report)?);
        }
        if let Some(text) = &self.contains {
            filter = filter.name_contains(text);
        }
        if let Some(date) = self.period {
            filter = filter.period(date);
        }
        if self.numeric {
            filter = filter.kind(FactKind::Numeric);
        }
        if self.text {
            filter = filter.kind(FactKind::Text);
        }
        if self.no_dimensions {
            filter = filter.without_dimensions();
        }
        Ok(filter)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

    use clap::Parser;
    use ixtick_core::QName;
    use jiff::civil::date;

    use super::*;

    #[derive(Debug, Parser)]
    struct Command {
        #[command(flatten)]
        filter: FilterArgs,
    }

    fn parse(args: &[&str]) -> Result<FilterArgs, clap::Error> {
        Command::try_parse_from(std::iter::once("ixtick").chain(args.iter().copied()))
            .map(|command| command.filter)
    }

    fn report() -> Report {
        ixtick_core::read_inline(
            br#"<html xmlns="http://www.w3.org/1999/xhtml"
                xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:us-gaap="http://fasb.org/us-gaap/2026"><body>
              <ix:header><ix:resources><xbrli:context id="c">
                <xbrli:entity><xbrli:identifier scheme="urn:s">1</xbrli:identifier></xbrli:entity>
                <xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period>
              </xbrli:context></ix:resources></ix:header>
              <ix:nonNumeric name="us-gaap:Assets" contextRef="c">x</ix:nonNumeric>
            </body></html>"#,
        )
        .unwrap()
    }

    #[test]
    fn no_options_select_everything() {
        let filter = parse(&[]).unwrap().to_filter(&report()).unwrap();
        assert_eq!(filter, FactFilter::new());
    }

    #[test]
    fn every_option_becomes_a_criterion() {
        let args = parse(&[
            "--concept",
            "Assets",
            "--concept",
            "us-gaap:Liabilities",
            "--contains",
            "ass",
            "--period",
            "2026-09-26",
            "--numeric",
            "--no-dimensions",
        ])
        .unwrap();
        let expected = FactFilter::new()
            .concept(ConceptName::Local("Assets".into()))
            .concept(ConceptName::Qualified(QName::new(
                "http://fasb.org/us-gaap/2026",
                "Liabilities",
            )))
            .name_contains("ass")
            .period(date(2026, 9, 26))
            .kind(FactKind::Numeric)
            .without_dimensions();
        assert_eq!(args.to_filter(&report()).unwrap(), expected);
        let text = parse(&["--text"]).unwrap().to_filter(&report()).unwrap();
        assert_eq!(text, FactFilter::new().kind(FactKind::Text));
    }

    #[test]
    fn rejects_unknown_prefixes_bad_dates_and_both_kinds() {
        let unknown = parse(&["--concept", "ifrs:Assets"]).unwrap();
        assert!(unknown.to_filter(&report()).is_err());
        assert!(parse(&["--period", "26/09/2026"]).is_err());
        assert!(parse(&["--numeric", "--text"]).is_err());
    }
}
