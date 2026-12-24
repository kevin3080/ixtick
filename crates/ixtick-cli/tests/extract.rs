//! Runs `ixtick extract` and checks its output against the published JSON Schema,
//! and, when the local EDGAR fixtures exist, against the Arelle references.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "a test fails loudly on purpose"
)]

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::{Value, json};

const DOCUMENT: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"
    xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
    xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2020-02-12"
    xmlns:xbrli="http://www.xbrl.org/2003/instance"
    xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
    xmlns:link="http://www.xbrl.org/2003/linkbase"
    xmlns:xlink="http://www.w3.org/1999/xlink"
    xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
    xmlns:dei="http://xbrl.sec.gov/dei/2026"
    xmlns:us-gaap="http://fasb.org/us-gaap/2026"><head><title>t</title></head><body>
<ix:header><ix:references><link:schemaRef xlink:type="simple" xlink:href="t.xsd"/></ix:references>
<ix:resources>
<xbrli:context id="c-1"><xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">0000000001</xbrli:identifier></xbrli:entity>
<xbrli:period><xbrli:startDate>2026-01-01</xbrli:startDate><xbrli:endDate>2026-12-31</xbrli:endDate></xbrli:period></xbrli:context>
<xbrli:context id="c-2"><xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">0000000001</xbrli:identifier>
<xbrli:segment><xbrldi:explicitMember dimension="us-gaap:StatementBusinessSegmentsAxis">dei:OneMember</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
<xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period></xbrli:context>
<xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
</ix:resources><ix:hidden><ix:nonNumeric name="dei:DocumentType" contextRef="c-1">10-K</ix:nonNumeric></ix:hidden></ix:header>
<p>Assets
<ix:nonFraction name="us-gaap:Assets" contextRef="c-2" unitRef="usd" decimals="-6" scale="6" format="ixt:num-dot-decimal">1,234.5</ix:nonFraction>
<ix:nonFraction name="us-gaap:Liabilities" contextRef="c-2" unitRef="usd" xsi:nil="true" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"/></p>
</body></html>"#;

fn ixtick(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ixtick"))
        .args(args)
        .output()
        .unwrap()
}

fn write(name: &str, content: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, content).unwrap();
    path
}

fn extract(path: &Path, extra: &[&str]) -> Output {
    let mut args = vec!["extract", path.to_str().unwrap()];
    args.extend_from_slice(extra);
    let output = ixtick(&args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn output_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

fn assert_valid(output: &Value) {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/extract-v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(output)
        .take(10)
        .map(|error| format!("{} at {}", error, error.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn extracts_self_contained_facts() {
    let path = write("facts.htm", DOCUMENT);
    let output: Value = serde_json::from_slice(&extract(&path, &[]).stdout).unwrap();
    assert_valid(&output);
    assert_eq!(output["format_version"], 1);
    assert_eq!(output["document"], "facts.htm");
    assert_eq!(output["schema_refs"], json!(["t.xsd"]));
    assert_eq!(
        output["namespaces"]["us-gaap"],
        "http://fasb.org/us-gaap/2026"
    );
    let offset = DOCUMENT.find("<ix:nonFraction").unwrap();
    let line = DOCUMENT[..offset].matches('\n').count() + 1;
    assert_eq!(
        output["facts"][1],
        json!({
            "type": "numeric",
            "concept": "us-gaap:Assets",
            "value": "1234500000",
            "decimals": -6,
            "unit": "iso4217:USD",
            "entity": { "scheme": "http://www.sec.gov/CIK", "identifier": "0000000001" },
            "period": { "instant": "2026-12-31" },
            "dimensions": { "us-gaap:StatementBusinessSegmentsAxis": "dei:OneMember" },
            "context": "c-2",
            "inline": { "format": "ixt:num-dot-decimal", "scale": 6, "hidden": false },
            "source": { "line": line, "column": 1, "offset": offset, "displayed": "1,234.5" }
        })
    );
    assert_eq!(output["facts"][0]["type"], "text");
    assert_eq!(output["facts"][0]["value"], "10-K");
    assert_eq!(
        output["facts"][0]["period"],
        json!({ "start": "2026-01-01", "end": "2026-12-31" })
    );
    assert_eq!(output["facts"][0]["inline"], json!({ "hidden": true }));
    assert_eq!(output["facts"][2]["type"], "nil");
    assert_eq!(output["facts"][2]["value"], Value::Null);
}

#[test]
fn pretty_and_ndjson_hold_the_same_facts() {
    let path = write("formats.htm", DOCUMENT);
    let compact: Value = serde_json::from_slice(&extract(&path, &[]).stdout).unwrap();
    let pretty_output = extract(&path, &["--pretty"]).stdout;
    assert!(pretty_output.starts_with(b"{\n  \""));
    assert_eq!(
        serde_json::from_slice::<Value>(&pretty_output).unwrap(),
        compact
    );
    let ndjson = String::from_utf8(extract(&path, &["--format", "ndjson"]).stdout).unwrap();
    let facts: Vec<Value> = ndjson
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(Value::from(facts), compact["facts"]);
}

#[test]
fn regulators_are_chosen_with_an_option_that_errors_suggest() {
    let document = DOCUMENT
        .replace(
            "xmlns:ixt=",
            r#"xmlns:ixt-sec="http://www.sec.gov/inlineXBRL/transformation/2015-08-31" xmlns:ixt="#,
        )
        .replace(
            r#"format="ixt:num-dot-decimal">1,234.5"#,
            r#"format="ixt-sec:numwordsen">one thousand two hundred thirty-four"#,
        );
    let path = write("sec.htm", &document);
    let generic = ixtick(&["extract", path.to_str().unwrap()]);
    assert_eq!(generic.status.code(), Some(1));
    let error = String::from_utf8_lossy(&generic.stderr);
    assert!(
        error.contains("the `sec` regulator, which was not chosen")
            && error.trim_end().ends_with("; pass --regulator sec"),
        "{error}"
    );
    let output = output_json(&extract(&path, &["--regulator", "sec"]));
    assert_eq!(output["facts"][1]["value"], "1234000000");
    let unknown = ixtick(&["extract", path.to_str().unwrap(), "--regulator", "nowhere"]);
    assert_eq!(unknown.status.code(), Some(2));
}

#[test]
fn reports_errors_on_standard_error_with_exit_codes() {
    let missing = ixtick(&["extract", "does-not-exist.htm"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).starts_with("error: cannot read"));

    let invalid = write(
        "invalid.htm",
        &DOCUMENT.replace("contextRef=\"c-2\"", "contextRef=\"c-9\""),
    );
    let output = ixtick(&["extract", invalid.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("c-9"));

    assert_eq!(ixtick(&["extract"]).status.code(), Some(2));
    assert_eq!(
        ixtick(&["extract", "x.htm", "--format", "csv"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn rejects_a_prefix_bound_to_two_namespaces() {
    let conflicting = DOCUMENT.replace(
        r#"<ix:nonFraction name="us-gaap:Liabilities""#,
        r#"<ix:nonFraction xmlns:us-gaap="http://fasb.org/us-gaap/2025" name="us-gaap:Liabilities""#,
    );
    let path = write("conflict.htm", &conflicting);
    let output = ixtick(&["extract", path.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("prefix `us-gaap` is bound to both"));
}

fn concepts(path: &Path, filter: &[&str]) -> Vec<String> {
    let output: Value = serde_json::from_slice(&extract(path, filter).stdout).unwrap();
    assert_valid(&output);
    output["facts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fact| fact["concept"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn filters_select_facts() {
    let path = write("filters.htm", DOCUMENT);
    let all = ["dei:DocumentType", "us-gaap:Assets", "us-gaap:Liabilities"];
    assert_eq!(concepts(&path, &[]), all);
    assert_eq!(
        concepts(&path, &["--concept", "Assets"]),
        ["us-gaap:Assets"]
    );
    assert_eq!(
        concepts(
            &path,
            &["--concept", "us-gaap:Assets", "--concept", "DocumentType"]
        ),
        ["dei:DocumentType", "us-gaap:Assets"]
    );
    assert_eq!(
        concepts(&path, &["--contains", "LIAB"]),
        ["us-gaap:Liabilities"]
    );
    assert_eq!(concepts(&path, &["--period", "2026-12-31"]), all);
    assert_eq!(
        concepts(&path, &["--period", "2026-01-01"]),
        Vec::<String>::new()
    );
    assert_eq!(
        concepts(&path, &["--numeric"]),
        ["us-gaap:Assets", "us-gaap:Liabilities"]
    );
    assert_eq!(concepts(&path, &["--text"]), ["dei:DocumentType"]);
    assert_eq!(concepts(&path, &["--no-dimensions"]), ["dei:DocumentType"]);

    let ndjson = extract(&path, &["--format", "ndjson", "--concept", "Assets"]).stdout;
    assert_eq!(String::from_utf8(ndjson).unwrap().lines().count(), 1);
}

#[test]
fn filtered_json_lists_only_the_namespaces_it_uses() {
    let path = write("namespaces.htm", DOCUMENT);
    let output: Value =
        serde_json::from_slice(&extract(&path, &["--concept", "DocumentType"]).stdout).unwrap();
    assert_eq!(
        output["namespaces"],
        json!({ "dei": "http://xbrl.sec.gov/dei/2026" })
    );
}

#[test]
fn table_shows_the_selected_facts() {
    let path = write("table.htm", DOCUMENT);
    let table = String::from_utf8(
        extract(&path, &["--format", "table", "--concept", "us-gaap:Assets"]).stdout,
    )
    .unwrap();
    assert!(table.starts_with("┌"), "{table}");
    assert!(
        table.contains(" 1234500000 │ iso4217:USD │ 2026-12-31 │"),
        "{table}"
    );
    assert!(table.ends_with("1 fact\n"), "{table}");
}

#[test]
fn marks_values_that_are_markup() {
    let escaped = DOCUMENT.replace(
        r#"contextRef="c-1">10-K"#,
        r#"contextRef="c-1" escape="true"><b>10-K</b>"#,
    );
    let path = write("escape.htm", &escaped);
    let output: Value = serde_json::from_slice(&extract(&path, &[]).stdout).unwrap();
    assert_valid(&output);
    assert_eq!(output["facts"][0]["value"], "<b>10-K</b>");
    assert_eq!(
        output["facts"][0]["inline"],
        json!({ "hidden": true, "escape": true })
    );
    assert_eq!(output["facts"][1]["inline"].get("escape"), None);
}

#[test]
fn lists_the_footnotes_of_the_facts_it_writes() {
    let noted = DOCUMENT
        .replace(
            r#"<ix:nonNumeric name="dei:DocumentType""#,
            r#"<ix:footnote id="n" xml:lang="en">Restated.</ix:footnote><ix:nonNumeric id="t" name="dei:DocumentType""#,
        )
        .replace(
            "</ix:resources>",
            r#"<ix:relationship fromRefs="t" toRefs="n"/></ix:resources>"#,
        );
    let path = write("footnotes.htm", &noted);
    let output: Value = serde_json::from_slice(&extract(&path, &[]).stdout).unwrap();
    assert_valid(&output);
    assert_eq!(output["facts"][0]["footnotes"], json!(["n"]));
    assert_eq!(output["facts"][1].get("footnotes"), None);
    assert_eq!(
        output["footnotes"],
        json!([{
            "id": "n",
            "role": "http://www.xbrl.org/2003/role/footnote",
            "language": "en",
            "content": "Restated."
        }])
    );
    let filtered = extract(&path, &["--concept", "Assets"]).stdout;
    let filtered: Value = serde_json::from_slice(&filtered).unwrap();
    assert_valid(&filtered);
    assert_eq!(filtered.get("footnotes"), None);
}

#[test]
fn rejects_an_unknown_prefix_as_a_usage_error() {
    let path = write("prefix.htm", DOCUMENT);
    let output = ixtick(&[
        "extract",
        path.to_str().unwrap(),
        "--concept",
        "ifrs:Assets",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("prefix `ifrs`"));
}

/// The first `length` characters a reader sees in `html`: markup removed and character
/// references resolved.
#[test]
fn reads_one_target_document_at_a_time() {
    let document = DOCUMENT.replace(
        r#"<ix:nonFraction name="us-gaap:Liabilities""#,
        r#"<ix:nonFraction target="notes" name="us-gaap:Liabilities""#,
    );
    let path = write("targets.htm", &document);

    let default: Value = serde_json::from_slice(&extract(&path, &[]).stdout).unwrap();
    assert_valid(&default);
    assert_eq!(default["facts"].as_array().unwrap().len(), 2);
    assert_eq!(
        default["warnings"],
        json!([{
            "type": "other_target",
            "target": "notes",
            "facts": 1,
            "message": "1 fact(s) of target document `notes` were left out; read that target \
                        to get them"
        }])
    );

    let notes: Value =
        serde_json::from_slice(&extract(&path, &["--target", "notes"]).stdout).unwrap();
    assert_valid(&notes);
    assert_eq!(notes["facts"][0]["concept"], "us-gaap:Liabilities");
    assert_eq!(notes["warnings"][0]["facts"], 2);
    assert!(notes["warnings"][0].get("target").is_none());
}

#[test]
fn validate_lists_findings_and_fails_on_errors() {
    let valid = DOCUMENT.replace(
        "</ix:resources><ix:hidden><ix:nonNumeric name=\"dei:DocumentType\" contextRef=\"c-1\">10-K</ix:nonNumeric></ix:hidden>",
        "</ix:resources>",
    );
    let path = write("valid.htm", &valid);
    write(
        "t.xsd",
        &schema("").replace(
            "<xs:annotation>",
            r#"<xs:import namespace="http://fasb.org/us-gaap/2026" schemaLocation="us-gaap.xsd"/><xs:annotation>"#,
        ),
    );
    write("us-gaap.xsd", US_GAAP);
    let output = ixtick(&["validate", path.to_str().unwrap()]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "valid.htm: valid\n"
    );

    // The test document puts ix:hidden after ix:resources, which the schema forbids.
    let path = write("out-of-order.htm", DOCUMENT);
    let output = ixtick(&["validate", path.to_str().unwrap(), "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["valid"], false);
    assert_eq!(json["findings"][0]["rule"], "UnexpectedElement");
    assert_eq!(json["findings"][0]["source"]["line"], 19);
}

/// The concepts of the test document that remain once its `ix:hidden` is removed.
const US_GAAP: &str = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
    xmlns:xbrli="http://www.xbrl.org/2003/instance" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
    targetNamespace="http://fasb.org/us-gaap/2026">
  <xs:element name="StatementBusinessSegmentsAxis" id="us-gaap_StatementBusinessSegmentsAxis"
    substitutionGroup="xbrldt:dimensionItem" abstract="true" type="xbrli:stringItemType"
    xbrli:periodType="duration"/>
  <xs:element name="Assets" id="us-gaap_Assets" substitutionGroup="xbrli:item"
    type="xbrli:monetaryItemType" xbrli:periodType="instant"/>
  <xs:element name="Liabilities" id="us-gaap_Liabilities" substitutionGroup="xbrli:item"
    type="xbrli:monetaryItemType" xbrli:periodType="instant"/>
</xs:schema>"#;

/// The finding of `rule` in the JSON output of `validate`.
fn finding<'j>(json: &'j Value, rule: &str) -> &'j Value {
    json["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|finding| finding["rule"] == rule)
        .unwrap_or_else(|| panic!("no {rule} finding: {json}"))
}

/// A schema whose annotation holds `appinfo`.
fn schema(appinfo: &str) -> String {
    format!(
        r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
    xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink"
    targetNamespace="urn:t"><xs:annotation><xs:appinfo>{appinfo}</xs:appinfo></xs:annotation>
    </xs:schema>"#
    )
}

#[test]
fn validate_reads_the_taxonomy_in_the_folder_of_the_document() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("taxonomy");
    fs::create_dir_all(&folder).unwrap();
    let document = DOCUMENT.replace(
        "</ix:resources><ix:hidden><ix:nonNumeric name=\"dei:DocumentType\" contextRef=\"c-1\">10-K</ix:nonNumeric></ix:hidden>",
        "</ix:resources>",
    );
    let path = folder.join("r.htm");
    fs::write(&path, document).unwrap();
    let linkbase_ref = r#"<link:linkbaseRef xlink:type="simple" xlink:href="t_lab.xml"/>"#;
    fs::write(folder.join("t.xsd"), schema(linkbase_ref)).unwrap();
    let output = ixtick(&["validate", path.to_str().unwrap(), "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    let unreadable = finding(&json, "TaxonomyDocumentUnreadable");
    assert!(unreadable.get("source").is_none());
    let message = unreadable["message"].as_str().unwrap();
    assert!(message.contains("t_lab.xml"), "{message}");
}

#[test]
fn report_packages_are_read_with_the_taxonomy_files_inside_them() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("report-package");
    fs::create_dir_all(&folder).unwrap();
    let document = DOCUMENT.replace(
        "</ix:resources><ix:hidden><ix:nonNumeric name=\"dei:DocumentType\" contextRef=\"c-1\">10-K</ix:nonNumeric></ix:hidden>",
        "</ix:resources>",
    );
    let linkbase_ref = r#"<link:linkbaseRef xlink:type="simple" xlink:href="t_lab.xml"/>"#;
    let report_package_json =
        r#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbri"}}"#;
    let package = folder.join("acme.xbri");
    fs::write(
        &package,
        zip_archive(&[
            ("acme/META-INF/reportPackage.json", report_package_json),
            ("acme/reports/r.htm", &document),
            ("acme/reports/t.xsd", &schema(linkbase_ref)),
        ]),
    )
    .unwrap();
    let package = package.to_str().unwrap();

    let output = output_json(&extract(Path::new(package), &[]));
    assert_eq!(output["document"], "acme.xbri/acme/reports/r.htm");
    assert_eq!(output["facts"].as_array().unwrap().len(), 2);

    let output = ixtick(&["validate", package, "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    let message = finding(&json, "TaxonomyDocumentUnreadable")["message"]
        .as_str()
        .unwrap();
    assert!(
        message.contains("acme.xbri/acme/reports/t_lab.xml"),
        "{message}"
    );

    let unconstrained = folder.join("two.zip");
    fs::write(
        &unconstrained,
        zip_archive(&[
            ("two/reports/a.htm", &document),
            ("two/reports/b.htm", &document),
        ]),
    )
    .unwrap();
    let output = ixtick(&["validate", unconstrained.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("holds 2 reports"), "{error}");

    let without_reports = folder.join("empty.xbri");
    fs::write(
        &without_reports,
        zip_archive(&[("e/META-INF/reportPackage.json", report_package_json)]),
    )
    .unwrap();
    let output = ixtick(&["extract", without_reports.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("rpe:missingReportsDirectory"), "{error}");
}

fn visible_text(html: &[u8], length: usize) -> String {
    let html = String::from_utf8_lossy(&html[..html.len().min(65_536)]);
    let mut text = String::new();
    let mut rest = html.as_ref();
    while text.chars().count() < length
        && let Some(character) = rest.chars().next()
    {
        match character {
            '<' => rest = rest.find('>').map_or("", |end| &rest[end + 1..]),
            '&' => {
                let end = rest.find(';').unwrap_or(1);
                let name = rest.get(1..end).unwrap_or_default();
                let decoded = match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => name
                        .strip_prefix("#x")
                        .map(|hex| u32::from_str_radix(hex, 16))
                        .or_else(|| name.strip_prefix('#').map(str::parse))
                        .and_then(Result::ok)
                        .and_then(char::from_u32),
                };
                text.push(decoded.unwrap_or('&'));
                rest = if decoded.is_some() {
                    &rest[end + 1..]
                } else {
                    &rest[1..]
                };
            }
            _ => {
                text.push(character);
                rest = &rest[character.len_utf8()..];
            }
        }
    }
    text
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

#[expect(clippy::too_many_arguments, reason = "one argument per compared field")]
fn line(
    concept: &Value,
    entity: &Value,
    period: &Value,
    dimensions: &Value,
    unit: &Value,
    decimals: &Value,
    value: &Value,
    mut footnotes: Vec<Value>,
) -> String {
    footnotes.sort_by_key(|footnote| footnote["text"].to_string());
    let footnotes = Value::from(footnotes);
    format!("{concept} {entity} {period} {dimensions} {unit} {decimals} {value} {footnotes}")
}

/// The footnotes of the output by identifier, in the form of the Arelle references:
/// role, language and the visible text with whitespace collapsed.
fn output_footnotes(output: &Value) -> BTreeMap<String, Value> {
    let Some(footnotes) = output["footnotes"].as_array() else {
        return BTreeMap::new();
    };
    footnotes
        .iter()
        .map(|footnote| {
            let content = footnote["content"].as_str().unwrap();
            let text = visible_text(content.as_bytes(), usize::MAX);
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let id = footnote["id"].as_str().unwrap().to_owned();
            let form =
                json!({ "role": footnote["role"], "language": footnote["language"], "text": text });
            (id, form)
        })
        .collect()
}

fn output_lines(output: &Value) -> Vec<String> {
    let footnotes = output_footnotes(output);
    let mut lines: Vec<String> = output["facts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fact| {
            let period = match &fact["period"] {
                Value::Object(period) if period.contains_key("start") => {
                    json!({ "startDate": period["start"], "endDate": period["end"] })
                }
                period => period.clone(),
            };
            let decimals = match &fact["decimals"] {
                Value::Number(number) => Value::from(number.to_string()),
                other => other.clone(),
            };
            line(
                &fact["concept"],
                &json!({ "scheme": fact["entity"]["scheme"], "id": fact["entity"]["identifier"] }),
                &period,
                &fact["dimensions"],
                &fact["unit"],
                &decimals,
                &fact["value"],
                fact["footnotes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|id| footnotes[id.as_str().unwrap()].clone())
                    .collect(),
            )
        })
        .collect();
    lines.sort();
    lines
}

fn reference_lines(reference: &Value) -> Vec<String> {
    let mut lines: Vec<String> = reference["facts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fact| {
            let value = if fact["is_nil"] == true {
                Value::Null
            } else {
                fact["value"].clone()
            };
            line(
                &fact["concept"],
                &fact["entity"],
                &fact["period"],
                &fact["dimensions"],
                &fact["unit"],
                &fact["decimals"],
                &value,
                fact["footnotes"].as_array().cloned().unwrap_or_default(),
            )
        })
        .collect();
    lines.sort();
    lines
}

/// Checks every fact's resolved entity, period, dimensions and unit against Arelle,
/// and that its source offset and displayed text point into the document.
#[test]
fn edgar_output_matches_the_arelle_references() {
    let edgar = fixtures().join("edgar");
    let Ok(manifest) = fs::read_to_string(edgar.join("manifest.json")) else {
        eprintln!("skipped: no fixtures in {}", edgar.display());
        return;
    };
    let manifest: Value = serde_json::from_str(&manifest).unwrap();
    for filing in manifest.as_array().unwrap() {
        let directory = filing["directory"].as_str().unwrap();
        let path = edgar
            .join(directory)
            .join(filing["primary_document"].as_str().unwrap());
        let output: Value =
            serde_json::from_slice(&extract(&path, &["--regulator", "sec"]).stdout).unwrap();
        assert_valid(&output);

        let reference_path = fixtures()
            .join("expected/arelle")
            .join(format!("{directory}.json"));
        let reference: Value =
            serde_json::from_str(&fs::read_to_string(reference_path).unwrap()).unwrap();
        let (actual, expected) = (output_lines(&output), reference_lines(&reference));
        let first_difference = actual
            .iter()
            .zip(&expected)
            .find(|(left, right)| left != right);
        assert!(
            actual.len() == expected.len() && first_difference.is_none(),
            "{directory}: {} facts, {} expected; first difference {first_difference:#?}",
            actual.len(),
            expected.len()
        );

        let html = fs::read(&path).unwrap();
        let mut displayed = BTreeMap::new();
        for fact in output["facts"].as_array().unwrap() {
            let source = &fact["source"];
            let offset = usize::try_from(source["offset"].as_u64().unwrap()).unwrap();
            let tail = &html[offset..];
            assert!(tail.starts_with(b"<ix:non"), "{directory}: offset {offset}");
            if let Some(text) = source["displayed"].as_str() {
                let found = visible_text(tail, text.chars().count()) == text;
                *displayed.entry(found).or_insert(0) += 1;
            }
        }
        assert_eq!(
            displayed.get(&false),
            None,
            "{directory}: displayed text not found after its fact"
        );
        eprintln!("{directory}: {} facts match Arelle", actual.len());
    }
}

#[test]
fn edgar_filters_find_the_balance_sheet_totals() {
    let path = fixtures().join("edgar/aapl-2026-09-26/aapl-20260926.htm");
    if !path.exists() {
        eprintln!("skipped: no fixture {}", path.display());
        return;
    }
    let output: Value = serde_json::from_slice(
        &extract(
            &path,
            &[
                "--regulator",
                "sec",
                "--concept",
                "Assets",
                "--no-dimensions",
            ],
        )
        .stdout,
    )
    .unwrap();
    let facts: Vec<(&str, &str)> = output["facts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fact| {
            (
                fact["period"]["instant"].as_str().unwrap(),
                fact["value"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        facts,
        [
            ("2026-09-26", "404548000000"),
            ("2025-09-27", "359241000000")
        ]
    );
}

#[test]
fn validate_checks_calculations_in_the_chosen_mode() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("calculations");
    fs::create_dir_all(&folder).unwrap();
    let document = DOCUMENT
        .replace(
            "</ix:resources><ix:hidden><ix:nonNumeric name=\"dei:DocumentType\" contextRef=\"c-1\">10-K</ix:nonNumeric></ix:hidden>",
            "</ix:resources>",
        )
        .replace(
            r#"xsi:nil="true" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"/>"#,
            r#"decimals="-6" scale="6">1000</ix:nonFraction>"#,
        )
        .replace(">1,234.5<", ">1,234<");
    let path = folder.join("r.htm");
    fs::write(&path, document).unwrap();
    let us_gaap = "https://xbrl.fasb.org/us-gaap/2026/elts/us-gaap-2026.xsd";
    let schema = format!(
        r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
    xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink"
    targetNamespace="urn:t">
  <xs:import namespace="http://fasb.org/us-gaap/2026" schemaLocation="{us_gaap}"/>
  <xs:annotation><xs:appinfo><link:linkbase>
    <link:calculationLink xlink:type="extended" xlink:role="urn:t:balance">
      <link:loc xlink:type="locator" xlink:href="{us_gaap}#us-gaap_Assets" xlink:label="a"/>
      <link:loc xlink:type="locator" xlink:href="{us_gaap}#us-gaap_Liabilities" xlink:label="l"/>
      <link:calculationArc xlink:type="arc" xlink:arcrole="https://xbrl.org/2023/arcrole/summation-item"
        xlink:from="a" xlink:to="l" weight="1"/>
    </link:calculationLink>
  </link:linkbase></xs:appinfo></xs:annotation>
</xs:schema>"#
    );
    fs::write(folder.join("t.xsd"), schema).unwrap();
    let rules = |args: &[&str]| -> Vec<String> {
        let mut all = vec!["validate", path.to_str().unwrap(), "--format", "json"];
        all.extend(args);
        let output = ixtick(&all);
        assert_eq!(output.status.code(), Some(0));
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        json["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|finding| finding["rule"].as_str().unwrap().to_owned())
            .filter(|rule| {
                !matches!(
                    rule.as_str(),
                    "ConceptsResolvedByConvention" | "ConceptsNotChecked"
                )
            })
            .collect()
    };
    assert_eq!(rules(&[]), ["calc11e:inconsistentCalculationUsingRounding"]);
    assert_eq!(rules(&["--calc", "c11"]), rules(&[]));
    // XBRL 2.1 does not know the Calculation 1.1 arcrole.
    assert_eq!(rules(&["--calc", "xbrl21"]), Vec::<String>::new());
}

#[test]
fn labels_come_from_the_taxonomy_in_the_folder_of_the_document() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("labels");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("r.htm");
    fs::write(&path, DOCUMENT).unwrap();
    let us_gaap = "https://xbrl.fasb.org/us-gaap/2026/elts/us-gaap-2026.xsd";
    let label = |concept: &str, role: &str, text: &str| {
        format!(
            r#"<link:loc xlink:type="locator" xlink:href="{us_gaap}#us-gaap_{concept}" xlink:label="{concept}{role}"/>
      <link:label xlink:type="resource" xlink:label="l{concept}{role}" xml:lang="en-US"
        xlink:role="http://www.xbrl.org/2003/role/{role}">{text}</link:label>
      <link:labelArc xlink:type="arc" xlink:arcrole="http://www.xbrl.org/2003/arcrole/concept-label"
        xlink:from="{concept}{role}" xlink:to="l{concept}{role}"/>"#
        )
    };
    let labels = [
        label("Assets", "label", "Assets"),
        label("Assets", "terseLabel", "Total"),
        label("StatementBusinessSegmentsAxis", "label", "Segments [Axis]"),
    ]
    .concat();
    let appinfo = format!(
        r#"<link:linkbase><link:labelLink xlink:type="extended" xlink:role="http://www.xbrl.org/2003/role/link">{labels}</link:labelLink></link:linkbase>"#
    );
    let import = format!(
        r#"<xs:import namespace="http://fasb.org/us-gaap/2026" schemaLocation="{us_gaap}"/><xs:annotation>"#
    );
    let schema = schema(&appinfo).replacen("<xs:annotation>", &import, 1);
    fs::write(folder.join("t.xsd"), schema).unwrap();

    let output = output_json(&extract(&path, &["--labels"]));
    assert_valid(&output);
    let assets = &output["facts"][1];
    assert_eq!(assets["label"], "Assets");
    assert_eq!(
        assets["dimension_labels"],
        json!({"us-gaap:StatementBusinessSegmentsAxis": {"dimension": "Segments [Axis]"}})
    );
    assert!(output["facts"][0].get("label").is_none());
    let warning = &output["warnings"][0];
    assert_eq!(warning["type"], "missing_labels");
    assert_eq!(warning["concepts"], 2);

    let output = output_json(&extract(&path, &["--labels", "--label-role", "terse"]));
    assert_eq!(output["facts"][1]["label"], "Total");
    let output = output_json(&extract(&path, &[]));
    assert!(output["facts"][1].get("label").is_none());
    assert_eq!(output["warnings"], json!([]));
}

/// A ZIP archive holding `files`.
fn zip_archive(files: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, content) in files {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(content.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn taxonomy_packages_supply_the_documents_a_filing_imports() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("packages");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("r.htm");
    fs::write(&path, DOCUMENT).unwrap();
    let us_gaap = "https://xbrl.fasb.org/us-gaap/2026/elts/us-gaap-2026.xsd";
    let import = format!(
        r#"<xs:import namespace="http://fasb.org/us-gaap/2026" schemaLocation="{us_gaap}"/><xs:annotation>"#
    );
    let appinfo = r#"<link:linkbase><link:labelLink xlink:type="extended" xlink:role="http://www.xbrl.org/2003/role/link">
      <link:loc xlink:type="locator" xlink:href="us-gaap-2026.xsd#us-gaap_Assets" xlink:label="a"/>
      <link:label xlink:type="resource" xlink:label="l" xml:lang="en-US">Assets, from the package</link:label>
      <link:labelArc xlink:type="arc" xlink:arcrole="http://www.xbrl.org/2003/arcrole/concept-label" xlink:from="a" xlink:to="l"/>
    </link:labelLink></link:linkbase>"#;
    fs::write(
        folder.join("t.xsd"),
        schema("").replacen("<xs:annotation>", &import, 1),
    )
    .unwrap();
    let elements = ["Assets", "Liabilities", "StatementBusinessSegmentsAxis"]
        .map(|name| format!(r#"<xs:element name="{name}" id="us-gaap_{name}"/>"#))
        .concat();
    let package = zip_archive(&[
        (
            "us-gaap-2026/META-INF/taxonomyPackage.xml",
            r#"<tp:taxonomyPackage xmlns:tp="http://xbrl.org/2016/taxonomy-package"><tp:identifier>http://xbrl.fasb.org/us-gaap/2026</tp:identifier><tp:name>US GAAP</tp:name></tp:taxonomyPackage>"#,
        ),
        (
            "us-gaap-2026/META-INF/catalog.xml",
            r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"><rewriteURI uriStartString="https://xbrl.fasb.org/us-gaap/2026/" rewritePrefix="../"/></catalog>"#,
        ),
        (
            "us-gaap-2026/elts/us-gaap-2026.xsd",
            &format!(
                r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:link="http://www.xbrl.org/2003/linkbase"
    xmlns:xlink="http://www.w3.org/1999/xlink" targetNamespace="http://fasb.org/us-gaap/2026">
    <xs:annotation><xs:appinfo>{appinfo}</xs:appinfo></xs:annotation>{elements}</xs:schema>"#
            ),
        ),
    ]);
    let package_path = folder.join("us-gaap-2026.zip");
    fs::write(&package_path, package).unwrap();
    let package_path = package_path.to_str().unwrap();
    let output = output_json(&extract(&path, &["--labels"]));
    assert!(output["facts"][1].get("label").is_none());
    let output = output_json(&extract(
        &path,
        &["--labels", "--taxonomy-package", package_path],
    ));
    assert_eq!(output["facts"][1]["label"], "Assets, from the package");

    let broken = folder.join("broken.zip");
    fs::write(&broken, "not a zip").unwrap();
    let output = ixtick(&[
        "validate",
        path.to_str().unwrap(),
        "--taxonomy-package",
        broken.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("broken.zip") && error.contains("tpe:invalidArchiveFormat"),
        "{error}"
    );
    let output = ixtick(&[
        "extract",
        path.to_str().unwrap(),
        "--taxonomy-package",
        package_path,
    ]);
    assert_eq!(output.status.code(), Some(2));
}

/// The two documents of a document set: the header, and the body with its facts, one
/// of them for the target document `notes`.
fn document_set() -> (String, String) {
    let (start, rest) = DOCUMENT.split_once("<p>Assets").unwrap();
    let end = rest.split_once("</p>").unwrap().1;
    let head = format!("{start}{end}");
    let open = DOCUMENT.split_once("<ix:header>").unwrap().0;
    let body = format!(
        r#"{open}<p>Assets
<ix:nonFraction name="us-gaap:Assets" contextRef="c-2" unitRef="usd" decimals="-6" scale="6" format="ixt:num-dot-decimal">1,234.5</ix:nonFraction></p>
<p><ix:nonFraction target="notes" name="us-gaap:Liabilities" contextRef="c-2" unitRef="usd" decimals="0">7</ix:nonFraction></p>
</body></html>"#
    );
    (head, body)
}

/// The one-based line of `text` holding `needle`.
fn line_of(text: &str, needle: &str) -> u64 {
    let index = text.lines().position(|line| line.contains(needle)).unwrap();
    u64::try_from(index + 1).unwrap()
}

fn write_set(folder: &str) -> (PathBuf, PathBuf) {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(folder);
    fs::create_dir_all(&folder).unwrap();
    let (head, body) = document_set();
    let (head_path, body_path) = (folder.join("head.htm"), folder.join("body.htm"));
    fs::write(&head_path, head).unwrap();
    fs::write(&body_path, body).unwrap();
    (head_path, body_path)
}

#[test]
fn several_files_are_read_as_one_document_set_in_command_line_order() {
    let (head, body) = write_set("set-loose");
    let (head, body) = (head.to_str().unwrap(), body.to_str().unwrap());
    let output = ixtick(&["extract", head, body]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json = output_json(&output);
    assert_valid(&json);
    assert_eq!(json["document"], "head.htm, body.htm");
    let facts = json["facts"].as_array().unwrap();
    let places: Vec<(&str, &str, u64)> = facts
        .iter()
        .map(|fact| {
            (
                fact["concept"].as_str().unwrap(),
                fact["source"]["document"].as_str().unwrap(),
                fact["source"]["line"].as_u64().unwrap(),
            )
        })
        .collect();
    let (head_text, body_text) = document_set();
    assert_eq!(
        places,
        [
            (
                "dei:DocumentType",
                "head.htm",
                line_of(&head_text, "dei:DocumentType")
            ),
            (
                "us-gaap:Assets",
                "body.htm",
                line_of(&body_text, "us-gaap:Assets")
            ),
        ]
    );

    let reversed = output_json(&extract(Path::new(body), &[head]));
    assert_eq!(reversed["document"], "body.htm, head.htm");
    assert_eq!(reversed["facts"][0]["concept"], "us-gaap:Assets");
}

#[test]
fn target_documents_are_read_from_a_report_spread_over_several_documents() {
    let (head, body) = write_set("set-target");
    let (head, body) = (head.to_str().unwrap(), body.to_str().unwrap());
    let notes = output_json(&extract(Path::new(head), &[body, "--target", "notes"]));
    assert_valid(&notes);
    let facts = notes["facts"].as_array().unwrap();
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0]["concept"], "us-gaap:Liabilities");
    assert_eq!(facts[0]["source"]["document"], "body.htm");
    assert_eq!(
        facts[0]["source"]["line"],
        line_of(&document_set().1, "us-gaap:Liabilities")
    );
    assert_eq!(notes["warnings"][0]["facts"], 2);
}

#[test]
fn validate_names_the_document_of_each_finding_in_a_set() {
    let (head, body) = write_set("set-validate");
    let duplicate = fs::read_to_string(&body).unwrap().replace(
        "</p>\n<p>",
        r#"<ix:nonFraction name="us-gaap:Assets" contextRef="c-2" unitRef="usd" decimals="-6" scale="6">9</ix:nonFraction></p>
<p>"#,
    );
    fs::write(&body, duplicate).unwrap();
    let output = ixtick(&["validate", head.to_str().unwrap(), body.to_str().unwrap()]);
    let text = String::from_utf8(output.stdout).unwrap();
    let line = text
        .lines()
        .find(|line| {
            line.contains("InconsistentDuplicateFacts")
                || line.contains("inconsistentDuplicateFacts")
        })
        .unwrap_or_else(|| panic!("{text}"));
    let expected = format!("body.htm:{}:", line_of(&document_set().1, "us-gaap:Assets"));
    assert!(line.starts_with(&expected), "{line}");
    assert!(
        text.lines()
            .last()
            .unwrap()
            .starts_with("head.htm, body.htm: "),
        "{text}"
    );
}

#[test]
fn a_report_package_reads_a_report_spread_over_several_documents() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("set-package");
    fs::create_dir_all(&folder).unwrap();
    let (head, body) = document_set();
    let package = folder.join("set.xbri");
    fs::write(
        &package,
        zip_archive(&[
            (
                "set/META-INF/reportPackage.json",
                r#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbri"}}"#,
            ),
            ("set/reports/annual/1-head.htm", &head),
            ("set/reports/annual/2-body.htm", &body),
        ]),
    )
    .unwrap();
    let json = output_json(&extract(&package, &[]));
    assert_valid(&json);
    assert_eq!(json["document"], "set.xbri");
    assert_eq!(
        json["facts"][1]["source"]["document"],
        "set.xbri/set/reports/annual/2-body.htm"
    );
}

#[test]
fn a_document_set_names_each_document_once_and_no_package() {
    let (head, body) = write_set("set-errors");
    let (head_str, body_str) = (head.to_str().unwrap(), body.to_str().unwrap());
    let again = head.parent().unwrap().join(".").join("head.htm");
    let output = ixtick(&["extract", head_str, body_str, again.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("more than once"), "{error}");

    let package = head.parent().unwrap().join("p.xbri");
    fs::write(&package, b"").unwrap();
    let output = ixtick(&["extract", head_str, package.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("must be the only file"), "{error}");
}
