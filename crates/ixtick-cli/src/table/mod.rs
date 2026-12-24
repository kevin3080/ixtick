//! `ixtick extract --format table`: the facts as a table for people at a terminal.
//!
//! Numbers are written in full and right-aligned; they are never cut or wrapped. When
//! the table is wider than the terminal, text cells wrap onto several lines. Long text
//! values are shortened, and markup is removed from XHTML values; the JSON formats keep
//! every value whole and exact. Columns empty in every row are left out.

mod text;

use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use unicode_width::UnicodeWidthStr;

use crate::{
    output::{FactOutput, PeriodOutput},
    terminal::clean,
};
use text::{shorten, visible_text, wrap};

const HEADERS: [&str; 7] = [
    "concept",
    "label",
    "value",
    "unit",
    "period",
    "dimensions",
    "displayed",
];
/// Columns shown even when empty.
const ALWAYS_SHOWN: [usize; 2] = [0, 2];
const MAX_TEXT_WIDTH: usize = 60;
/// Text columns are not narrowed below this width to fit the terminal.
const MIN_TEXT_WIDTH: usize = 10;

struct Cell {
    text: String,
    /// Numbers are right-aligned and never wrapped.
    number: bool,
}

/// Writes `facts` as a table followed by their count, within `max_width` columns when
/// given and when the numbers leave room for it.
pub(crate) fn write_table(
    out: &mut impl Write,
    facts: &[FactOutput<'_>],
    max_width: Option<usize>,
) -> io::Result<()> {
    let rows: Vec<[Cell; 7]> = facts.iter().map(row).collect();
    if !rows.is_empty() {
        let columns: Vec<usize> = (0..HEADERS.len())
            .filter(|column| {
                ALWAYS_SHOWN.contains(column)
                    || rows
                        .iter()
                        .any(|row| row.get(*column).is_some_and(|cell| !cell.text.is_empty()))
            })
            .collect();
        let headers: Vec<Cell> = columns
            .iter()
            .filter_map(|column| HEADERS.get(*column))
            .map(|header| Cell {
                text: (*header).to_owned(),
                number: false,
            })
            .collect();
        let rows: Vec<Vec<&Cell>> = rows
            .iter()
            .map(|row| {
                columns
                    .iter()
                    .filter_map(|column| row.get(*column))
                    .collect()
            })
            .collect();
        let widths = widths(&headers.iter().collect::<Vec<_>>(), &rows, max_width);
        let wrapped = rows
            .iter()
            .map(|row| wrap_row(row, &widths))
            .collect::<Vec<_>>();
        let separated = wrapped.iter().any(|lines| lines.len() > 1);
        rule(out, &widths, ['┌', '┬', '┐'])?;
        for line in wrap_row(&headers.iter().collect::<Vec<_>>(), &widths) {
            write_line(out, &line)?;
        }
        rule(out, &widths, ['├', '┼', '┤'])?;
        for (index, lines) in wrapped.iter().enumerate() {
            if separated && index > 0 {
                rule(out, &widths, ['├', '┼', '┤'])?;
            }
            for line in lines {
                write_line(out, line)?;
            }
        }
        rule(out, &widths, ['└', '┴', '┘'])?;
    }
    let noun = if rows.len() == 1 { "fact" } else { "facts" };
    writeln!(out, "{} {noun}", rows.len())
}

fn row(fact: &FactOutput<'_>) -> [Cell; 7] {
    let numeric = fact.kind == "numeric";
    let escaped = fact.inline.as_ref().is_some_and(|inline| inline.escape);
    let value = match &fact.value {
        None => "(nil)".to_owned(),
        Some(value) if numeric => clean(value),
        Some(value) if escaped => shorten(&visible_text(value), MAX_TEXT_WIDTH),
        Some(value) => shorten(value, MAX_TEXT_WIDTH),
    };
    let displayed = fact
        .source
        .as_ref()
        .and_then(|source| source.displayed)
        .map_or_else(String::new, |displayed| shorten(displayed, MAX_TEXT_WIDTH));
    let text = |text: String| Cell {
        text,
        number: false,
    };
    [
        text(clean(&fact.concept)),
        text(shorten(
            &clean(fact.label.unwrap_or_default()),
            MAX_TEXT_WIDTH,
        )),
        Cell {
            text: value,
            number: numeric,
        },
        text(clean(fact.unit.as_deref().unwrap_or_default())),
        text(clean(&period(&fact.period))),
        text(clean(&dimensions(&fact.dimensions))),
        Cell {
            text: displayed,
            number: numeric,
        },
    ]
}

fn period(period: &PeriodOutput) -> String {
    match period {
        PeriodOutput::Instant { instant } => instant.clone(),
        PeriodOutput::Duration { start, end } => format!("{start} → {end}"),
        PeriodOutput::Forever { .. } => "forever".to_owned(),
    }
}

fn dimensions(dimensions: &BTreeMap<String, String>) -> String {
    dimensions
        .iter()
        .map(|(axis, member)| format!("{axis}={member}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The width of each column: as wide as its content, then narrowed one column at a
/// time, widest first, until the table fits in `max_width`. A column never gets
/// narrower than its header, its numbers or [`MIN_TEXT_WIDTH`].
fn widths(headers: &[&Cell], rows: &[Vec<&Cell>], max_width: Option<usize>) -> Vec<usize> {
    let mut widths: Vec<usize> = headers.iter().map(|header| header.text.width()).collect();
    let mut minimums = widths.clone();
    for row in rows {
        for ((width, minimum), cell) in widths.iter_mut().zip(&mut minimums).zip(row) {
            let cell_width = cell.text.width();
            *width = (*width).max(cell_width);
            if cell.number {
                *minimum = (*minimum).max(cell_width);
            }
        }
    }
    for (minimum, width) in minimums.iter_mut().zip(&widths) {
        *minimum = (*minimum).max(MIN_TEXT_WIDTH).min(*width);
    }
    if let Some(max_width) = max_width {
        // Each column adds a space on each side and a border; the row adds one more.
        let mut total = widths.iter().sum::<usize>() + 3 * widths.len() + 1;
        while total > max_width {
            let Some(widest) = widths
                .iter_mut()
                .zip(&minimums)
                .filter(|(width, minimum)| **width > **minimum)
                .map(|(width, _)| width)
                .max_by_key(|width| **width)
            else {
                break;
            };
            *widest -= 1;
            total -= 1;
        }
    }
    widths
}

/// The lines of one row: each cell wrapped to its column, then padded and aligned.
fn wrap_row(cells: &[&Cell], widths: &[usize]) -> Vec<Vec<String>> {
    let wrapped: Vec<Vec<String>> = cells
        .iter()
        .zip(widths)
        .map(|(cell, width)| {
            if cell.number {
                vec![cell.text.clone()]
            } else {
                wrap(&cell.text, *width)
            }
        })
        .collect();
    let height = wrapped.iter().map(Vec::len).max().unwrap_or(1);
    (0..height)
        .map(|index| {
            wrapped
                .iter()
                .zip(cells)
                .zip(widths)
                .map(|((lines, cell), width)| {
                    let text = lines.get(index).map_or("", String::as_str);
                    let padding = " ".repeat(width.saturating_sub(text.width()));
                    if cell.number {
                        format!("{padding}{text}")
                    } else {
                        format!("{text}{padding}")
                    }
                })
                .collect()
        })
        .collect()
}

fn rule(
    out: &mut impl Write,
    widths: &[usize],
    [left, middle, right]: [char; 3],
) -> io::Result<()> {
    let segments: Vec<String> = widths.iter().map(|width| "─".repeat(width + 2)).collect();
    writeln!(out, "{left}{}{right}", segments.join(&middle.to_string()))
}

fn write_line(out: &mut impl Write, cells: &[String]) -> io::Result<()> {
    writeln!(out, "│ {} │", cells.join(" │ "))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        reason = "a test fails loudly on purpose"
    )]

    use super::*;

    const DOCUMENT: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"
        xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
        xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2020-02-12"
        xmlns:xbrli="http://www.xbrl.org/2003/instance"
        xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
        xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
        xmlns:e="http://example.com/e"><body>
        <ix:header><ix:resources>
        <xbrli:context id="i"><xbrli:entity><xbrli:identifier scheme="s">1</xbrli:identifier></xbrli:entity>
        <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period></xbrli:context>
        <xbrli:context id="d"><xbrli:entity><xbrli:identifier scheme="s">1</xbrli:identifier>
        <xbrli:segment><xbrldi:explicitMember dimension="e:Axis">e:Member</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
        <xbrli:period><xbrli:startDate>2025-09-28</xbrli:startDate><xbrli:endDate>2026-09-26</xbrli:endDate></xbrli:period></xbrli:context>
        <xbrli:context id="f"><xbrli:entity><xbrli:identifier scheme="s">1</xbrli:identifier></xbrli:entity>
        <xbrli:period><xbrli:forever/></xbrli:period></xbrli:context>
        <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
        </ix:resources></ix:header>
        <ix:nonFraction name="e:Assets" contextRef="i" unitRef="usd" decimals="-6" scale="6" format="ixt:num-dot-decimal">404,548</ix:nonFraction>
        <ix:nonFraction name="e:Sales" contextRef="d" unitRef="usd" decimals="0">7</ix:nonFraction>
        <ix:nonNumeric name="e:Note" contextRef="f">Línea uno
        dos</ix:nonNumeric>
        <ix:nonFraction name="e:Debt" contextRef="i" unitRef="usd" xsi:nil="true" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"/>
        </body></html>"#;

    fn render(document: &str, max_width: Option<usize>) -> String {
        let report = ixtick_core::read_inline(document.as_bytes()).unwrap();
        let extraction = crate::output::Extraction::new(
            &report,
            &report.facts,
            &crate::lines::Documents::single(document.as_bytes()),
            "d".into(),
            None,
        )
        .unwrap();
        let mut out = Vec::new();
        write_table(&mut out, &extraction.facts, max_width).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn draws_every_fact_with_aligned_columns() {
        let expected = "\
┌──────────┬───────────────┬─────────────┬─────────────────────────┬─────────────────┬───────────┐
│ concept  │ value         │ unit        │ period                  │ dimensions      │ displayed │
├──────────┼───────────────┼─────────────┼─────────────────────────┼─────────────────┼───────────┤
│ e:Assets │  404548000000 │ iso4217:USD │ 2026-09-26              │                 │   404,548 │
│ e:Sales  │             7 │ iso4217:USD │ 2025-09-28 → 2026-09-26 │ e:Axis=e:Member │         7 │
│ e:Note   │ Línea uno dos │             │ forever                 │                 │           │
│ e:Debt   │ (nil)         │ iso4217:USD │ 2026-09-26              │                 │           │
└──────────┴───────────────┴─────────────┴─────────────────────────┴─────────────────┴───────────┘
4 facts
";
        assert_eq!(render(DOCUMENT, None), expected);
    }

    #[test]
    fn an_empty_selection_prints_only_the_count() {
        let mut out = Vec::new();
        write_table(&mut out, &[], None).unwrap();
        assert_eq!(out, b"0 facts\n");
    }

    #[test]
    fn wraps_text_to_fit_the_terminal_and_keeps_numbers_whole() {
        let expected = "\
┌──────────┬──────────────┬─────────────┬─────────────┬────────────┬───────────┐
│ concept  │ value        │ unit        │ period      │ dimensions │ displayed │
├──────────┼──────────────┼─────────────┼─────────────┼────────────┼───────────┤
│ e:Assets │ 404548000000 │ iso4217:USD │ 2026-09-26  │            │   404,548 │
├──────────┼──────────────┼─────────────┼─────────────┼────────────┼───────────┤
│ e:Sales  │            7 │ iso4217:USD │ 2025-09-28  │ e:Axis=    │         7 │
│          │              │             │ →           │ e:Member   │           │
│          │              │             │ 2026-09-26  │            │           │
├──────────┼──────────────┼─────────────┼─────────────┼────────────┼───────────┤
│ e:Note   │ Línea uno    │             │ forever     │            │           │
│          │ dos          │             │             │            │           │
├──────────┼──────────────┼─────────────┼─────────────┼────────────┼───────────┤
│ e:Debt   │ (nil)        │ iso4217:USD │ 2026-09-26  │            │           │
└──────────┴──────────────┴─────────────┴─────────────┴────────────┴───────────┘
4 facts
";
        assert_eq!(render(DOCUMENT, Some(80)), expected);
        // Narrower than the numbers allow: the table keeps its minimum width.
        assert!(render(DOCUMENT, Some(10)).contains("404548000000"));
    }

    #[test]
    fn leaves_out_empty_columns_and_markup() {
        let document = DOCUMENT.replace(
            r#"<ix:nonNumeric name="e:Note" contextRef="f">Línea uno
        dos</ix:nonNumeric>"#,
            r#"<ix:nonNumeric name="e:Note" contextRef="f" escape="true"><div><b>Net</b> sales &amp; services</div><p>Total</p></ix:nonNumeric>"#,
        );
        let report = ixtick_core::read_inline(document.as_bytes()).unwrap();
        let note: Vec<_> = report
            .facts
            .iter()
            .filter(|fact| fact.concept.local_name() == "Note")
            .collect();
        let extraction = crate::output::Extraction::new(
            &report,
            note,
            &crate::lines::Documents::single(document.as_bytes()),
            "d".into(),
            None,
        )
        .unwrap();
        let mut out = Vec::new();
        write_table(&mut out, &extraction.facts, None).unwrap();
        let expected = "\
┌─────────┬────────────────────────────┬─────────┐
│ concept │ value                      │ period  │
├─────────┼────────────────────────────┼─────────┤
│ e:Note  │ Net sales & services Total │ forever │
└─────────┴────────────────────────────┴─────────┘
1 fact
";
        assert_eq!(String::from_utf8(out).unwrap(), expected);
    }
}
