use super::{Layout, skipped};
use std::collections::{HashMap, VecDeque};
use syn::{Item, ItemUse, UseGroup, UseTree, spanned::Spanned, visit::Visit};

// rustfmt may sort imports and collapse a short group. Match the tree rather
// than its position, tracking repeated imports in different scopes in order.
#[derive(Default)]
pub(super) struct ImportLayouts {
    multiline: HashMap<String, VecDeque<bool>>,
}

fn group(tree: &UseTree) -> Option<&UseGroup> {
    match tree {
        UseTree::Path(path) => group(&path.tree),

        UseTree::Group(group) if group.items.len() > 1 => Some(group),

        _ => None,
    }
}

fn import_key(tree: &UseTree) -> String {
    match tree {
        UseTree::Path(path) => {
            format!("{}::{}", path.ident, import_key(&path.tree))
        }

        UseTree::Name(name) => name.ident.to_string(),

        UseTree::Rename(alias) => {
            format!("{} as {}", alias.ident, alias.rename)
        }

        UseTree::Glob(_) => "*".to_owned(),

        UseTree::Group(group) => {
            let mut keys =
                group.items
                    .iter()
                    .map(import_key)
                    .collect::<Vec<_>>();

            keys.sort_unstable();

            format!("{{{}}}", keys.join(","))
        }
    }
}

impl Visit<'_> for ImportLayouts {
    fn visit_item_use(&mut self, import: &ItemUse) {
        if let Some(group) = group(&import.tree) {
            let braces = group.brace_token.span;

            self.multiline
                .entry(import_key(&import.tree))
                .or_default()
                .push_back(
                    braces.open().start().line != braces.close().end().line,
                );
        }
    }
}

impl Layout<'_> {
    pub(super) fn restore_import(&mut self, import: &ItemUse) {
        if self.imports.multiline.is_empty() {
            return;
        }

        let Some(group) = group(&import.tree) else {
            return;
        };

        let expanded = self
            .imports
            .multiline
            .get_mut(&import_key(&import.tree))
            .and_then(VecDeque::pop_front);

        let braces = group.brace_token.span;

        if expanded != Some(true)
            || skipped(&import.attrs)
            || braces.open().start().line != braces.close().end().line
        {
            return;
        }

        let (body, closing) = self.indented_breaks(import.use_token.span);
        let mut previous = braces.open();

        for pair in group.items.pairs() {
            self.whitespace(previous, pair.value().span(), &body);

            previous = pair
                .punct()
                .map_or_else(|| pair.value().span(), |comma| comma.span());
        }

        let ending = if group.items.trailing_punct() {
            closing
        } else {
            format!(",{closing}")
        };

        self.whitespace(previous, braces.close(), &ending);
    }

    pub(super) fn separate_imports(&mut self, items: &[Item]) {
        for pair in items.windows(2) {
            if let [Item::Use(previous), Item::Use(next)] = pair
                && (self.is_multiline(previous.tree.span())
                    || self.is_multiline(next.tree.span()))
            {
                self.gap(previous.span(), next.span(), true);
            }
        }
    }
}
