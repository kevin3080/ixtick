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

- **Invalid cases** pass when ixtick returns an error.
- **Valid cases** pass when ixtick extracts exactly the facts of the instance the suite
  expects: concept, entity, period, dimensions, unit, decimals and exact value. Context
  and unit identifiers, prefixes and number formatting are left out of the comparison,
  and whitespace in text values is collapsed, because the suite writes its expected
  values without the line breaks of the source documents.
- **Out of scope** are the cases that test features ixtick does not support yet:
  footnotes, tuples, `ix:fraction` (not used in SEC filings) and document sets made of
  several documents.

## Results

<!-- results:begin -->

ixtick passes **116 of the 203 cases** in scope (57 %). Another 216 cases test features ixtick does not support yet.

```mermaid
pie showData title All 419 cases
    "Pass" : 116
    "Fail" : 87
    "Out of scope" : 216
```

| Group | Pass | Fail | Out of scope | Pass rate in scope |
| --- | ---: | ---: | ---: | ---: |
| `baseURIs` | 1 | 2 | 0 | 33 % |
| `continuation` | 17 | 1 | 1 | 94 % |
| `exclude` | 5 | 0 | 0 | 100 % |
| `footnotes` | 0 | 0 | 51 | – |
| `format` | 1 | 2 | 1 | 33 % |
| `fraction` | 0 | 0 | 63 | – |
| `header` | 0 | 2 | 4 | 0 % |
| `hidden` | 1 | 4 | 2 | 20 % |
| `html` | 0 | 3 | 0 | 0 % |
| `ids` | 2 | 1 | 6 | 67 % |
| `multiIO` | 0 | 0 | 10 | – |
| `nonFraction` | 42 | 15 | 5 | 74 % |
| `nonNumeric` | 20 | 41 | 3 | 33 % |
| `references` | 14 | 12 | 1 | 54 % |
| `relationships` | 0 | 0 | 13 | – |
| `resources` | 5 | 1 | 0 | 83 % |
| `specificationExamples` | 2 | 0 | 2 | 100 % |
| `transformations` | 4 | 0 | 0 | 100 % |
| `tuple` | 0 | 0 | 54 | – |
| `xmllang` | 2 | 3 | 0 | 40 % |

### Out of scope

- document sets: 21 cases
- footnotes: 64 cases
- ix:fraction: 67 cases
- tuples: 64 cases

### Failures

- accepts an invalid document (27): `baseURIs/FAIL-baseURI-on-ix-header.xml#V-1000`, `baseURIs/FAIL-baseURI-on-xhtml.xml#V-1001`, `header/FAIL-misplaced-ix-element-in-context.xml#V-1705`, `header/FAIL-missing-header.xml#V-1701`, `hidden/FAIL-empty-hidden.xml#V-1800`, `hidden/FAIL-hidden-illegal-content.xml#V-1802`, `hidden/FAIL-hidden-incorrect-order-in-header.xml#V-1803`, `hidden/FAIL-hidden-not-header-descendant.xml#V-1804`, `html/FAIL-a-name-attribute.xml#V-3100`, `html/FAIL-charset-on-meta.xml#V-3101`, `html/FAIL-empty-class-attribute.xml#V-3101`, `ids/FAIL-non-unique-id-references.xml#V-1906`, `nonFraction/FAIL-nonFraction-any-ix-attribute.xml#V-2200`, `nonFraction/FAIL-nonfraction-rule-no-xbrli-attributes.xml#V-2220`, `nonNumeric/FAIL-nonNumeric-any-ix-attribute.xml#V-2300`, `nonNumeric/FAIL-nonNumeric-illegal-null-namespace-attr.xml#V-2302`, `nonNumeric/FAIL-nonNumeric-no-xbrli-attributes.xml#V-2307`, `references/FAIL-empty-references.xml#V-2400`, `references/FAIL-missing-references-for-all-target-documents.xml#V-2404`, `references/FAIL-missing-references.xml#V-2403`, `references/FAIL-references-illegal-content.xml#V-2405`, `references/FAIL-references-illegal-location.xml#V-2406`, `references/FAIL-references-illegal-order-in-header.xml#V-2407`, `resources/FAIL-missing-resources.xml#V-2601`, `xmllang/FAIL-xml-lang-not-in-scope-for-footnote.xml#V-3000`, `xmllang/FAIL-xml-lang-on-ix-hidden-and-on-footnote.xml#V-3001`, `xmllang/FAIL-xml-lang-on-ix-hidden.xml#V-3002`
- extracts different facts (9): `nonFraction/PASS-nonFraction-ix-target-attr.xml#V-2232`, `nonNumeric/PASS-element-ix-nonNumeric-escape-03.xml#V-62`, `nonNumeric/PASS-element-ix-nonNumeric-escape-04.xml#V-63`, `nonNumeric/PASS-element-ix-nonNumeric-escape-05.xml#V-64`, `nonNumeric/PASS-element-ix-nonNumeric-escape-06.xml#V-65`, `nonNumeric/PASS-element-ix-nonNumeric-escape-07.xml#V-48`, `nonNumeric/PASS-nonNumeric-escape-with-html-base.xml#V-2313`, `nonNumeric/PASS-nonNumeric-ix-target-attr.xml#V-2318`, `references/PASS-references-ix-target-attr.xml#V-2412`
- transformation registry `http://www.xbrl.org/inlineXBRL/transformation/2010-04-20` not supported (51): `continuation/PASS-nonNumeric-continuation-transform.xml#V-1114`, `format/PASS-element-ix-nonFraction-ixt-num-nodecimals.xml#V-1402`, `format/PASS-format-numdash.xml#V-1403`, `nonFraction/PASS-attribute-ix-format-nonFraction-01.xml#V-3`, `nonFraction/PASS-element-ix-nonFraction-ixt-numcomma.xml#V-41`, `nonFraction/PASS-element-ix-nonFraction-ixt-numcommadot.xml#V-40`, `nonFraction/PASS-element-ix-nonFraction-ixt-numdash.xml#V-2245`, `nonFraction/PASS-element-ix-nonFraction-ixt-numdotcomma.xml#V-42`, `nonFraction/PASS-element-ix-nonFraction-ixt-numspacecomma.xml#V-43`, `nonFraction/PASS-element-ix-nonFraction-ixt-numspacedot.xml#V-44`, `nonFraction/PASS-nonFraction-ix-format-expanded-name-match.xml#V-2229`, `nonFraction/PASS-nonFraction-ix-format-valid.xml#V-2230`, `nonFraction/PASS-nonFraction-nesting-formats-2.xml#V-2235`, `nonFraction/PASS-nonFraction-nesting-formats.xml#V-2235`, `nonFraction/PASS-nonFraction-valid-sign-format-attr.xml#V-2239`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datedoteu-01.xml#V-32`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datedotus-01.xml#V-33`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datedotus-02.xml#V-23`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datedotus-03.xml#V-52`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongdaymonthuk-01.xml#V-77`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongmonthdayus-01.xml#V-78`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongmonthyear-01.xml#V-84`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelonguk-01.xml#V-34`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelonguk-02.xml#V-53`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongus-01.xml#V-35`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongus-02.xml#V-54`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-datelongyearmonth-01.xml#V-87`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortdaymonthuk-01.xml#V-79`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortmonthdayus-01.xml#V-80`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortmonthyear-01.xml#V-85`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortuk-01.xml#V-36`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortuk-02.xml#V-55`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortus-01.xml#V-37`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortus-02.xml#V-51`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateshortyearmonth-01.xml#V-83`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashdaymontheu-01.xml#V-86`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslasheu-01.xml#V-38`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslasheu-02.xml#V-22`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslasheu-03.xml#V-21`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashmonthdayus-01.xml#V-88`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashus-01.xml#V-39`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashus-02.xml#V-20`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashus-03.xml#V-19`, `nonNumeric/PASS-element-ix-nonNumeric-ixt-dateslashus-04.xml#V-49`, `nonNumeric/PASS-nonNumeric-ix-format-attr-expanded-name-match.xml#V-2316`, `nonNumeric/PASS-nonNumeric-ix-format-attr.xml#V-2315`, `references/PASS-ix-references-01.xml#V-89`, `references/PASS-ix-references-02.xml#V-90`, `references/PASS-ix-references-04.xml#V-92`, `references/PASS-ix-references-05.xml#V-93`, `references/PASS-ix-references-rule-multiple-matched-target.xml#V-2408`

<!-- results:end -->

## What the failures mean

- **Accepts an invalid document**: ixtick extracts facts from documents that break a
  rule of the specification, such as a missing `ix:header` or an `ix:hidden` element
  outside the header. Reporting these is part of validation.
- **Transformation registry not supported**: documents that use transformations from
  the first registry (2010), which predates the ones SEC filings use.
- **Extracts different facts**: relative URLs in escaped XHTML values are kept as they
  are, where the specification resolves them against the document's base URI, and facts
  sent to another output document with `ix:target` are extracted with the rest.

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
