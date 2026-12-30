use super::Layout;
use syn::{Expr, spanned::Spanned};

pub(super) fn macro_matches(
    input: syn::parse::ParseStream<'_>,
) -> syn::Result<Vec<syn::ExprMatch>> {
    let mut expressions = Vec::new();

    while !input.is_empty() {
        // The surrounding macro syntax need not be a valid Rust expression.
        if input.peek(syn::Token![match])
            && let Ok(expression) = input.fork().parse::<syn::ExprMatch>()
        {
            expressions.push(expression);
        }

        input.parse::<proc_macro2::TokenTree>()?;
    }

    Ok(expressions)
}

pub(super) fn matches_pattern(
    input: syn::parse::ParseStream<'_>,
) -> syn::Result<syn::Pat> {
    input.parse::<Expr>()?;
    input.parse::<syn::Token![,]>()?;
    let pattern = syn::Pat::parse_multi_with_leading_vert(input)?;
    input.parse::<proc_macro2::TokenStream>()?;

    Ok(pattern)
}

impl Layout<'_> {
    pub(super) fn conditional(&mut self, branch: &syn::ExprIf) {
        let condition = branch.cond.span();
        let braces = branch.then_branch.brace_token.span;
        let keyword = branch.if_token.span;
        let (body, closing) = self.indented_breaks(keyword);
        self.inline_space(keyword, condition);

        let mut multiline = keyword.start().line != condition.end().line;

        if multiline
            && let Expr::Binary(binary) = &*branch.cond
            && matches!(&*binary.left, Expr::Path(_) | Expr::Field(_))
            && matches!(&*binary.right, Expr::Lit(_) | Expr::Path(_))
            && binary.left.span().start().line == keyword.start().line
            && binary.left.span().end().line == keyword.start().line
            && self.fits_inline(binary)
        {
            self.whitespace(binary.left.span(), binary.op.span(), " ");
            self.whitespace(binary.op.span(), binary.right.span(), " ");
            multiline = false;
        }

        self.whitespace(
            condition,
            braces.open(),
            if multiline {
                &closing
            } else {
                " "
            },
        );

        self.branch_body(&branch.then_branch, &body, &closing);

        if let Some((otherwise, alternative)) = &branch.else_branch {
            self.whitespace(braces.close(), otherwise.span, " ");
            self.whitespace(otherwise.span, alternative.span(), " ");

            if let Expr::Block(block) = &**alternative {
                self.branch_body(&block.block, &body, &closing);
            }
        }
    }

    fn fits_inline(&self, binary: &syn::ExprBinary) -> bool {
        let left = binary.left.span();
        let operator = binary.op.span();
        let right = binary.right.span();

        let gap = |start: usize, end: usize| {
            self.source[start..end].trim().is_empty()
        };

        right.start().line == right.end().line
            && gap(left.byte_range().end, operator.byte_range().start)
            && gap(operator.byte_range().end, right.byte_range().start)
            && left.end().column
                + operator.byte_range().len()
                + (right.end().column - right.start().column)
                + 4
                <= self.width
    }

    fn branch_body(&mut self, block: &syn::Block, body: &str, closing: &str) {
        let braces = block.brace_token.span;

        if let (Some(first), Some(last)) =
            (block.stmts.first(), block.stmts.last())
        {
            self.whitespace(braces.open(), first.span(), body);
            self.whitespace(last.span(), braces.close(), closing);
        }
    }

    pub(super) fn align_guard(&mut self, arm: &syn::Arm) {
        let (Some((keyword, guard)), Expr::Block(block)) =
            (&arm.guard, &*arm.body)
        else {
            return;
        };

        let pattern = arm.pat.span();
        let condition = guard.span();
        let keyword = keyword.span;
        let separate_line = pattern.end().line != keyword.start().line;

        if !separate_line && !self.is_multiline(condition) {
            return;
        }

        let arrow = arm.fat_arrow_token.span();
        let base = self.line_indent(pattern);
        let arrow_break = format!("\n{}", " ".repeat(base));
        self.whitespace(condition, arrow, &arrow_break);
        self.whitespace(arrow, block.block.brace_token.span.open(), " ");

        if !separate_line {
            return;
        }

        let start = keyword.byte_range().start;
        let end = condition.byte_range().end;
        let header = &self.source[start..end];

        let first_break = self
            .edits
            .range(start..end)
            .find(|(_, (_, text))| text.contains('\n'))
            .map_or(end, |(&position, _)| position);

        let first_line = self.source[start..first_break]
            .lines()
            .next()
            .unwrap_or_default();

        if pattern.end().column + 1 + first_line.chars().count() > self.width
            || !self.source[pattern.byte_range().end..start]
                .trim()
                .is_empty()
        {
            return;
        }

        self.whitespace(pattern, keyword, " ");
        let remove = self.line_indent(keyword).saturating_sub(base);

        if remove > 0
            && let Ok(tokens) = header.parse()
        {
            // Chain wrapping can add line breaks before the guard moves up.
            let padding = " ".repeat(remove);

            for (_, (_, text)) in self.edits.range_mut(start..end) {
                if text.contains('\n') && text.ends_with(&padding) {
                    text.truncate(text.len() - remove);
                }
            }

            self.shift_tokens(tokens, start, -(remove as isize));
        }
    }

    pub(super) fn match_arms(&mut self, expression: &syn::ExprMatch) {
        let braces = expression.brace_token.span;
        // An enclosing arm or JSON field can move this match to a new line.
        let keyword = expression.match_token.span;
        let start = keyword.byte_range().start;
        let line_start = self.source[..start]
            .rfind('\n')
            .map_or(0, |index| index + 1);

        let base = self
            .edits
            .range(..start)
            .rev()
            .take_while(|(_, (end, _))| *end >= line_start)
            .find_map(|(_, (_, text))| {
                text.rsplit_once('\n').map(|(_, indent)| indent.len())
            })
            .unwrap_or_else(|| self.line_indent(keyword));

        let body = format!("\n{}", " ".repeat(base + self.indent));
        let closing = format!("\n{}", " ".repeat(base));
        self.inline_space(expression.expr.span(), braces.open());
        let mut previous = braces.open();

        for (index, arm) in expression.arms.iter().enumerate() {
            let arrow = arm.fat_arrow_token.span();
            let pattern_end = arm
                .guard
                .as_ref()
                .map_or_else(|| arm.pat.span(), |(_, guard)| guard.span());

            if index == 0 {
                self.whitespace(previous, arm.span(), &body);
            } else {
                self.whitespace(previous, arm.span(), &format!("\n{body}"));
                self.gap(previous, arm.span(), true);
            }

            self.inline_space(pattern_end, arrow);
            self.inline_space(arrow, arm.body.span());
            previous = arm.span();
        }

        if !expression.arms.is_empty() {
            self.whitespace(previous, braces.close(), &closing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::apply;

    #[test]
    fn formats_control_flow_when_rustfmt_skips_a_closure() {
        let input = r#"fn choose() {
    if kind=="book"{
        let mode = match format.as_deref(){Some("epub")=>Mode::Reader,Some("pdf")=>Mode::Print,_=>Mode::Other};
    }else if matches!(kind, "photo"|"drawing"){
        let size = if kind
            =="photo"
        {"large"}else{"small"};
    }
}"#;

        let expected = r#"fn choose() {
    if kind == "book" {
        let mode = match format.as_deref() {
            Some("epub") => Mode::Reader,

            Some("pdf") => Mode::Print,

            _ => Mode::Other
        };
    } else if matches!(kind, "photo" | "drawing") {
        let size = if kind == "photo" {
            "large"
        } else {
            "small"
        };
    }
}"#;

        assert_eq!(apply(input, 4).unwrap(), expected);
        assert_eq!(apply(expected, 4).unwrap(), expected);
    }

    #[test]
    fn keeps_long_conditions_and_comments_intact() {
        let source = r#"fn inspect() {
    if selected_format
        == preferred_format
    {
        render();
    }

    if active // keep this note
        == true
    {
        refresh();
    }
}
"#;

        assert_eq!(
            super::super::apply_with_width(source, 4, 32).unwrap(),
            source
        );
    }
}
