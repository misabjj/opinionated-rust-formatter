use super::{Layout, chains, fields::MacroArgument, line_break};

use syn::{
    Expr, Token, punctuated::Punctuated, spanned::Spanned, token::Paren,
};

pub(super) struct CallArguments<'tree> {
    pub(super) parens: Paren,
    pub(super) values: &'tree Punctuated<Expr, Token![,]>,
}

impl<'tree> CallArguments<'tree> {
    pub(super) fn from_expr(expression: &'tree Expr) -> Option<Self> {
        let (parens, values) = match expression {
            Expr::Call(call) => (call.paren_token, &call.args),

            Expr::MethodCall(call) => (call.paren_token, &call.args),

            _ => return None,
        };

        Some(Self {
            parens,
            values,
        })
    }

    pub(super) fn single(&self) -> Option<&'tree Expr> {
        self.values.first().filter(|_| self.values.len() == 1)
    }
}

impl Layout<'_> {
    pub(super) fn arguments(&mut self, call: &CallArguments<'_>) {
        match call.single() {
            Some(Expr::Tuple(tuple)) => self.tuple_argument(call.parens, tuple),

            Some(Expr::Macro(argument)) => {
                if let Some(container) =
                    MacroArgument::expanded(&argument.mac, self.width)
                {
                    let indent = self.wrap_single_argument(call);

                    match container {
                        MacroArgument::Json(object) => {
                            self.json_entries(&object, indent)
                        }

                        MacroArgument::Record(fields) => {
                            self.macro_fields(fields, indent)
                        }
                    }
                }
            }

            _ => {}
        }

        for (pair, next) in call.values.pairs().zip(call.values.iter().skip(1))
        {
            if let Some(comma) = pair.punct() {
                self.inline_space(comma.span(), next.span());
                self.gap(comma.span(), next.span(), false);
            }
        }
    }

    fn wrap_single_argument(&mut self, call: &CallArguments<'_>) -> usize {
        let parens = call.parens.span;
        let base = self.expression_indent(parens.open());
        let indent = base + self.indent;
        let arguments = call.values.span();
        self.whitespace(parens.open(), arguments, &line_break(indent));
        self.whitespace(arguments, parens.close(), &line_break(base));

        // rustfmt may add a trailing comma only on the first pass.
        if let Some(comma) = call
            .values
            .pairs()
            .next()
            .and_then(|pair| pair.punct().copied())
        {
            let range = comma.span().byte_range();
            self.edits.insert(range.start, (range.end, String::new()));
        }

        indent
    }

    // Children may introduce line breaks, so inspect chains after visiting them.
    pub(super) fn chain_argument(&mut self, call: &CallArguments<'_>) {
        if let Some(argument) = call.single()
            && self.is_multiline(argument.span())
            && chains::has_multiple_methods(argument)
        {
            self.indent_inline_expression(
                call.parens.span.open(),
                argument.span(),
            );

            self.wrap_single_argument(call);
        }
    }
}
