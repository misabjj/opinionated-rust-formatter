use super::{Layout, line_break, skipped};
use syn::{Expr, ExprMethodCall, spanned::Spanned};

// A try or await suffix belongs to its receiver, but is not a method call.
pub(super) fn peel_suffixes(mut value: &Expr) -> (&Expr, bool) {
    let mut fallible_await = false;

    loop {
        match value {
            Expr::Try(attempt) => {
                fallible_await |= matches!(*attempt.expr, Expr::Await(_));
                value = &attempt.expr;
            }

            Expr::Await(wait) => value = &wait.base,

            _ => return (value, fallible_await),
        }
    }
}

fn methods(mut value: &Expr) -> impl Iterator<Item = &ExprMethodCall> {
    std::iter::from_fn(move || {
        let Expr::MethodCall(call) = peel_suffixes(value).0 else {
            return None;
        };

        value = &call.receiver;

        Some(call)
    })
}

pub(super) fn has_multiple_methods(value: &Expr) -> bool {
    methods(value).nth(1).is_some()
}

pub(super) fn wraps_by_default(value: &Expr) -> bool {
    let mut calls = methods(value);

    let (Some(last), Some(previous)) = (calls.next(), calls.next()) else {
        return false;
    };

    calls.next().is_some()
        || [last, previous]
            .iter()
            .any(|call| {
                let parens = call.paren_token.span;

                parens.open().start().line != parens.close().end().line
            })
}

pub(super) fn starts_new_group(value: &Expr) -> bool {
    if has_multiple_methods(value) {
        return methods(value).any(|call| {
            call.dot_token.span.start().line > call.receiver.span().end().line
        });
    }

    methods(value).any(|call| {
        call.args
            .iter()
            .any(|argument| {
                matches!(argument, Expr::Closure(_))
                    && argument.span().start().line
                        != argument.span().end().line
            })
    })
}

impl Layout<'_> {
    pub(super) fn wrap_field_chain(&mut self, field: &syn::FieldValue) {
        if !skipped(&field.attrs) && has_multiple_methods(&field.expr) {
            self.wrap_methods(&field.expr);
        }
    }

    pub(super) fn wrap_fallible_chain(&mut self, value: &Expr) {
        if matches!(value, Expr::Try(_)) && has_multiple_methods(value) {
            self.wrap_methods(value);
        }
    }

    pub(super) fn chain(&mut self, value: &Expr, call: &ExprMethodCall) {
        let dot = call.dot_token.span.byte_range().start;

        if !self.chains.contains(&dot) && wraps_by_default(value) {
            self.wrap_methods(value);
        }
    }

    fn wrap_methods(&mut self, value: &Expr) {
        let base = self.expression_indent(value.span());
        let method_break = line_break(base + self.indent);

        for method in methods(value) {
            let end = method.dot_token.span.byte_range().start;
            self.chains.insert(end);
            let prefix = &self.source[..end];
            let start = prefix.trim_end().len();

            if prefix[start..].contains('\n') {
                continue;
            }

            self.edits.insert(start, (end, method_break.clone()));

            let parens = method.paren_token.span;
            let arguments = parens.open().byte_range().start
                ..parens.close().byte_range().end;

            if parens.open().start().line != parens.close().end().line {
                self.indent_range(arguments);
            }
        }
    }

    pub(super) fn align_await(&mut self, wait: &syn::ExprAwait) {
        let Expr::MethodCall(method) = &*wait.base else {
            return;
        };

        let receiver = method.receiver.span();
        let dot = method.dot_token.span;
        let gap = receiver.byte_range().end..=dot.byte_range().start;

        if receiver.end().line != dot.start().line
            || self
                .edits
                .range(gap)
                .any(|(_, (_, text))| text.contains('\n'))
        {
            let indent = self.expression_indent(method.method.span());
            self.whitespace(
                wait.base.span(),
                wait.dot_token.span,
                &line_break(indent),
            );
        }
    }
}
