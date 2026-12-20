//! Reads the test cases of the conformance suite from its index and control files.

use std::{
    fs,
    path::{Path, PathBuf},
};

use quick_xml::{Reader, events::Event};

/// What a test case expects from a processor.
pub enum Expected {
    /// The documents must be rejected.
    Invalid,
    /// The documents must produce these XBRL instances, one per target document:
    /// `None` names the default one.
    Valid(Vec<(Option<String>, PathBuf)>),
}

/// One variation of a test case.
pub struct Case {
    /// The test case group, which is its directory, such as `nonNumeric`.
    pub group: String,
    /// A stable name: the control file and the variation identifier.
    pub name: String,
    /// The Inline XBRL documents to read, as one document set.
    pub inputs: Vec<PathBuf>,
    pub expected: Expected,
}

/// Every case listed by the suite's `index.xml`, in index order.
pub fn cases(suite: &Path) -> Vec<Case> {
    let index = fs::read(suite.join("index.xml")).unwrap();
    let mut cases = Vec::new();
    for uri in attribute_values(&index, "testcase", "uri") {
        let control = suite.join("tests").join(&uri);
        let group = uri.split('/').next().unwrap().to_owned();
        cases.extend(variations(&control, &group, &uri));
    }
    cases
}

fn attribute_values(xml: &[u8], element: &str, attribute: &str) -> Vec<String> {
    let mut reader = Reader::from_reader(xml);
    let mut values = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Start(start) | Event::Empty(start) if start.local_name().as_ref() == element => {
                if let Some(value) = start.try_get_attribute(attribute).unwrap() {
                    values.push(value.value.into_owned());
                }
            }
            Event::Eof => return values,
            _ => {}
        }
    }
}

/// The variations of one control file. Element names are matched by local name:
/// control files use a single conformance namespace.
fn variations(control: &Path, group: &str, uri: &str) -> Vec<Case> {
    let xml = fs::read(control).unwrap();
    let directory = control.parent().unwrap();
    let mut reader = Reader::from_reader(xml.as_slice());
    let mut cases = Vec::new();
    let mut id = String::new();
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    let mut invalid = false;
    let mut in_result = false;
    loop {
        match reader.read_event().unwrap() {
            Event::Start(start) | Event::Empty(start) => match start.local_name().as_ref() {
                "variation" => {
                    id = attribute(&start, "id");
                    inputs.clear();
                    outputs.clear();
                }
                "result" => {
                    in_result = true;
                    invalid = attribute(&start, "expected") == "invalid";
                }
                "instance" => {
                    let target = Some(attribute(&start, "target")).filter(|t| !t.is_empty());
                    let path = directory.join(reader.read_text(start.name()).unwrap().trim());
                    if in_result {
                        outputs.push((target, path));
                    } else {
                        inputs.push(path);
                    }
                }
                _ => {}
            },
            Event::End(end) => match end.local_name().as_ref() {
                "result" => in_result = false,
                "variation" => cases.push(Case {
                    group: group.to_owned(),
                    name: format!("{uri}#{id}"),
                    inputs: std::mem::take(&mut inputs),
                    expected: if invalid {
                        Expected::Invalid
                    } else {
                        Expected::Valid(std::mem::take(&mut outputs))
                    },
                }),
                _ => {}
            },
            Event::Eof => return cases,
            _ => {}
        }
    }
}

fn attribute(start: &quick_xml::events::BytesStart<'_>, name: &str) -> String {
    start
        .try_get_attribute(name)
        .unwrap()
        .map_or_else(String::new, |value| value.value.into_owned())
}
