# Conformance

How ixtick does on the [Inline XBRL 1.1 conformance suite](https://specifications.xbrl.org/work-product-index-inline-xbrl-inline-xbrl-1.1.html)
published by XBRL International: 419 cases, each one or more Inline XBRL documents
and the expected result.

```mermaid
flowchart LR
    case["Test case"] --> kind{"Expected<br/>result"}
    kind -- invalid --> reject["ixtick must<br/>reject the document"]
    kind -- valid --> extract["ixtick must extract<br/>the expected facts"]
    extract --> compare["Compared fact by fact with<br/>the suite's XBRL instance"]
```

- **Invalid cases** pass when ixtick returns an error or reports a finding of error
  severity.
- **Valid cases** pass when ixtick reports no error finding and extracts exactly the facts of each instance the
  suite expects, one per target document: concept, entity, period, dimensions, unit, decimals and exact value, and
  the same footnote relationships: link role, arcrole, order, and the footnote (role,
  language, title and content) or fact each one leads to. Context, unit and fact
  identifiers, prefixes and number formatting are left out of the comparison,
  and whitespace in text values is collapsed, because the suite writes its expected
  values without the line breaks of the source documents.
- **Out of scope** are the cases that test features ixtick does not support yet:
  tuples and `ix:fraction` (not used in SEC filings). Cases with several input
  documents are read as one document set, in the order the case lists them.

## Results

<!-- results:begin -->

ixtick passes **207 of the 276 cases** in scope (75 %). Another 143 cases test features ixtick does not support yet.

```mermaid
pie showData title All 419 cases
    "Pass" : 207
    "Fail" : 69
    "Out of scope" : 143
```

| Group | Pass | Fail | Out of scope | Pass rate in scope |
| --- | ---: | ---: | ---: | ---: |
| `baseURIs` | 2 | 1 | 0 | 67 % |
| `continuation` | 18 | 1 | 0 | 95 % |
| `exclude` | 5 | 0 | 0 | 100 % |
| `footnotes` | 42 | 6 | 3 | 88 % |
| `format` | 1 | 2 | 1 | 33 % |
| `fraction` | 0 | 0 | 63 | – |
| `header` | 5 | 0 | 1 | 100 % |
| `hidden` | 5 | 0 | 2 | 100 % |
| `html` | 0 | 3 | 0 | 0 % |
| `ids` | 7 | 0 | 2 | 100 % |
| `multiIO` | 2 | 2 | 6 | 50 % |
| `nonFraction` | 45 | 12 | 5 | 79 % |
| `nonNumeric` | 24 | 37 | 3 | 39 % |
| `references` | 22 | 5 | 0 | 81 % |
| `relationships` | 12 | 0 | 1 | 100 % |
| `resources` | 6 | 0 | 0 | 100 % |
| `specificationExamples` | 2 | 0 | 2 | 100 % |
| `transformations` | 4 | 0 | 0 | 100 % |
| `tuple` | 0 | 0 | 54 | – |
| `xmllang` | 5 | 0 | 0 | 100 % |

### Out of scope

- ix:fraction: 75 cases
- tuples: 68 cases

### Failures

- accepts an invalid document (5): `baseURIs/FAIL-baseURI-on-xhtml.xml#V-1001`, `footnotes/FAIL-footnote-invalid-element-content.xml#V-1306`, `html/FAIL-a-name-attribute.xml#V-3100`, `html/FAIL-charset-on-meta.xml#V-3101`, `html/FAIL-empty-class-attribute.xml#V-3101`
- extracts different facts (6): `nonNumeric/PASS-element-ix-nonNumeric-escape-03.xml#V-62`, `nonNumeric/PASS-element-ix-nonNumeric-escape-04.xml#V-63`, `nonNumeric/PASS-element-ix-nonNumeric-escape-05.xml#V-64`, `nonNumeric/PASS-element-ix-nonNumeric-escape-06.xml#V-65`, `nonNumeric/PASS-element-ix-nonNumeric-escape-07.xml#V-48`, `nonNumeric/PASS-nonNumeric-escape-with-html-base.xml#V-2313`
- extracts different relationships (5): `footnotes/PASS-element-link-footnote-resolved-uris.xml#V-81`, `footnotes/PASS-footnote-nested-xml-base-decls.xml#V-1320`, `footnotes/PASS-footnote-relative-uris-object-tag.xml#V-1325`, `footnotes/PASS-footnote-uris-with-spaces.xml#V-1326`, `footnotes/PASS-footnote-xml-base-xhtml-base-no-interaction.xml#V-1329`
- transformation registry `http://www.xbrl.org/inlineXBRL/transformation/2010-04-20` not supported (53): `continuation/PASS-nonNumeric-continuation-transform.xml#V-1114`, `format/PASS-element-ix-nonFraction-ixt-num-nodecimals.xml#V-1402`, `format/PASS-format-numdash.xml#V-1403`, `multiIO/PASS-ix-references-06.xml#V-94`, `multiIO/PASS-ix-references-07.xml#V-95`, `nonFraction/PASS-attribute-ix-format-nonFraction-01.xml#V-3`, `nonFraction/PASS-element-ix-nonFraction-ixt-numcomma.xml#V-41`, `nonFraction/PASS-element-ix-nonFraction-ixt-numcommadot.xml#V-40`, `nonFraction/PASS-element-ix-nonFraction-ixt-numdash.xml#V-2245`, `nonFraction/PASS-element-ix-nonFraction-ixt-numdotcomma.xml#V-42`, `nonFraction/PASS-element-ix-nonFraction-ixt-numspacecomma.xml#V-43`, `nonFraction/PASS-element-ix-nonFraction-ixt-numspacedot.xml#V-44`, `nonFraction/PASS-nonFraction-ix-format-expanded-name-match.xml#V-2229`, `nonFraction/PASS-nonFraction-ix-format-valid.xml#V-2230`, `nonFraction/PASS-nonFraction-nesting-formats-2.xml#V-2235`, `nonFraction/PASS-nonFraction-nesting-formats.xml#V-2235`, `nonFraction/PASS-nonFraction-valid-sign-format-attr.xml#V-2239`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datedoteu-01.xml#V-32`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datedotus-01.xml#V-33`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datedotus-02.xml#V-23`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datedotus-03.xml#V-52`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongdaymonthuk-01.xml#V-77`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongmonthdayus-01.xml#V-78`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongmonthyear-01.xml#V-84`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelonguk-01.xml#V-34`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelonguk-02.xml#V-53`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongus-01.xml#V-35`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongus-02.xml#V-54`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongyearmonth-01.xml#V-87`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortdaymonthuk-01.xml#V-79`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortmonthdayus-01.xml#V-80`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortmonthyear-01.xml#V-85`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortuk-01.xml#V-36`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortuk-02.xml#V-55`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortus-01.xml#V-37`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortus-02.xml#V-51`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortyearmonth-01.xml#V-83`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashdaymontheu-01.xml#V-86`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslasheu-01.xml#V-38`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslasheu-02.xml#V-22`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslasheu-03.xml#V-21`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashmonthdayus-01.xml#V-88`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashus-01.xml#V-39`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashus-02.xml#V-20`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashus-03.xml#V-19`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashus-04.xml#V-49`, `nonNumeric/PASS-nonNumeric-ix-format-attr-expanded-name-match.xml#V-2316`, `nonNumeric/PASS-nonNumeric-ix-format-attr.xml#V-2315`, `references/PASS-ix-references-01.xml#V-89`, `references/PASS-ix-references-02.xml#V-90`, `references/PASS-ix-references-04.xml#V-92`, `references/PASS-ix-references-05.xml#V-93`, `references/PASS-ix-references-rule-multiple-matched-target.xml#V-2408`

<!-- results:end -->

## What the failures mean

- **Accepts an invalid document**: the document breaks a rule ixtick does not check
  yet: rules of the XHTML schema on HTML elements (including elements of other
  namespaces inside a footnote) and `xml:base` outside the Inline XBRL elements.
- **Transformation registry not supported**: documents that use transformations from
  the first registry (2010), which predates the ones SEC filings use.
- **Extracts different facts** and **extracts different relationships**: relative URLs
  in escaped XHTML values and in footnotes are kept as they are, where the
  specification resolves them against the document's base URI.

## Reproduce

Download the suite as explained in [`scripts/README.md`](../scripts/README.md), then:

```bash
cargo test -p ixtick-core --test conformance
```

The test checks the outcome of every case against
[`expected.txt`](../crates/ixtick-core/tests/conformance/expected.txt) and fails when a
case changes, in either direction. CI downloads the suite and runs this test on every
pull request. Add `-- --nocapture` to see why each case fails.
After a change that makes more cases pass, record the new results and regenerate this
page:

```bash
IXTICK_UPDATE_CONFORMANCE=1 cargo test -p ixtick-core --test conformance
```

## Report packages

ixtick checks report packages against
[Report Package 1.0](https://www.xbrl.org/Specification/report-package/REC-2023-09-22+corrected-errata-2025-03-11/report-package-REC-2023-09-22+corrected-errata-2025-03-11.html)
(Recommendation of 2023-09-22 with the errata of 2025-03-11). XBRL International does
not publish its conformance suite openly, so the reader was compared with Arelle 2.49.0
on one broken package for each error code, built like the cases of the unit tests in
`crates/ixtick-core/src/dts/report_package.rs`. Both report the same code on every case
but four, where ixtick follows the specification:

| Package | Specification | Arelle | ixtick |
| --- | --- | --- | --- |
| Entries in two top-level folders, each with a `reports` folder | §4.1: it MUST contain a single top-level directory, else `rpe:invalidDirectoryStructure` | Does not identify it as a report package, raises nothing and reads a report from one folder | `rpe:invalidDirectoryStructure` |
| `META-INF/reportPackage.json` at the root of the archive, with a Report Package 1.0 document type | §4.1 and §8: it is treated as a future report package; its JSON is checked, and a document type the processor does not support raises `rpe:unsupportedReportPackageVersion` | `rpe:invalidDirectoryStructure` | `rpe:unsupportedReportPackageVersion`, or `rpe:invalidJSON` and `rpe:invalidJSONStructure` for broken JSON |
| A `.zip` without `META-INF/reportPackage.json` whose `reports` folder breaks a rule, such as holding no report | §4.7, §5.2 and §5.2.1 apply to every report package, with or without the JSON file (§4.4) | Raises nothing: it looks for the `reports` folder under `<folder>//reports`, with two slashes, so it skips these rules unless the JSON file is present | `rpe:missingReport`, `rpe:multipleReportsInSubdirectory` and the rest |
| A `.zip` with neither `META-INF/reportPackage.json` nor a `reports` folder | §4.3: a processor MAY take it for a taxonomy package; one that processes reports would typically reject it | Takes it for a taxonomy package and loads no report | `rpe:missingReportsDirectory` |

On a real ESEF report package from [filings.xbrl.org](https://filings.xbrl.org),
neither finds an `rpe:` error and both read the same 422 facts.
