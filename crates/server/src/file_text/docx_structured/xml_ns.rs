//! Scoped XML namespace and OOXML `mc:AlternateContent` branch tracking for `.docx`.

use std::collections::HashMap;

use crate::file_text::xml::TagKind;
use crate::file_text::xml_strict::XmlAttr;

const WORDML_TRANSITIONAL_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const WORDML_STRICT_NS: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

const FALLBACK_CHOICE_PREFIXES: &[&str] = &[
    "w", "mc", "wps", "wpg", "wpc", "wp", "wp14", "wp15", "a", "pic", "w14", "w15", "w16", "w16se",
    "w16cid", "w16cex", "w16sdtdh", "v",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NsKind {
    Wordml,
    MarkupCompat,
    SupportedChoiceExt,
    Other,
    Unbound,
}

fn classify_ns(uri: &str) -> NsKind {
    match uri {
        WORDML_TRANSITIONAL_NS | WORDML_STRICT_NS => NsKind::Wordml,
        MC_NS => NsKind::MarkupCompat,
        "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
        | "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"
        | "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas"
        | "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
        | "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing"
        | "http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing"
        | "http://schemas.microsoft.com/office/word/2012/wordprocessingDrawing"
        | "http://schemas.openxmlformats.org/drawingml/2006/main"
        | "http://purl.oclc.org/ooxml/drawingml/main"
        | "http://schemas.openxmlformats.org/drawingml/2006/picture"
        | "http://purl.oclc.org/ooxml/drawingml/picture"
        | "http://schemas.microsoft.com/office/word/2010/wordml"
        | "http://schemas.microsoft.com/office/word/2012/wordml"
        | "http://schemas.microsoft.com/office/word/2015/wordml/symex"
        | "http://schemas.microsoft.com/office/word/2016/wordml/cid"
        | "http://schemas.microsoft.com/office/word/2018/wordml"
        | "http://schemas.microsoft.com/office/word/2018/wordml/cex"
        | "http://schemas.microsoft.com/office/word/2020/wordml/sdtdatahash"
        | "urn:schemas-microsoft-com:vml" => NsKind::SupportedChoiceExt,
        _ => NsKind::Other,
    }
}

/// Element-scoped XML namespace prefix table (`""` represents the default `xmlns` binding).
#[derive(Debug, Default)]
pub(super) struct NsScopeStack {
    active: HashMap<String, NsKind>,
    bindings: Vec<(String, Option<NsKind>)>,
    frames: Vec<usize>,
}

impl NsScopeStack {
    pub(super) fn enter_tag(&mut self, attrs: &[XmlAttr]) -> usize {
        let checkpoint = self.bindings.len();
        for attr in attrs {
            let prefix = if attr.name == "xmlns" {
                Some("")
            } else {
                attr.name.strip_prefix("xmlns:").filter(|p| !p.is_empty())
            };
            let Some(prefix) = prefix else {
                continue;
            };
            let next = if attr.truncated {
                NsKind::Other
            } else if attr.value.is_empty() {
                NsKind::Unbound
            } else {
                classify_ns(&attr.value)
            };
            let prev = self.active.insert(prefix.to_owned(), next);
            self.bindings.push((prefix.to_owned(), prev));
        }
        checkpoint
    }

    pub(super) fn finish_start(&mut self, checkpoint: usize, kind: TagKind) {
        match kind {
            TagKind::Open => self.frames.push(checkpoint),
            TagKind::SelfClosing => self.rewind_to(checkpoint),
        }
    }

    pub(super) fn pop_frame(&mut self) {
        if let Some(checkpoint) = self.frames.pop() {
            self.rewind_to(checkpoint);
        }
    }

    fn rewind_to(&mut self, checkpoint: usize) {
        while self.bindings.len() > checkpoint {
            if let Some((prefix, prev)) = self.bindings.pop() {
                if let Some(kind) = prev {
                    self.active.insert(prefix, kind);
                } else {
                    self.active.remove(&prefix);
                }
            }
        }
    }

    fn matches_prefix(&self, prefix: &str, kind: NsKind, fallback: &str) -> bool {
        match self.active.get(prefix) {
            Some(&bound) => bound == kind,
            None => prefix == fallback,
        }
    }

    pub(super) fn word_tag<'a>(&self, name: &'a str) -> Option<&'a str> {
        match name.split_once(':') {
            Some((prefix, local)) if self.matches_prefix(prefix, NsKind::Wordml, "w") => {
                Some(local)
            }
            None if self.active.get("") == Some(&NsKind::Wordml) || self.active.is_empty() => {
                Some(name)
            }
            _ => None,
        }
    }

    pub(super) fn mc_tag<'a>(&self, name: &'a str) -> Option<&'a str> {
        match name.split_once(':') {
            Some((prefix, local)) if self.matches_prefix(prefix, NsKind::MarkupCompat, "mc") => {
                Some(local)
            }
            None if self.active.get("") == Some(&NsKind::MarkupCompat) => Some(name),
            _ => None,
        }
    }

    pub(super) fn is_supported_choice_prefix(&self, prefix: &str) -> bool {
        match self.active.get(prefix) {
            Some(NsKind::Wordml | NsKind::MarkupCompat | NsKind::SupportedChoiceExt) => true,
            Some(NsKind::Other | NsKind::Unbound) => false,
            None => FALLBACK_CHOICE_PREFIXES.contains(&prefix),
        }
    }

    fn scoped_xml_attr<'a>(
        &self,
        attrs: &'a [XmlAttr],
        expected: &str,
        kind: NsKind,
        fallback: &str,
    ) -> Option<&'a XmlAttr> {
        attrs.iter().find(|attr| {
            if attr.name == "xmlns" || attr.name.starts_with("xmlns:") {
                return false;
            }
            match attr.name.split_once(':') {
                Some((prefix, local)) => {
                    local == expected && self.matches_prefix(prefix, kind, fallback)
                }
                None => attr.name == expected,
            }
        })
    }

    pub(super) fn word_attr<'a>(&self, attrs: &'a [XmlAttr], expected: &str) -> Option<&'a str> {
        self.scoped_xml_attr(attrs, expected, NsKind::Wordml, "w")
            .filter(|attr| !attr.truncated)
            .map(|attr| attr.value.as_str())
    }

    fn mc_xml_attr<'a>(&self, attrs: &'a [XmlAttr], expected: &str) -> Option<&'a XmlAttr> {
        self.scoped_xml_attr(attrs, expected, NsKind::MarkupCompat, "mc")
    }
}

#[derive(Debug, Clone, Copy)]
struct AltFrame {
    inner_depth: usize,
    branch_chosen: bool,
    branch_active: bool,
}

/// Tracks nested `mc:AlternateContent` elements so at most one supported branch is extracted.
#[derive(Debug, Default)]
pub(super) struct AltStack {
    frames: Vec<AltFrame>,
}

impl AltStack {
    pub(super) fn is_skipping(&self) -> bool {
        self.frames
            .last()
            .is_some_and(|frame| frame.inner_depth == 0 || !frame.branch_active)
    }

    pub(super) fn note_skipped_open(&mut self, kind: TagKind) {
        if kind == TagKind::Open
            && let Some(top) = self.frames.last_mut()
        {
            top.inner_depth = top.inner_depth.saturating_add(1);
        }
    }

    pub(super) fn note_skipped_close(&mut self) {
        if let Some(top) = self.frames.last_mut() {
            top.inner_depth = top.inner_depth.saturating_sub(1);
        }
    }

    pub(super) fn on_start(
        &mut self,
        ns: &NsScopeStack,
        mc: Option<&str>,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> bool {
        if let Some(top) = self.frames.last_mut() {
            if top.inner_depth >= 1 && !top.branch_active {
                if kind == TagKind::Open {
                    top.inner_depth = top.inner_depth.saturating_add(1);
                }
                return true;
            }
            if top.inner_depth == 0 {
                let take = match mc {
                    Some("Choice") => !top.branch_chosen && Self::choice_supported(ns, attrs),
                    Some("Fallback") => !top.branch_chosen,
                    _ => false,
                };
                if take {
                    top.branch_chosen = true;
                }
                if kind == TagKind::Open {
                    top.inner_depth = 1;
                    top.branch_active = take;
                }
                return true;
            }
        }
        if mc == Some("AlternateContent") {
            if kind == TagKind::Open {
                if let Some(parent) = self.frames.last_mut() {
                    parent.inner_depth = parent.inner_depth.saturating_add(1);
                }
                self.frames.push(AltFrame {
                    inner_depth: 0,
                    branch_chosen: false,
                    branch_active: false,
                });
            }
            return true;
        }
        if kind == TagKind::Open
            && let Some(top) = self.frames.last_mut()
        {
            top.inner_depth = top.inner_depth.saturating_add(1);
        }
        false
    }

    pub(super) fn on_end(&mut self) -> bool {
        let Some(top) = self.frames.last_mut() else {
            return false;
        };
        if top.inner_depth == 0 {
            self.frames.pop();
            if let Some(parent) = self.frames.last_mut() {
                parent.inner_depth = parent.inner_depth.saturating_sub(1);
            }
            return true;
        }
        if top.inner_depth == 1 {
            top.inner_depth = 0;
            top.branch_active = false;
            return true;
        }
        let active = top.branch_active;
        top.inner_depth -= 1;
        !active
    }

    fn choice_supported(ns: &NsScopeStack, attrs: &[XmlAttr]) -> bool {
        ns.mc_xml_attr(attrs, "Requires").is_some_and(|attr| {
            if attr.truncated {
                return false;
            }
            let mut prefixes = attr.value.split_ascii_whitespace().peekable();
            prefixes.peek().is_some() && prefixes.all(|p| ns.is_supported_choice_prefix(p))
        })
    }
}
