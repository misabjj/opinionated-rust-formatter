use anyhow::{Context, Result};
use proc_macro2::Span;
use std::collections::{BTreeMap, HashSet};
use syn::{
    Attribute, Expr, ImplItem, Item, Stmt, TraitItem,
    spanned::Spanned,
    visit::{self, Visit},
};

pub fn apply(source: &str, indent: usize) -> Result<String> {
    let file =
        syn::parse_file(source).context("could not parse rustfmt output")?;

    let mut layout = Layout {
        source,
        indent,
        edits: BTreeMap::new(),
        chains: HashSet::new(),
    };

    layout.visit_file(&file);
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0;

    for (start, (end, replacement)) in layout.edits {
        if start < cursor {
            continue;
        }

        output.push_str(&source[cursor..start]);
        output.push_str(&replacement);
        cursor = end;
    }

    output.push_str(&source[cursor..]);
    syn::parse_file(&output).context("formatted output failed syntax check")?;
    Ok(output)
}

struct Layout<'source> {
    source: &'source str,
    indent: usize,
    edits:  BTreeMap<usize, (usize, String)>,
    chains: HashSet<usize>,
}

fn skipped(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let path = attribute.path();
        path.segments.len() == 2
            && path.segments[0].ident == "rustfmt"
            && path.segments[1].ident == "skip"
    })
}

fn expression(statement: &Stmt) -> Option<&Expr> {
    match statement {
        Stmt::Expr(Expr::Assign(assign), _) => Some(&assign.right),

        Stmt::Expr(value, _) => Some(value),

        Stmt::Local(local) => {
            local.init.as_ref().map(|init| init.expr.as_ref())
        }

        _ => None,
    }
}

fn methods(mut value: &Expr) -> Vec<Span> {
    let mut dots = Vec::new();

    loop {
        match value {
            Expr::MethodCall(call) => {
                dots.push(call.dot_token.span);
                value = &call.receiver;
            }

            Expr::Try(attempt) => value = &attempt.expr,

            Expr::Await(wait) => value = &wait.base,

            _ => return dots,
        }
    }
}

fn separate(statement: &Stmt, after: bool) -> bool {
    let Some(value) = expression(statement) else {
        return false;
    };

    if after
        && let Stmt::Local(binding) = statement
        && binding.let_token.span.start().line
            < binding.semi_token.span.end().line
    {
        return true;
    }

    match value {
        Expr::If(_)
        | Expr::ForLoop(_)
        | Expr::Loop(_)
        | Expr::While(_)
        | Expr::Match(_)
        | Expr::Block(_)
        | Expr::Closure(_) => true,

        Expr::Return(_) => !after,

        Expr::Struct(literal) => {
            after && literal.span().start().line != literal.span().end().line
        }

        Expr::Call(call) => {
            call.args.iter().any(|arg| matches!(arg, Expr::Closure(_)))
        }

        _ => methods(value).len() >= 3,
    }
}

impl Layout<'_> {
    // Change only whitespace between syntax nodes. Never cross comments.
    fn gap(&mut self, left: Span, right: Span, blank: bool) {
        let start = left.byte_range().end;
        let end = right.byte_range().start;
        let Some(space) = self.source.get(start..end) else {
            return;
        };

        if !space.trim().is_empty() {
            return;
        }

        let Some((_, indent)) = space.rsplit_once('\n') else {
            return;
        };

        let prefix = if blank { "\n\n" } else { "\n" };

        self.edits.insert(start, (end, format!("{prefix}{indent}")));
    }

    fn arguments(
        &mut self,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
    ) {
        for (pair, next) in args.pairs().zip(args.iter().skip(1)) {
            if let Some(comma) = pair.punct() {
                self.gap(comma.span(), next.span(), false);
            }
        }
    }

    fn chain(&mut self, value: &Expr) {
        let Expr::MethodCall(call) = value else {
            return;
        };

        if !self.chains.insert(call.dot_token.span.byte_range().start) {
            return;
        }

        let dots = methods(value);

        if dots.len() < 3 {
            return;
        }

        let start = value.span().byte_range().start;
        let line =
            &self.source[..start]
                .rsplit('\n')
                .next()
                .unwrap_or_default();

        let base = line.len() - line.trim_start().len();
        let indent = " ".repeat(base + self.indent);

        for dot in dots {
            let end = dot.byte_range().start;
            self.chains.insert(end);
            let prefix = &self.source[..end];
            let start = prefix.trim_end().len();

            if prefix[start..].contains('\n') {
                continue;
            }

            self.edits.insert(start, (end, format!("\n{indent}")));
        }
    }
}

impl<'tree> Visit<'tree> for Layout<'_> {
    fn visit_file(&mut self, file: &'tree syn::File) {
        if skipped(&file.attrs) {
            return;
        }

        for pair in file.items.windows(2) {
            if matches!(&pair[0], Item::Fn(_))
                && matches!(&pair[1], Item::Fn(_))
            {
                self.gap(pair[0].span(), pair[1].span(), true);
            }
        }

        visit::visit_file(self, file);
    }

    fn visit_item_fn(&mut self, function: &'tree syn::ItemFn) {
        if !skipped(&function.attrs) {
            visit::visit_item_fn(self, function);
        }
    }

    fn visit_item_mod(&mut self, module: &'tree syn::ItemMod) {
        if !skipped(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_item_impl(&mut self, implementation: &'tree syn::ItemImpl) {
        if skipped(&implementation.attrs) {
            return;
        }

        for pair in implementation.items.windows(2) {
            if matches!(&pair[0], ImplItem::Fn(_))
                && matches!(&pair[1], ImplItem::Fn(_))
            {
                self.gap(pair[0].span(), pair[1].span(), true);
            }
        }

        visit::visit_item_impl(self, implementation);
    }

    fn visit_impl_item_fn(&mut self, method: &'tree syn::ImplItemFn) {
        if !skipped(&method.attrs) {
            visit::visit_impl_item_fn(self, method);
        }
    }

    fn visit_item_trait(&mut self, item: &'tree syn::ItemTrait) {
        if skipped(&item.attrs) {
            return;
        }

        for pair in item.items.windows(2) {
            if matches!(&pair[0], TraitItem::Fn(_))
                && matches!(&pair[1], TraitItem::Fn(_))
            {
                self.gap(pair[0].span(), pair[1].span(), true);
            }
        }

        visit::visit_item_trait(self, item);
    }

    fn visit_block(&mut self, block: &'tree syn::Block) {
        if let (Some(first), Some(last)) =
            (block.stmts.first(), block.stmts.last())
        {
            self.gap(block.brace_token.span.open(), first.span(), false);
            self.gap(last.span(), block.brace_token.span.close(), false);
        }

        for pair in block.stmts.windows(2) {
            if separate(&pair[0], true) || separate(&pair[1], false) {
                self.gap(pair[0].span(), pair[1].span(), true);
            }
        }

        visit::visit_block(self, block);
    }

    fn visit_expr_match(&mut self, expression: &'tree syn::ExprMatch) {
        for pair in expression.arms.windows(2) {
            self.gap(pair[0].span(), pair[1].span(), true);
        }

        visit::visit_expr_match(self, expression);
    }

    fn visit_expr(&mut self, value: &'tree Expr) {
        match value {
            Expr::Call(call) => self.arguments(&call.args),

            Expr::MethodCall(call) => {
                self.arguments(&call.args);
                self.chain(value);
            }

            _ => {}
        }

        visit::visit_expr(self, value);
    }
}
