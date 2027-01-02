//! Search in file: D-28's state and results.
//!
//! The view is `screens::search_panel`. Everything here answers one question:
//! for the term in the field, what matches, and where does choosing a match
//! take you.

use crdt::NodeId;

use crate::State;

/// One match, with everything a result row draws.
pub(crate) struct Hit {
    pub node: NodeId,
    /// What matched, verbatim: a layer name, or a text run.
    pub label: String,
    /// Where the match starts in `label`, for the highlight.
    pub at: usize,
    /// How long the matched part is.
    pub len: usize,
    /// `Page / Parent` — where the node lives, for the breadcrumb.
    pub crumb: String,
    /// The page holding it, so choosing a hit can switch to it.
    pub page: Option<NodeId>,
    pub kind: client::tree::Kind,
}

/// Everything the panel lists for one term.
#[derive(Default)]
pub(crate) struct Results {
    pub layers: Vec<Hit>,
    pub text: Vec<Hit>,
    /// Components whose name matches: `(name, variants)`.
    pub components: Vec<(String, usize)>,
    /// How many pages the hits span, for the footer.
    pub pages: usize,
}

impl State {
    /// Whether the rail is showing search results instead of the tree.
    ///
    /// **The field's text is the mode.** D-28 replaces the Design panel while
    /// a term is present, and clearing the field is the way back — one state,
    /// not a flag that can disagree with what the person sees in the box.
    #[must_use]
    pub(crate) fn searching(&self) -> bool {
        !self.find_field.text.trim().is_empty()
    }

    /// Every match for the field's term, grouped the way D-28 draws them.
    #[must_use]
    pub(crate) fn file_matches(&self) -> Results {
        let needle = self.find_field.text.trim().to_lowercase();
        let mut out = Results::default();
        if needle.is_empty() {
            return out;
        }
        let doc = self.doc.editor.document();
        let active = self.active_page();
        let mut pages_hit = std::collections::HashSet::new();

        for node in doc.nodes() {
            if doc.is_removed(node) {
                continue;
            }
            let tag = doc.get(node, client::tree::TAG).unwrap_or_default();
            // Reserved nodes are not results: the theme is not a layer, and a
            // component definition is listed in its own group below.
            if tag == doc::Theme::NODE_TAG
                || tag == client::component::TAG_VALUE
                || tag == client::page::TAG_VALUE
            {
                continue;
            }
            let page = self.page_of(node);
            if page.is_none() {
                // The page nodes themselves, and anything orphaned.
                continue;
            }
            if !self.find_all_pages && page != active {
                continue;
            }

            let name = doc.get(node, client::tree::NAME).unwrap_or_default();
            if let Some(at) = name.to_lowercase().find(&needle) {
                pages_hit.extend(page);
                out.layers.push(Hit {
                    node,
                    label: name.to_owned(),
                    at,
                    len: needle.len(),
                    crumb: self.crumb_of(node),
                    page,
                    kind: client::tree::Kind::from_tag(tag),
                });
            }

            if tag == doc::jsx::TEXT_TAG
                && let Some(content) = doc.get(node, doc::jsx::node::key::TEXT)
                && let Some(at) = content.to_lowercase().find(&needle)
            {
                pages_hit.extend(page);
                out.text.push(Hit {
                    node,
                    label: content.to_owned(),
                    at,
                    len: needle.len(),
                    crumb: self.crumb_of(node),
                    page,
                    kind: client::tree::Kind::Text,
                });
            }
        }

        for name in client::component::names(&self.doc.editor) {
            if name.to_lowercase().contains(&needle) {
                let variants = client::component::library(&self.doc.editor)
                    .get(&name)
                    .and_then(client::component::table)
                    .map(|cva| cva.variants.values().map(|values| values.len()).product())
                    .unwrap_or(0);
                out.components.push((name, variants));
            }
        }

        out.pages = pages_hit.len();
        out
    }

    /// Choose a hit: switch to its page if it is on another one, and select.
    pub(crate) fn choose_hit(&mut self, node: NodeId, page: Option<NodeId>) {
        if let Some(page) = page
            && self.active_page() != Some(page)
        {
            self.choose_page(page);
        }
        self.doc.editor.selection_mut().select(node);
        self.field = 0;
        self.edits += 1;
    }

    /// Select the first hit, which is what Enter in the field means.
    pub(crate) fn choose_first_hit(&mut self) {
        let results = self.file_matches();
        if let Some(hit) = results.layers.first().or_else(|| results.text.first()) {
            let (node, page) = (hit.node, hit.page);
            self.choose_hit(node, page);
        }
    }

    /// Stop searching: clear the field, which is the mode.
    pub(crate) fn clear_search(&mut self) {
        self.find_open = false;
        self.find_field.text.clear();
        self.find_searched.clear();
        self.find_field.focused = false;
        self.focus_field = None;
        self.edits += 1;
    }

    /// Notice the field changed since the last frame.
    ///
    /// Rune owns the field and has no change hook, so this is polled — the
    /// same shape as the dashboard's search. Returns whether a redraw is due.
    pub(crate) fn find_changed(&mut self) -> bool {
        if !self.find_open {
            return false;
        }
        let term = self.find_field.text.trim().to_owned();
        if term == self.find_searched {
            return false;
        }
        self.find_searched = term;
        true
    }

    /// Put the keyboard in the search field.
    pub(crate) fn open_search(&mut self) {
        self.find_open = true;
        self.rail_tab = crate::RailTab::Design;
        self.rail_open = true;
        let end = self.find_field.text.len();
        self.find_field.set_selection(0, end);
        self.find_field.focused = true;
        // The field_shell's key, which is what `Tx::focus` resolves — the
        // dashboard's dialog proved the pattern. The first version said
        // "find-input", a key no element has: the flag drew a caret while
        // the keyboard went nowhere, which is this trap's third appearance.
        self.focus_field = Some("find-shell");
    }

    /// The page a node lives under, by walking up to a child of the root.
    #[must_use]
    pub(crate) fn page_of(&self, node: NodeId) -> Option<NodeId> {
        let doc = self.doc.editor.document();
        let mut current = node;
        for _ in 0..=doc.nodes().len() {
            let (parent, _) = doc.placement(current)?;
            if doc.get(current, client::tree::TAG) == Some(client::page::TAG_VALUE) {
                return Some(current);
            }
            if parent == client::ROOT {
                return None;
            }
            current = parent;
        }
        None
    }

    /// `Page / Parent`, the breadcrumb under a result.
    fn crumb_of(&self, node: NodeId) -> String {
        let doc = self.doc.editor.document();
        let mut parts = Vec::new();
        let mut current = node;
        for _ in 0..=doc.nodes().len() {
            let Some((parent, _)) = doc.placement(current) else {
                break;
            };
            if parent == client::ROOT {
                break;
            }
            parts.push(
                doc.get(parent, client::tree::NAME)
                    .unwrap_or("Layer")
                    .to_owned(),
            );
            current = parent;
        }
        parts.reverse();
        parts.join(" / ")
    }
}
