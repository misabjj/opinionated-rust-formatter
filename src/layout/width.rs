use super::{Layout, skipped};
use anyhow::{Context, Result};
use proc_macro2::{Span, TokenStream, TokenTree};

use syn::{
    Expr,
    spanned::Spanned,
    visit::{self, Visit},
};

// Recompute columns after each outer break before wrapping nested arguments.
pub fn wrap(source: &mut String, width: usize, indent: usize) -> Result<bool> {
    let mut changed = false;

    loop {
        let file = syn::parse_file(source)
            .context("formatted output failed syntax check")?;

        let lines: Vec<_> = source
            .lines()
            .map(|line| line.chars().count() > width)
            .collect();

        if skipped(&file.attrs)
            || (!lines.contains(&true) && !source.contains("json!"))
        {
            return Ok(changed);
        }

        let mut wrapper = Wrapper {
            layout: Layout::new(source, indent, width),
            lines,
        };

        wrapper.visit_file(&file);

        if wrapper.layout.edits.is_empty() {
            return Ok(changed);
        }

        *source = wrapper.layout.render();
        changed = true;
    }
}

struct Wrapper<'source> {
    layout: Layout<'source>,
    lines: Vec<bool>,
}

impl Wrapper<'_> {
    fn long(&self, span: Span) -> bool {
        self.lines
            .get(span.start().line - 1)
            .copied()
            .unwrap_or(false)
    }

    fn split(&mut self, left: Span, right: Span, indent: usize) {
        if self.long(right) && left.end().line == right.start().line {
            self.layout.whitespace(
                left,
                right,
                &format!("\n{}", " ".repeat(indent)),
            );
        }
    }

    fn group(
        &mut self,
        open: Span,
        close: Span,
        tokens: TokenStream,
        align: bool,
    ) {
        let mut previous = open;
        let mut starts_argument = true;
        let base = self.layout.line_indent(open);
        let mut nested = Vec::new();
        let before = self.layout.edits.len();

        for token in tokens {
            if starts_argument {
                if (align || self.layout.edits.len() > before)
                    && previous.end().line != token.span().start().line
                {
                    let breaks = if previous.end().line + 1
                        < token.span().start().line
                    {
                        "\n\n"
                    } else {
                        "\n"
                    };

                    let indent = " ".repeat(base + self.layout.indent);
                    self.layout.whitespace(
                        previous,
                        token.span(),
                        &format!("{breaks}{indent}"),
                    );
                } else {
                    self.split(
                        previous,
                        token.span(),
                        base + self.layout.indent,
                    );
                }
            }

            previous = token.span();

            starts_argument = matches!(
                &token,
                TokenTree::Punct(mark) if mark.as_char() == ','
            );

            if let TokenTree::Group(group) = token {
                nested.push(group);
            }
        }

        if previous.byte_range() != open.byte_range() {
            if align && previous.end().line != close.start().line {
                self.layout.whitespace(
                    previous,
                    close,
                    &format!("\n{}", " ".repeat(base)),
                );
            } else {
                self.split(previous, close, base);
            }
        }

        if before == self.layout.edits.len() {
            for group in nested {
                // Keep a single argument intact when only the chain after it overflows.
                if align
                    && group.delimiter() == proc_macro2::Delimiter::Parenthesis
                    && group.span_open().start().line
                        == group.span_close().end().line
                    && group.span_close().end().column <= self.layout.width
                    && group
                        .stream()
                        .into_iter()
                        .count() == 1
                {
                    continue;
                }

                self.group(
                    group.span_open(),
                    group.span_close(),
                    group.stream(),
                    align,
                );
            }
        }
    }

    fn arguments(
        &mut self,
        parens: syn::token::Paren,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
    ) {
        if args.is_empty()
            || !self.lines[parens.span.open().start().line - 1
                ..parens.span.close().end().line]
                .contains(&true)
        {
            return;
        }

        let mut previous = parens.span.open();
        let base = self.layout.line_indent(previous);

        for pair in args.pairs() {
            self.split(
                previous,
                pair.value().span(),
                base + self.layout.indent,
            );

            previous = pair
                .punct()
                .map_or_else(|| pair.value().span(), |comma| comma.span());
        }

        self.split(previous, parens.span.close(), base);
    }
}

impl<'tree> Visit<'tree> for Wrapper<'_> {
    fn visit_item_fn(&mut self, function: &'tree syn::ItemFn) {
        if !skipped(&function.attrs) {
            visit::visit_item_fn(self, function);
        }
    }

    fn visit_impl_item_fn(&mut self, function: &'tree syn::ImplItemFn) {
        if !skipped(&function.attrs) {
            visit::visit_impl_item_fn(self, function);
        }
    }

    fn visit_item_mod(&mut self, module: &'tree syn::ItemMod) {
        if !skipped(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_item_impl(&mut self, implementation: &'tree syn::ItemImpl) {
        if !skipped(&implementation.attrs) {
            visit::visit_item_impl(self, implementation);
        }
    }

    fn visit_item_trait(&mut self, item: &'tree syn::ItemTrait) {
        if !skipped(&item.attrs) {
            visit::visit_item_trait(self, item);
        }
    }

    fn visit_stmt_macro(&mut self, statement: &'tree syn::StmtMacro) {
        if !skipped(&statement.attrs) {
            visit::visit_stmt_macro(self, statement);
        }
    }

    fn visit_local(&mut self, local: &'tree syn::Local) {
        if !skipped(&local.attrs) {
            visit::visit_local(self, local);
        }
    }

    fn visit_macro(&mut self, invocation: &'tree syn::Macro) {
        if !invocation.path.is_ident("macro_rules") {
            let delimiter = invocation.delimiter.span();
            self.group(
                delimiter.open(),
                delimiter.close(),
                invocation.tokens.clone(),
                super::json_container(invocation).is_some(),
            );
        }
    }

    fn visit_expr(&mut self, expression: &'tree Expr) {
        let before = self.layout.edits.len();

        match expression {
            Expr::Call(call) => self.arguments(call.paren_token, &call.args),

            Expr::MethodCall(call) => {
                self.arguments(call.paren_token, &call.args)
            }

            Expr::Binary(binary) => {
                let base = self.layout.line_indent(binary.left.span());
                self.split(
                    binary.left.span(),
                    binary.op.span(),
                    base + self.layout.indent,
                );
            }

            _ => {}
        }

        if self.layout.edits.len() == before {
            visit::visit_expr(self, expression);
        }
    }
}
