use super::{Layout, skipped};
use syn::{Expr, ExprTuple, spanned::Spanned, token::Paren};

impl Layout<'_> {
    pub(super) fn tuple_argument(&mut self, call: Paren, tuple: &ExprTuple) {
        let outer = call.span;
        let inner = tuple.paren_token.span;

        if tuple.elems.len() < 2 || skipped(&tuple.attrs) {
            return;
        }

        if inner.open().start().line == inner.close().end().line
            && inner.close().end().column < self.width
        {
            return;
        }

        let base = self.line_indent(outer.open());
        let indent = base + self.indent;
        let element_break = format!("\n{}", " ".repeat(indent));
        self.whitespace(outer.open(), inner.open(), "");

        let mut previous = inner.open();

        for pair in tuple.elems.pairs() {
            let element = pair.value();
            self.whitespace(previous, element.span(), &element_break);
            self.compact_tuple_call(element, indent);

            previous = pair
                .punct()
                .map_or_else(|| element.span(), |comma| comma.span());
        }

        let closing = format!("\n{}", " ".repeat(base));

        if tuple.elems.trailing_punct() {
            self.whitespace(previous, inner.close(), &closing);
        } else {
            let start = previous.byte_range().end;
            let end = inner.close().byte_range().start;

            if self.source[start..end].trim().is_empty() {
                self.edits.insert(start, (end, format!(",{closing}")));
            } else {
                self.edits.insert(start, (start, ",".to_owned()));
            }
        }

        // Only remove an outer trailing comma, never an intervening comment.
        let start = inner.close().byte_range().end;
        let end = outer.close().byte_range().start;

        if start < end && matches!(self.source[start..end].trim(), "" | ",") {
            self.edits.insert(start, (end, String::new()));
        }
    }

    fn compact_tuple_call(&mut self, element: &Expr, indent: usize) {
        let (parens, args) = match element {
            Expr::MethodCall(call) => (call.paren_token.span, &call.args),

            Expr::Call(call) => (call.paren_token.span, &call.args),

            _ => return,
        };

        if args.len() != 1
            || args.trailing_punct()
            || parens.open().start().line == parens.close().end().line
        {
            return;
        }

        let prefix = &self.source
            [element.span().byte_range().start..parens.open().byte_range().end];

        let last_line =
            prefix
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .trim_start();

        let argument = &self.source[args.span().byte_range()];

        if !argument.contains('\n')
            && indent + last_line.chars().count() + argument.chars().count() + 2
                <= self.width
        {
            self.whitespace(parens.open(), args.span(), "");
            self.whitespace(args.span(), parens.close(), "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::apply_with_width;

    #[test]
    fn wraps_a_single_tuple_at_the_configured_width() {
        let input = "fn send() {\n  dispatch((first_entry, second_entry, third_entry));\n}\n";
        let expected = "fn send() {\n  dispatch((\n    first_entry,\n    second_entry,\n    third_entry,\n  ));\n}\n";
        assert_eq!(apply_with_width(input, 2, 80).unwrap(), input);
        assert_eq!(apply_with_width(input, 2, 32).unwrap(), expected);
        assert_eq!(apply_with_width(expected, 2, 32).unwrap(), expected);
    }

    #[test]
    fn keeps_comments_and_nested_separators_in_place() {
        let input = r#"fn send() {
    dispatch(
        (first, // keep this note
        combine(left, right), "a,b"
        ),
    );
}"#;

        let expected = r#"fn send() {
    dispatch((
        first, // keep this note
        combine(left, right),
        "a,b",
    ));
}"#;

        assert_eq!(apply_with_width(input, 4, 80).unwrap(), expected);
        assert_eq!(apply_with_width(expected, 4, 80).unwrap(), expected);
    }
}
