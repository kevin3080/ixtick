//! Resolves continuation chains once the whole document is read, since an
//! `ix:continuation` may appear before or after the element continued at it.

use std::collections::{HashMap, HashSet};

use super::{
    ReportBuilder,
    content::Content,
    non_numeric::{Chain, Continuation},
};
use crate::{
    error::{Error, Result},
    limits::Limit,
    model::FactValue,
};

/// Indexes the continuations of a document and tracks which ones chains reach.
pub(super) struct Chains<'a> {
    by_id: HashMap<&'a str, &'a Continuation>,
    used: HashSet<&'a str>,
    holder_ancestors: &'a [Vec<usize>],
}

impl<'a> Chains<'a> {
    pub(super) fn new(
        continuations: &'a [Continuation],
        holder_ancestors: &'a [Vec<usize>],
    ) -> Self {
        Self {
            by_id: continuations
                .iter()
                .map(|continuation| (continuation.id.as_str(), continuation))
                .collect(),
            used: HashSet::new(),
            holder_ancestors,
        }
    }

    /// The content of a chain, from its start through every continuation it reaches.
    pub(super) fn resolve(&mut self, start: &'a Chain, max_bytes: usize) -> Result<Content> {
        let mut content = start.content.clone();
        let mut holders = vec![start.holder];
        let mut next = start.continued_at.as_deref();
        while let Some(id) = next {
            let continuation = self
                .by_id
                .get(id)
                .ok_or_else(|| Error::DanglingContinuation {
                    id: id.to_owned(),
                    position: start.position,
                })?;
            if !self.used.insert(id) {
                return Err(Error::ContinuationReused {
                    id: id.to_owned(),
                    position: start.position,
                });
            }
            let part = &continuation.chain;
            content.text.push_str(&part.content.text);
            content.html.push_str(&part.content.html);
            let length = content.html.len();
            if length > max_bytes {
                return Err(Error::LimitExceeded {
                    limit: Limit::TextBytes,
                    actual: length,
                    max: max_bytes,
                });
            }
            holders.push(part.holder);
            next = part.continued_at.as_deref();
        }
        self.check_nesting(&holders, start)?;
        Ok(content)
    }

    /// No part of a chain may be nested inside another part of the same chain.
    fn check_nesting(&self, holders: &[usize], start: &Chain) -> Result<()> {
        let members: HashSet<usize> = holders.iter().copied().collect();
        let nested = holders.iter().any(|holder| {
            self.holder_ancestors.get(*holder).is_some_and(|ancestors| {
                ancestors.iter().any(|ancestor| members.contains(ancestor))
            })
        });
        if nested {
            return Err(Error::NestedContinuation {
                id: start.continued_at.clone().unwrap_or_default(),
                position: start.position,
            });
        }
        Ok(())
    }

    /// Fails on the first continuation, in document order, that no chain reached.
    pub(super) fn check_all_used(&self, continuations: &[Continuation]) -> Result<()> {
        match continuations
            .iter()
            .find(|continuation| !self.used.contains(continuation.id.as_str()))
        {
            Some(orphan) => Err(Error::UnreferencedContinuation {
                id: orphan.id.clone(),
                position: orphan.chain.position,
            }),
            None => Ok(()),
        }
    }
}

impl ReportBuilder<'_> {
    /// Resolves every continuation chain and sets the value of each text fact.
    pub(super) fn resolve_text_facts(&mut self) -> Result<()> {
        let max_bytes = self.limits.max_text_bytes;
        let mut chains = Chains::new(&self.continuations, &self.holder_ancestors);
        let mut values = Vec::with_capacity(self.text_facts.len());
        for text_fact in &self.text_facts {
            let content = chains.resolve(&text_fact.chain, max_bytes)?;
            let displayed = text_fact.format.as_ref().map(|_| content.text.clone());
            let value = if text_fact.nil {
                FactValue::Nil
            } else if let Some(format) = &text_fact.format {
                let text = self
                    .transforms
                    .apply(format, &content.text)
                    .map_err(|source| Error::Transform {
                        source,
                        position: text_fact.chain.position,
                    })?;
                FactValue::Text(text)
            } else if text_fact.escape {
                FactValue::Text(content.html)
            } else {
                FactValue::Text(content.text)
            };
            values.push((text_fact.fact, value, displayed));
        }
        let mut contents = Vec::with_capacity(self.footnotes.len());
        for (_, chain) in &self.footnotes {
            contents.push(chains.resolve(chain, max_bytes)?.html);
        }
        chains.check_all_used(&self.continuations)?;
        for ((footnote, _), content) in self.footnotes.iter_mut().zip(contents) {
            footnote.content = content;
        }
        for (index, value, displayed) in values {
            let Some(fact) = self.report.facts.get_mut(index) else {
                continue;
            };
            fact.value = value;
            if let Some(inline) = fact.inline.as_mut() {
                inline.displayed = displayed;
            }
        }
        Ok(())
    }
}
