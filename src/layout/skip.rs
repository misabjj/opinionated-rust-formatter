use syn::{Attribute, Item, Stmt};

pub(super) fn skipped(attributes: &[Attribute]) -> bool {
    attributes
        .iter()
        .any(|attribute| {
            let path = attribute.path();

            path.segments.len() == 2
                && path.segments[0].ident == "rustfmt"
                && path.segments[1].ident == "skip"
        })
}

pub(super) fn skipped_item(item: &Item) -> bool {
    let attributes = match item {
        Item::Fn(function) => &function.attrs,

        Item::Mod(module) => &module.attrs,

        Item::Impl(implementation) => &implementation.attrs,

        Item::Trait(declaration) => &declaration.attrs,

        Item::Struct(record) => &record.attrs,

        Item::Macro(invocation) => &invocation.attrs,

        _ => return false,
    };

    skipped(attributes)
}

pub(super) fn skipped_statement(statement: &Stmt) -> bool {
    match statement {
        Stmt::Local(binding) => skipped(&binding.attrs),

        Stmt::Macro(invocation) => skipped(&invocation.attrs),

        _ => false,
    }
}

// Both syn visitors must stop at the same boundaries, before any child edits.
macro_rules! respect_skips {
    () => {
        fn visit_item(&mut self, item: &'tree syn::Item) {
            if !skip::skipped_item(item) {
                syn::visit::visit_item(self, item);
            }
        }

        fn visit_stmt(&mut self, statement: &'tree syn::Stmt) {
            if !skip::skipped_statement(statement) {
                syn::visit::visit_stmt(self, statement);
            }
        }

        fn visit_impl_item_fn(&mut self, method: &'tree syn::ImplItemFn) {
            if !skip::skipped(&method.attrs) {
                syn::visit::visit_impl_item_fn(self, method);
            }
        }

        fn visit_trait_item_fn(&mut self, method: &'tree syn::TraitItemFn) {
            if !skip::skipped(&method.attrs) {
                syn::visit::visit_trait_item_fn(self, method);
            }
        }
    };
}

pub(super) use respect_skips;
