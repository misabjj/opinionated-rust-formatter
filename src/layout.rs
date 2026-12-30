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

fn awaited_create(
    value: &Expr,
) -> Option<(
    &syn::ExprAwait,
    &syn::Macro,
    syn::ExprStruct,
    syn::token::DotDot,
)> {
    let value = match value {
        Expr::Try(attempt) => &*attempt.expr,

        other => other,
    };

    let Expr::Await(wait) = value else {
        return None;
    };

    let Expr::Macro(invocation) = &*wait.base else {
        return None;
    };

    let name = invocation.mac.path.segments.last()?;

    if name.ident != "create" {
        return None;
    }

    let record = invocation.mac.parse_body::<syn::ExprStruct>().ok()?;
    let defaults = record.dot2_token?;

    if record.rest.is_some() || record.fields.is_empty() {
        return None;
    }

    Some((wait, &invocation.mac, record, defaults))
}

fn separate(statement: &Stmt, after: bool) -> bool {
    let Some(value) = expression(statement) else {
        return false;
    };

    if after
        && let Stmt::Local(binding) = statement
        && (binding.let_token.span.start().line
            < binding.semi_token.span.end().line
            || awaited_create(value).is_some())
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
    fn whitespace(&mut self, left: Span, right: Span, replacement: &str) {
        let start = left.byte_range().end;
        let end = right.byte_range().start;

        if self
            .source
            .get(start..end)
            .is_some_and(|text| text != replacement && text.trim().is_empty())
        {
            self.edits.insert(start, (end, replacement.to_owned()));
        }
    }

    fn format_binding(&mut self, binding: &syn::Local) {
        let Some(init) = &binding.init else { return };
        let pattern = binding.pat.span();
        let equals = init.eq_token.span;
        let value = init.expr.span();

        if pattern.end().line == equals.start().line {
            self.whitespace(pattern, equals, " ");
        }

        if equals.end().line == value.start().line {
            self.whitespace(equals, value, " ");
        }

        let Some((wait, invocation, record, defaults)) =
            awaited_create(&init.expr)
        else {
            return;
        };

        let start = binding.let_token.span.byte_range().start;

        let line = self.source[..start]
            .rsplit('\n')
            .next()
            .unwrap_or_default();

        let base = line.len() - line.trim_start().len();
        let field_break = format!("\n{}", " ".repeat(base + self.indent));
        let closing_break = format!("\n{}", " ".repeat(base));
        let braces = record.brace_token.span;
        let delimiter = invocation.delimiter.span();
        self.whitespace(delimiter.open(), record.path.span(), "");
        self.whitespace(record.path.span(), braces.open(), " ");
        let mut previous = braces.open();

        for pair in record.fields.pairs() {
            let field = pair.value();
            self.whitespace(previous, field.span(), &field_break);

            if let Some(colon) = field.colon_token {
                self.whitespace(field.member.span(), colon.span, "");
                self.whitespace(colon.span, field.expr.span(), " ");
            }

            if let Some(comma) = pair.punct() {
                self.whitespace(field.span(), comma.span(), "");
                previous = comma.span();
            }
        }

        self.whitespace(previous, defaults.span(), &field_break);
        self.whitespace(defaults.span(), braces.close(), &closing_break);
        self.whitespace(braces.close(), delimiter.close(), "");
        self.whitespace(delimiter.close(), wait.dot_token.span, "");
    }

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
    fn visit_local(&mut self, binding: &'tree syn::Local) {
        if !skipped(&binding.attrs) {
            self.format_binding(binding);
            visit::visit_local(self, binding);
        }
    }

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

#[cfg(test)]
mod tests {
    use super::apply;

    #[test]
    fn spaces_bindings_in_compact_closures() {
        let input = r#"async fn store() {
    let result=db::transaction(async |transaction| {
        let created=row.created_at.or_abort(500)?;
        let mut files   =Vec::new();
        let (first, last): Pair=  split();
    }).await?;
}"#;

        let expected = r#"async fn store() {
    let result = db::transaction(async |transaction| {
        let created = row.created_at.or_abort(500)?;
        let mut files = Vec::new();
        let (first, last): Pair = split();
    }).await?;
}"#;

        assert_eq!(apply(input, 4).unwrap(), expected);
        assert_eq!(apply(expected, 4).unwrap(), expected);
    }

    #[test]
    fn keeps_initializer_breaks_and_comments() {
        let source = r#"fn run() {
    let created =
        row.created_at.or_abort(500)?;

    let value /* note */ = /* keep */ read();
    let pending: String;
}"#;

        assert_eq!(apply(source, 4).unwrap(), source);
    }

    #[test]
    fn expands_create_when_rustfmt_leaves_a_closure_compact() {
        let input = r#"async fn store() {
    let row=create!(Record{id:read(first, second),name, ..}).await?;
    save(row);
}"#;

        let expected = r#"async fn store() {
    let row = create!(Record {
        id: read(first, second),
        name,
        ..
    }).await?;

    save(row);
}"#;

        assert_eq!(apply(input, 4).unwrap(), expected);
        assert_eq!(apply(expected, 4).unwrap(), expected);
    }
}
