//! Names mapped to codes through tables of patterns. When several patterns match,
//! the first one in the table wins, so table order matters.

use std::sync::LazyLock;

use regex::RegexSet;

type Table = [(&'static str, &'static str)];

static STATES: LazyLock<RegexSet> = LazyLock::new(|| patterns(&STATE_CODES));
static EXCHANGES: LazyLock<RegexSet> = LazyLock::new(|| patterns(&EXCHANGE_CODES));
static FILER_CATEGORIES: LazyLock<RegexSet> = LazyLock::new(|| patterns(&FILER_CATEGORY_CODES));

/// `boolballotbox`: `☐` is `false`; `☑` and `☒` are `true`.
pub(super) fn ballot_box_boolean(input: &str) -> Option<String> {
    ballot_box(input).map(|checked| checked.to_string())
}

/// `yesnoballotbox`: `☐` is `No`; `☑` and `☒` are `Yes`.
pub(super) fn ballot_box_yes_no(input: &str) -> Option<String> {
    ballot_box(input).map(|checked| if checked { "Yes" } else { "No" }.to_owned())
}

/// `stateprovnameen`: the two-letter code of a U.S. state or territory or a Canadian
/// province, such as `NY` for `New York`.
pub(super) fn state_or_province(input: &str) -> Option<String> {
    code(&STATES, &STATE_CODES, input)
}

/// `exchnameen`: the code of a U.S. national securities exchange, such as `NASDAQ`
/// for `The Nasdaq Stock Market LLC`.
pub(super) fn exchange(input: &str) -> Option<String> {
    code(&EXCHANGES, &EXCHANGE_CODES, input)
}

/// `entityfilercategoryen`: the filer category, such as `Large Accelerated Filer`.
pub(super) fn filer_category(input: &str) -> Option<String> {
    code(&FILER_CATEGORIES, &FILER_CATEGORY_CODES, input)
}

fn ballot_box(input: &str) -> Option<bool> {
    match input {
        "\u{2610}" => Some(false),
        "\u{2611}" | "\u{2612}" => Some(true),
        _ => None,
    }
}

/// Compiles the patterns of a table into a set, each anchored to the whole input.
fn patterns(table: &Table) -> RegexSet {
    #[expect(
        clippy::expect_used,
        reason = "tables are constants exercised by unit tests; a failure is a programming error"
    )]
    RegexSet::new(table.iter().map(|(pattern, _)| format!("^(?:{pattern})$")))
        .expect("constant patterns compile")
}

fn code(patterns: &RegexSet, table: &Table, input: &str) -> Option<String> {
    let index = patterns.matches(input).iter().next()?;
    table.get(index).map(|(_, code)| (*code).to_owned())
}

const STATE_CODES: [(&str, &str); 70] = [
    (r"[Aa]labama", "AL"),
    (r"[Aa]laska", "AK"),
    (r"[Aa]rizona", "AZ"),
    (r"[Aa]rkansas", "AR"),
    (r"[Cc]alifornia", "CA"),
    (r"[Cc]olorado", "CO"),
    (r"[Cc]onnecticut", "CT"),
    (r"[Dd]elaware", "DE"),
    (r"[Ff]lorida", "FL"),
    (r"[Gg]eorgia", "GA"),
    (r"[Hh]awaii", "HI"),
    (r"[Ii]daho", "ID"),
    (r"[Ii]llinois", "IL"),
    (r"[Ii]ndiana", "IN"),
    (r"[Ii]owa", "IA"),
    (r"[Kk]ansas", "KS"),
    (r"[Kk]entucky", "KY"),
    (r"[Ll]ouisiana", "LA"),
    (r"[Mm]aine", "ME"),
    (r"[Mm]aryland", "MD"),
    (r"[Mm]assachusetts", "MA"),
    (r"[Mm]ichigan", "MI"),
    (r"[Mm]innesota", "MN"),
    (r"[Mm]ississippi", "MS"),
    (r"[Mm]issouri", "MO"),
    (r"[Mm]ontana", "MT"),
    (r"[Nn]ebraska", "NE"),
    (r"[Nn]evada", "NV"),
    (r"[Nn]ew\s+[Hh]ampshire", "NH"),
    (r"[Nn]ew\s+[Jj]ersey", "NJ"),
    (r"[Nn]ew\s+[Mm]exico", "NM"),
    (r"[Nn]ew\s+[Yy]ork", "NY"),
    (r"[Nn]orth\s+[Cc]arolina", "NC"),
    (r"[Nn]orth\s+[Dd]akota", "ND"),
    (r"[Oo]hio", "OH"),
    (r"[Oo]klahoma", "OK"),
    (r"[Oo]regon", "OR"),
    (r"[Pp]ennsylvania", "PA"),
    (r"[Rr]hode\s+[Ii]sland", "RI"),
    (r"[Ss]outh\s+[Cc]arolina", "SC"),
    (r"[Ss]outh\s+[Dd]akota", "SD"),
    (r"[Tt]ennessee", "TN"),
    (r"[Tt]exas", "TX"),
    (r"[Uu]tah", "UT"),
    (r"[Vv]ermont", "VT"),
    (r"[Vv]irginia", "VA"),
    (r"[Ww]ashington", "WA"),
    (r"[Ww]est\s+[Vv]irginia", "WV"),
    (r"[Ww]isconsin", "WI"),
    (r"[Ww]yoming", "WY"),
    (r"[Dd]istrict\s+[Oo]f\s+[Cc]olumbia", "DC"),
    (r"([Aa]merican\s+)?[Ss]amoa", "AS"),
    (r"[Gg]uam", "GU"),
    (r"[Nn]orthern\s+[Mm]ariana\s+[Ii]slands", "MP"),
    (r"[Pp]uerto\s+[Rr]ico", "PR"),
    (
        r"[Uu]nited\s+[Ss]tates\s+[Mm]inor\s+[Oo]utlying\s+[Ii]slands",
        "UM",
    ),
    (r"[Vv]irgin\s+[Ii]slands,\s+U[.]S[.]", "VI"),
    (r"[Aa]lberta", "AB"),
    (r"[Bb]ritish\s+[Cc]olumbia", "BC"),
    (r"[Mm]anitoba", "MB"),
    (r"[Nn]ew\s+[Bb]runswick", "NB"),
    (r"[Nn]ewfoundland(\s+[Aa]nd\s+[Ll]abrador)?", "NL"),
    (r"[Nn]ova\s+[Ss]cotia", "NS"),
    (r"[Nn]orthwest\s+[Tt]erritories", "NT"),
    (r"[Nn]unavut", "NU"),
    (r"[Oo]ntario", "ON"),
    (r"[Pp]rince\s+[Ee]dward\s+[Ii]sland", "PE"),
    (r"[Qq]u[eé]bec", "QC"),
    (r"[Ss]askatchewan", "SK"),
    (r"[Yy]ukon", "YT"),
];

const EXCHANGE_CODES: [(&str, &str); 21] = [
    (
        r"([Tt]he\s+)?[Bb][Oo][Xx]\s+[Ee]xchange(,?\s+[Ll][Ll][Cc])?",
        "BOX",
    ),
    (
        r"([Tt]he\s+)?[Cc]boe\s+[Bb][Yy][Xx]\s+[Ee]xchange(,?\s+[Ii]nc[.]?)?",
        "CboeBYX",
    ),
    (
        r"([Tt]he\s+)?[Cc]boe\s+[Bb][Zz][Xx]\s+[Ee]xchange(,?\s+[Ii]nc[.]?)?",
        "CboeBZX",
    ),
    (
        r"([Tt]he\s+)?[Cc]boe\s+[Cc]2\s+[Ee]xchange(,?\s+[Ii]nc[.]?)?",
        "C2",
    ),
    (
        r"([Tt]he\s+)?[Cc]boe\s+[Ee][Dd][Gg][Aa]\s+[Ee]xchange(,?\s+[Ii]nc[.]?)?",
        "CboeEDGA",
    ),
    (
        r"([Tt]he\s+)?[Cc]boe\s+[Ee][Dd][Gg][Xx]\s+[Ee]xchange(,?\s+[Ii]nc[.]?)?",
        "CboeEDGX",
    ),
    (
        r"([Tt]he\s+)?[Cc]boe\s+[Ee]xchange(,?\s+[Ii]nc[.]?)?",
        "CBOE",
    ),
    (
        r"([Tt]he\s+)?[Cc]hicago\s+[Ss]tock\s+[Ee]xchange(,?\s+[Ii]nc[.]?)?",
        "CHX",
    ),
    (
        r"([Tt]he\s+)?[Ii]nvestors\s+[Ee]xchange(,?\s+[Ll][Ll][Cc])?",
        "IEX",
    ),
    (
        r"([Tt]he\s+)?[Mm]iami\s+[Ii]nternational\s+[Ss]ecurities\s+[Ee]xchange(,?\s+[Ll][Ll][Cc])?",
        "MIAX",
    ),
    (
        r"([Tt]he\s+)?[Mm]IAX\s+[Pp]EARL(,?\s+[Ll][Ll][Cc])?",
        "PEARL",
    ),
    (
        r"([Tt]he\s+)?[Nn][Aa][Ss][Dd][Aa][Qq]\s+[Bb][Xx](,?\s+[Ii]nc[.]?)?",
        "BX",
    ),
    (
        r"([Tt]he\s+)?[Nn][Aa][Ss][Dd][Aa][Qq]\s+[Gg][Ee][Mm][Xx](,?\s+[Ll][Ll][Cc])?",
        "GEMX",
    ),
    (
        r"([Tt]he\s+)?[Nn][Aa][Ss][Dd][Aa][Qq]\s+[Ii][Ss][Ee](,?\s+[Ll][Ll][Cc])?",
        "ISE",
    ),
    (
        r"([Tt]he\s+)?[Nn][Aa][Ss][Dd][Aa][Qq]\s+[Mm][Rr][Xx](,?\s+[Ll][Ll][Cc])?",
        "MRX",
    ),
    (
        r"[Nn][Aa][Ss][Dd][Aa][Qq]\s+[Pp][Hh][Ll][Xx](,?\s+[Ll][Ll][Cc])?",
        "Phlx",
    ),
    (
        r"([Tt]he\s+)?[Nn][Yy][Ss][Ee]|([Tt]he\s+)?[Nn]ew\s+[Yy]ork\s+[Ss]tock\s+[Ee]xchange(,?\s+[Ll][Ll][Cc])?",
        "NYSE",
    ),
    (
        r"([Tt]he\s+)?[Nn][Yy][Ss][Ee]\s+[Aa]merican(,?\s+[Ll][Ll][Cc])?",
        "NYSEAMER",
    ),
    (
        r"([Tt]he\s+)?[Nn][Yy][Ss][Ee]\s+[Aa]rca(,?\s+[Ii]nc[.]?)?",
        "NYSEArca",
    ),
    (
        r"([Tt]he\s+)?[Nn][Yy][Ss][Ee]\s+[Nn]ational(,?\s+[Ii]nc[.]?)?",
        "NYSENAT",
    ),
    (
        r"([Tt]he\s+)?[Nn][Aa][Ss][Dd][Aa][Qq](\s+([Ss]tock|[Gg]lobal(\s+[Ss]elect)?)\s+[Mm]arket(,?\s+[Ll][Ll][Cc])?)?",
        "NASDAQ",
    ),
];

const FILER_CATEGORY_CODES: [(&str, &str); 3] = [
    (
        r"[Ll]arge\s+[Aa]ccelerated\s+[Ff]iler",
        "Large Accelerated Filer",
    ),
    (r"[Aa]ccelerated\s+[Ff]iler", "Accelerated Filer"),
    (
        r"[Nn]on[^\w]+[Aa]ccelerated\s+[Ff]iler",
        "Non-accelerated Filer",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ballot_boxes() {
        assert_eq!(ballot_box_boolean("\u{2610}").as_deref(), Some("false"));
        assert_eq!(ballot_box_boolean("\u{2612}").as_deref(), Some("true"));
        assert_eq!(ballot_box_yes_no("\u{2611}").as_deref(), Some("Yes"));
        assert_eq!(ballot_box_yes_no("\u{2610}").as_deref(), Some("No"));
        for input in ["X", "\u{A0}\u{2610}", "\u{2610}\u{2610}", ""] {
            assert_eq!(ballot_box_boolean(input), None, "{input}");
        }
    }

    #[test]
    fn states_and_provinces() {
        let cases = [
            ("Alaska", "AK"),
            ("alaska", "AK"),
            ("New\u{A0}York", "NY"),
            ("Yukon", "YT"),
            ("Québec", "QC"),
            ("Samoa", "AS"),
            ("Virgin Islands, U.S.", "VI"),
            ("Newfoundland and Labrador", "NL"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                state_or_province(input).as_deref(),
                Some(expected),
                "{input}"
            );
        }
        for input in ["Greenland", "New Yowk", "\u{A0}New York", "NEW YORK"] {
            assert_eq!(state_or_province(input), None, "{input}");
        }
    }

    #[test]
    fn exchanges() {
        let cases = [
            ("The Nasdaq Stock Market LLC", "NASDAQ"),
            ("NASDAQ Global Select Market", "NASDAQ"),
            ("New York Stock Exchange LLC", "NYSE"),
            ("NYSE", "NYSE"),
            ("NYSE Arca, Inc.", "NYSEArca"),
            ("Nasdaq PHLX LLC", "Phlx"),
            ("Cboe BZX Exchange, Inc.", "CboeBZX"),
            ("Cboe Exchange, Inc.", "CBOE"),
        ];
        for (input, expected) in cases {
            assert_eq!(exchange(input).as_deref(), Some(expected), "{input}");
        }
        assert_eq!(exchange("Bernard Madoff & Sons"), None);
    }

    #[test]
    fn filer_categories() {
        assert_eq!(
            filer_category("Large Accelerated Filer").as_deref(),
            Some("Large Accelerated Filer")
        );
        assert_eq!(
            filer_category("accelerated filer").as_deref(),
            Some("Accelerated Filer")
        );
        assert_eq!(
            filer_category("Non-accelerated Filer").as_deref(),
            Some("Non-accelerated Filer")
        );
        assert_eq!(filer_category("Smaller Reporting Company"), None);
    }

    #[test]
    fn tables_have_valid_patterns_and_codes() {
        for table in [
            &STATE_CODES[..],
            &EXCHANGE_CODES[..],
            &FILER_CATEGORY_CODES[..],
        ] {
            assert_eq!(patterns(table).len(), table.len());
            assert!(table.iter().all(|(_, code)| !code.is_empty()));
        }
    }
}
