use super::{
    CallArguments, Layout, comma_separated, line_break, skip, skipped,
};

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
            self.layout.whitespace(left, right, &line_break(indent));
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
                self.layout.whitespace(previous, close, &line_break(base));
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

    fn arguments(&mut self, call: &CallArguments<'_>) {
        let parens = call.parens;
        let args = call.values;

        if args.is_empty()
            || !self.lines[parens.span.open().start().line - 1
                ..parens.span.close().end().line]
                .contains(&true)
        {
            return;
        }

        let mut previous = parens.span.open();
        let base = self.layout.line_indent(previous);

        for (argument, end) in comma_separated(args) {
            self.split(previous, argument.span(), base + self.layout.indent);

            previous = end;
        }

        self.split(previous, parens.span.close(), base);
    }
}

impl<'tree> Visit<'tree> for Wrapper<'_> {
    skip::respect_skips!();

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

        if let Some(call) = CallArguments::from_expr(expression) {
            self.arguments(&call);
        } else if let Expr::Binary(binary) = expression {
            let base = self.layout.line_indent(binary.left.span());
            self.split(
                binary.left.span(),
                binary.op.span(),
                base + self.layout.indent,
            );
        }

        if self.layout.edits.len() == before {
            visit::visit_expr(self, expression);
        }
    }
}
