use super::{Layout, json_container, line_break};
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

pub(super) fn macro_expressions(
    input: ParseStream<'_>,
) -> syn::Result<Vec<Expr>> {
    let mut expressions = Vec::new();

    while !input.is_empty() {
        let expression = if input.peek2(Token![=>])
            || (input.peek2(Token![:]) && !input.peek2(Token![::]))
        {
            let field = input.parse::<Field>()?;

            field
                .assignment
                .ok_or_else(|| input.error("expected a value"))?
                .1
        } else {
            input.parse::<Expr>()?
        };

        expressions.push(expression);

        if input.peek(Token![if]) {
            input.parse::<Token![if]>()?;
            expressions.push(input.parse()?);
        }

        if input.peek(Token![;]) {
            input.parse::<Token![;]>()?;
        } else if !input.is_empty() {
            input.parse::<Token![,]>()?;
        }
    }

    Ok(expressions)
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

pub(super) fn macro_record(invocation: &syn::Macro) -> Option<syn::ExprStruct> {
    let TokenTree::Group(body) =
        invocation.tokens
            .clone()
            .into_iter()
            .last()?
    else {
        return None;
    };

    if body.delimiter() != proc_macro2::Delimiter::Brace {
        return None;
    }

    invocation.parse_body().ok()
}

impl Layout<'_> {
    pub(super) fn record_fields(&mut self, record: &syn::ExprStruct) {
        self.inline_space(record.path.span(), record.brace_token.span.open());

        for field in &record.fields {
            if let Some(colon) = field.colon_token {
                self.named_field(
                    field.member.span(),
                    colon.span,
                    field.expr.span(),
                );

                self.wrap_field_chain(field);
            }
        }
    }

    pub(super) fn expand_created_record(&mut self, anchor: Span, value: &Expr) {
        let value = match value {
            Expr::Try(attempt) => &*attempt.expr,

            other => other,
        };

        let Expr::Await(wait) = value else {
            return;
        };

        let Expr::Macro(invocation) = &*wait.base else {
            return;
        };

        let invocation = &invocation.mac;

        if !invocation
            .path
            .segments
            .last()
            .is_some_and(|name| name.ident == "create")
        {
            return;
        }

        let Some(record) = macro_record(invocation) else {
            return;
        };

        let Some(defaults) = record.dot2_token else {
            return;
        };

        if record.rest.is_some() || record.fields.is_empty() {
            return;
        }

        let (field_break, closing_break) = self.indented_breaks(anchor);

        let braces = record.brace_token.span;
        let delimiter = invocation.delimiter.span();
        self.whitespace(delimiter.open(), record.path.span(), "");
        self.whitespace(record.path.span(), braces.open(), " ");
        let mut previous = braces.open();

        for pair in record.fields.pairs() {
            let field = pair.value();
            self.whitespace(previous, field.span(), &field_break);

            if let Some(colon) = field.colon_token {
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
        self.record_fields(&record);
        self.wrapped_objects
            .insert(delimiter.open().byte_range().start);
    }

    pub(super) fn braced_macro(
        &mut self,
        bang: Span,
        braces: DelimSpan,
        tokens: TokenStream,
    ) {
        self.inline_space(bang, braces.open());

        if !self
            .wrapped_objects
            .contains(&braces.open().byte_range().start)
            && let Some(fields) = Fields::parse(braces, tokens)
        {
            self.macro_fields(fields, self.line_indent(bang));
        }
    }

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
        let field_break = line_break(indent);
        let mut previous = braces.open();

        for pair in fields.entries.pairs() {
            let field = pair.value();

            if expanded {
                self.needs_reformat |=
                    previous.end().line == field.key.start().line;
                self.whitespace(previous, field.key, &field_break);
            }

            previous = field.key;

            if let Some((separator, value)) = &field.assignment {
                match separator {
                    Separator::Arrow(arrow) => {
                        self.whitespace(field.key, *arrow, " ");
                        self.inline_space(*arrow, value.span());
                    }

                    Separator::Colon(colon) => {
                        self.named_field(field.key, *colon, value.span())
                    }
                }

                if let Expr::Macro(nested) = value
                    && let Some(object) = json_container(&nested.mac)
                {
                    self.json_entries(&object, indent);
                } else if expanded
                    && matches!(value, Expr::Macro(_))
                    && value.span().start().line != value.span().end().line
                    && self.line_indent(field.key) + self.indent == indent
                {
                    self.indent_range(value.span().byte_range());
                }

                previous = value.span();
            }

            if let Some(comma) = pair.punct() {
                previous = comma.span();
            }
        }

        if expanded {
            self.whitespace(previous, braces.close(), &line_break(base));
        }
    }
}
