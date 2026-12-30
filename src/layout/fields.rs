use super::{Layout, json_container};
use proc_macro2::{Span, TokenStream, TokenTree, extra::DelimSpan};

use syn::{
    Expr, Token,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    spanned::Spanned,
};

enum Separator {
    Colon(Span),
    Arrow(Span),
}

struct Field {
    key: Span,
    assignment: Option<(Separator, Expr)>,
}

impl Parse for Field {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let key = input.parse::<TokenTree>()?;

        if !matches!(key, TokenTree::Ident(_) | TokenTree::Literal(_)) {
            return Err(input.error("expected a field name"));
        }

        let separator = if input.peek(Token![=>]) {
            Some(Separator::Arrow(input.parse::<Token![=>]>()?.span()))
        } else if input.peek(Token![:]) && !input.peek(Token![::]) {
            Some(Separator::Colon(input.parse::<Token![:]>()?.span()))
        } else {
            None
        };

        let assignment = match separator {
            Some(separator) => Some((separator, input.parse()?)),

            None => None,
        };

        Ok(Self {
            key: key.span(),
            assignment,
        })
    }
}

pub(super) struct Fields {
    braces: DelimSpan,
    entries: Punctuated<Field, Token![,]>,
}

impl Fields {
    pub(super) fn parse(
        braces: DelimSpan,
        tokens: TokenStream,
    ) -> Option<Self> {
        use syn::parse::Parser;

        let entries = Punctuated::<Field, Token![,]>::parse_terminated
            .parse2(tokens)
            .ok()?;

        entries
            .iter()
            .any(|entry| entry.assignment.is_some())
            .then_some(Self {
                braces,
                entries,
            })
    }

    pub(super) fn from_macro(invocation: &syn::Macro) -> Option<Self> {
        let syn::MacroDelimiter::Brace(braces) = &invocation.delimiter else {
            return None;
        };

        Self::parse(braces.span, invocation.tokens.clone())
    }

    pub(super) fn multiline(&self, width: usize) -> bool {
        self.braces.open().start().line != self.braces.close().end().line
            || self.braces.close().end().column > width
            || self.entries
                .iter()
                .any(|entry| {
                    matches!(
                        &entry.assignment,
                        Some(
                            (_, Expr::Macro(value))
                        ) if json_container(
                            &value.mac
                        ).is_some()
                    )
                })
    }
}

pub(super) enum MacroArgument {
    Json(proc_macro2::Group),
    Record(Fields),
}

impl MacroArgument {
    pub(super) fn expanded(
        invocation: &syn::Macro,
        width: usize,
    ) -> Option<Self> {
        if let Some(object) = json_container(invocation) {
            return Some(Self::Json(object));
        }

        let fields = Fields::from_macro(invocation)?;

        let record = fields.entries
            .iter()
            .any(|entry| {
                matches!(entry.assignment, Some((Separator::Colon(_), _)))
            });

        (record && fields.multiline(width)).then_some(Self::Record(fields))
    }
}

impl Layout<'_> {
    pub(super) fn macro_fields(&mut self, fields: Fields, base: usize) {
        let braces = fields.braces;

        if !self
            .wrapped_objects
            .insert(braces.open().byte_range().start)
        {
            return;
        }

        let expanded = fields.multiline(self.width);
        let indent = base + self.indent;
        let field_break = format!("\n{}", " ".repeat(indent));
        let mut previous = braces.open();

        for pair in fields.entries.pairs() {
            let field = pair.value();

            if expanded {
                self.expanded_fields |=
                    previous.end().line == field.key.start().line;
                self.whitespace(previous, field.key, &field_break);
            }

            previous = field.key;

            if let Some((separator, value)) = &field.assignment {
                let (separator, before) = match separator {
                    Separator::Arrow(span) => (*span, " "),

                    Separator::Colon(span) => (*span, ""),
                };

                self.whitespace(field.key, separator, before);
                self.inline_space(separator, value.span());

                if let Expr::Macro(nested) = value
                    && let Some(object) = json_container(&nested.mac)
                {
                    self.json_entries(&object, indent);
                } else if expanded
                    && matches!(value, Expr::Macro(_))
                    && value.span().start().line != value.span().end().line
                    && self.line_indent(field.key) + self.indent == indent
                {
                    let range = value.span().byte_range();

                    if let Ok(tokens) =
                        self.source[range.clone()].parse::<TokenStream>()
                    {
                        self.indent_tokens(tokens, range.start);
                    }
                }

                previous = value.span();
            }

            if let Some(comma) = pair.punct() {
                previous = comma.span();
            }
        }

        if expanded {
            self.whitespace(
                previous,
                braces.close(),
                &format!("\n{}", " ".repeat(base)),
            );
        }
    }
}
