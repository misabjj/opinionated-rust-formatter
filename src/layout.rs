mod control;
mod fields;
mod imports;
mod patterns;
mod tuples;
mod width;
use anyhow::{Context, Result};
use fields::{Fields, MacroArgument};
use proc_macro2::{Delimiter, Group, Spacing, Span, TokenStream, TokenTree};
use std::collections::{BTreeMap, HashSet};

use syn::{
    Attribute, Expr, ImplItem, Item, Stmt, TraitItem,
    parse::Parser,
    spanned::Spanned,
    visit::{self, Visit},
};

pub use width::wrap;

#[cfg(test)]
fn apply(source: &str, indent: usize) -> Result<String> {
    apply_with_width(source, indent, 80)
}

#[cfg(test)]
fn apply_with_width(
    source: &str,
    indent: usize,
    width: usize,
) -> Result<String> {
    format_layout(source, source, indent, width).map(|(output, _)| output)
}

pub fn format_layout(
    original: &str,
    source: &str,
    indent: usize,
    width: usize,
) -> Result<(String, bool)> {
    let file =
        syn::parse_file(source).context("could not parse rustfmt output")?;

    let mut layout = Layout::new(source, indent, width);

    if original != source
        && original
            .lines()
            .any(|line| line.contains("use ") && line.contains('{'))
        && let Ok(input) = syn::parse_file(original)
    {
        layout.imports.visit_file(&input);
    }

    layout.visit_file(&file);

    let needs_reformat = layout.needs_reformat;

    Ok((layout.render(), needs_reformat))
}

impl Layout<'_> {
    fn new(source: &str, indent: usize, width: usize) -> Layout<'_> {
        Layout {
            source,
            indent,
            width,
            edits: BTreeMap::new(),
            imports: imports::ImportLayouts::default(),
            chains: HashSet::new(),
            wrapped_objects: HashSet::new(),
            needs_reformat: false,
        }
    }

    fn render(self) -> String {
        let source = self.source;
        let mut output = String::with_capacity(source.len());
        let mut cursor = 0;

        for (start, (end, replacement)) in self.edits {
            if start < cursor {
                continue;
            }

            output.push_str(&source[cursor..start]);
            output.push_str(&replacement);
            cursor = end;
        }

        output.push_str(&source[cursor..]);

        output
    }
}

struct Layout<'source> {
    source: &'source str,
    indent: usize,
    width: usize,
    edits: BTreeMap<usize, (usize, String)>,
    imports: imports::ImportLayouts,
    chains: HashSet<usize>,
    wrapped_objects: HashSet<usize>,
    needs_reformat: bool,
}

fn skipped(attributes: &[Attribute]) -> bool {
    attributes
        .iter()
        .any(|attribute| {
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

fn methods(mut value: &Expr) -> Vec<&syn::ExprMethodCall> {
    let mut calls = Vec::new();

    loop {
        match value {
            Expr::MethodCall(call) => {
                calls.push(call);
                value = &call.receiver;
            }

            Expr::Try(attempt) => value = &attempt.expr,

            Expr::Await(wait) => value = &wait.base,

            _ => return calls,
        }
    }
}

fn fallible_chain(value: &Expr) -> Option<Vec<&syn::ExprMethodCall>> {
    let Expr::Try(attempt) = value else {
        return None;
    };

    let calls = methods(&attempt.expr);

    (calls.len() >= 2).then_some(calls)
}

fn has_multiline_closure(call: &syn::ExprMethodCall) -> bool {
    call.args
        .iter()
        .any(|argument| {
            matches!(argument, Expr::Closure(_))
                && argument.span().start().line != argument.span().end().line
        })
}

fn split_chain(calls: &[&syn::ExprMethodCall]) -> bool {
    calls.len() >= 3
        || (calls.len() == 2
            && calls
                .iter()
                .any(|call| {
                    let parens = call.paren_token.span;

                    parens.open().start().line != parens.close().end().line
                }))
}

fn json_container(invocation: &syn::Macro) -> Option<Group> {
    if invocation.path.segments.last()?.ident != "json" {
        return None;
    }

    let mut tokens = invocation.tokens.clone().into_iter();

    let TokenTree::Group(object) = tokens.next()? else {
        return None;
    };

    (tokens.next().is_none() && expandable_json(&object)).then_some(object)
}

fn expandable_json(group: &Group) -> bool {
    if group.delimiter() == Delimiter::Bracket {
        let mut elements = group.stream().into_iter();

        while let Some(element) = elements.next() {
            let TokenTree::Group(object) = element else {
                return false;
            };

            if object.delimiter() != Delimiter::Brace
                || !(object.stream().is_empty() || expandable_json(&object))
            {
                return false;
            }

            match elements.next() {
                None => return true,

                Some(TokenTree::Punct(comma)) if comma.as_char() == ',' => {}

                _ => return false,
            }
        }

        return !group.stream().is_empty();
    }

    let mut tokens = group.stream().into_iter();

    group.delimiter() == Delimiter::Brace
        && matches!(tokens.next(), Some(TokenTree::Literal(_)))
        && matches!(
            tokens.next(),
            Some(TokenTree::Punct(colon)) if colon.as_char() == ':'
        )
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

    let record = invocation.mac
        .parse_body::<syn::ExprStruct>()
        .ok()?;

    let defaults = record.dot2_token?;

    if record.rest.is_some() || record.fields.is_empty() {
        return None;
    }

    Some((wait, &invocation.mac, record, defaults))
}

fn separate(layout: &Layout<'_>, statement: &Stmt, after: bool) -> bool {
    if let Stmt::Item(Item::Use(import)) = statement {
        return layout.is_multiline(import.tree.span());
    }

    let Some(value) = expression(statement) else {
        return matches!(statement, Stmt::Item(Item::Struct(_)));
    };

    if let Stmt::Local(binding) = statement {
        let has_else = binding
            .init
            .as_ref()
            .is_some_and(|init| init.diverge.is_some());

        if has_else {
            return true;
        }

        if after
            && (binding.let_token.span.start().line
                < binding.semi_token.span.end().line
                || patterns::expands(&binding.pat)
                || awaited_create(value).is_some())
        {
            return true;
        }
    }

    let reassignment = matches!(statement, Stmt::Expr(Expr::Assign(_), _));
    let binding = matches!(statement, Stmt::Local(_));

    if reassignment
        && statement.span().start().line != statement.span().end().line
    {
        return true;
    }

    if (reassignment || (after && binding)) && fallible_chain(value).is_some() {
        return true;
    }

    let standalone_try = matches!(statement, Stmt::Expr(Expr::Try(_), Some(_)));
    let mut inner = value;

    loop {
        inner = match inner {
            Expr::Try(attempt) if (after || standalone_try)
                && matches!(*attempt.expr, Expr::Await(_))
            => {
                return true;
            }

            Expr::Try(attempt) => &attempt.expr,

            Expr::Await(wait) => &wait.base,

            _ => break,
        };
    }

    if after
        && matches!(statement, Stmt::Expr(_, Some(_)))
        && !reassignment
        && matches!(inner, Expr::Call(_) | Expr::MethodCall(_))
        && layout.is_multiline(value.span())
    {
        return true;
    }

    match inner {
        Expr::If(_)
        | Expr::ForLoop(_)
        | Expr::Loop(_)
        | Expr::While(_)
        | Expr::Match(_)
        | Expr::Block(_)
        | Expr::Closure(_) => true,

        Expr::Macro(invocation) => {
            reassignment && json_container(&invocation.mac).is_some()
        }

        Expr::Return(_) | Expr::Continue(_) => !after,

        Expr::Array(_) => {
            (after || reassignment) && layout.is_multiline(inner.span())
        }

        Expr::Struct(literal) => {
            after && literal.span().start().line != literal.span().end().line
        }

        Expr::Call(call) => {
            call.args.iter().any(|arg| matches!(arg, Expr::Closure(_)))
        }

        Expr::MethodCall(_) => {
            let calls = methods(value);

            if split_chain(&calls) {
                return true;
            }

            if after || binding || reassignment {
                return false;
            }

            match calls.as_slice() {
                [call] => has_multiline_closure(call),

                _ => calls
                    .iter()
                    .any(|call| {
                        call.dot_token.span.start().line
                            > call.receiver.span().end().line
                    }),
            }
        }

        _ => false,
    }
}

impl Layout<'_> {
    fn is_multiline(&self, span: Span) -> bool {
        span.start().line != span.end().line
            || self
                .edits
                .range(span.byte_range())
                .any(|(_, (_, text))| text.contains('\n'))
    }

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

    fn inline_space(&mut self, left: Span, right: Span) {
        // A multiline layout may already have scheduled a line break here.
        if left.end().line == right.start().line
            && !self.edits.contains_key(&left.byte_range().end)
        {
            self.whitespace(left, right, " ");
        }
    }

    fn line_indent(&self, span: Span) -> usize {
        let start = span.byte_range().start;

        let line = self.source[..start]
            .rsplit('\n')
            .next()
            .unwrap_or_default();

        let indent = line.len() - line.trim_start().len();
        let first = start - line.len() + indent;

        let extra = self
            .edits
            .get(&first)
            .filter(|(end, text)| *end == first && !text.contains('\n'))
            .map_or(0, |(_, text)| text.len());

        indent + extra
    }

    // An enclosing chain or match arm may already have moved this expression.
    fn expression_indent(&self, anchor: Span) -> usize {
        let start = anchor.byte_range().start;
        let line_start = self.source[..start]
            .rfind('\n')
            .map_or(0, |index| index + 1);

        self.edits
            .range(line_start..start)
            .rev()
            .find_map(|(_, (_, text))| {
                text.rsplit_once('\n').map(|(_, indent)| indent.len())
            })
            .unwrap_or_else(|| self.line_indent(anchor))
    }

    fn indented_breaks(&self, anchor: Span) -> (String, String) {
        let base = self.line_indent(anchor);

        (
            format!("\n{}", " ".repeat(base + self.indent)),
            format!("\n{}", " ".repeat(base)),
        )
    }

    fn format_binding(&mut self, binding: &syn::Local) {
        let Some(init) = &binding.init else {
            return
        };

        self.inline_space(binding.pat.span(), init.eq_token.span);
        self.inline_space(init.eq_token.span, init.expr.span());

        self.wrap_fallible_chain(&init.expr);

        if let Some((keyword, branch)) = &init.diverge
            && let Expr::Block(fallback) = &**branch
        {
            let block = &fallback.block;
            let braces = block.brace_token.span;
            self.inline_space(init.expr.span(), keyword.span);
            self.whitespace(keyword.span, braces.open(), " ");
            self.whitespace(braces.close(), binding.semi_token.span, "");

            if let (Some(first), Some(last)) =
                (block.stmts.first(), block.stmts.last())
            {
                let (body_break, closing_break) =
                    self.indented_breaks(keyword.span);

                if first.span().start().line > keyword.span.end().line
                    && self.line_indent(first.span())
                        == self.line_indent(keyword.span)
                {
                    let start = first.span().byte_range().start;
                    let end = last.span().byte_range().end;

                    if let Ok(tokens) =
                        self.source[start..end].parse::<TokenStream>()
                    {
                        self.indent_tokens(tokens, start);
                    }
                }

                self.whitespace(braces.open(), first.span(), &body_break);
                self.whitespace(last.span(), braces.close(), &closing_break);
            }
        }

        let Some((wait, invocation, record, defaults)) =
            awaited_create(&init.expr)
        else {
            return;
        };

        let (field_break, closing_break) =
            self.indented_breaks(binding.let_token.span);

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
            if blank
                && let Some((trailing, next)) = space.split_once('\n')
                && (trailing.trim().is_empty()
                    || trailing.trim_start().starts_with("//"))
                && next.trim_start_matches([' ', '\t']).starts_with("//")
            {
                let line_start = start + trailing.len() + 1;
                self.edits.insert(line_start, (line_start, "\n".to_owned()));
            }

            return;
        }

        let Some((_, indent)) = space.rsplit_once('\n') else {
            return;
        };

        let prefix = if blank {
            "\n\n"
        } else {
            "\n"
        };

        self.edits
            .entry(start)
            .or_insert_with(|| (end, format!("{prefix}{indent}")));
    }

    fn json_entries(&mut self, object: &Group, base: usize) {
        let field_indent = base + self.indent;
        let field_break = format!("\n{}", " ".repeat(field_indent));

        let tokens: Vec<_> = object
            .stream()
            .into_iter()
            .collect();

        let mut previous = object.span_open();
        let mut value_start = None;

        for (index, token) in tokens.iter().enumerate() {
            let starts_field = index == 0
                || matches!(
                    &tokens[index - 1],
                    TokenTree::Punct(comma) if comma.as_char() == ','
                );

            if starts_field && object.delimiter() == Delimiter::Bracket {
                self.whitespace(previous, token.span(), &field_break);

                if let TokenTree::Group(element) = token
                    && !element.stream().is_empty()
                {
                    self.json_entries(element, field_indent);
                }
            } else if starts_field
                && let [
                    TokenTree::Literal(key),
                    TokenTree::Punct(colon),
                    value,
                    ..,
                ] = &tokens[index..]
                && colon.as_char() == ':'
            {
                if let Some(start) = value_start.replace(index + 2) {
                    self.json_chain(&tokens[start..index - 1], field_indent);
                }

                self.whitespace(previous, key.span(), &field_break);
                self.whitespace(key.span(), colon.span(), "");
                self.whitespace(colon.span(), value.span(), " ");

                if let TokenTree::Group(nested) = value
                    && expandable_json(nested)
                {
                    self.json_entries(nested, field_indent);
                }
            }

            previous = token.span();
        }

        if let Some(start) = value_start {
            let trailing = matches!(
                tokens.last(),
                Some(TokenTree::Punct(comma)) if comma.as_char() == ','
            );

            self.json_chain(
                &tokens[start..tokens.len() - usize::from(trailing)],
                field_indent,
            );
        }

        self.whitespace(
            previous,
            object.span_close(),
            &format!("\n{}", " ".repeat(base)),
        );
    }

    fn json_chain(&mut self, tokens: &[TokenTree], base: usize) {
        if !tokens
            .iter()
            .any(|token| {
                matches!(
                    token,
                    TokenTree::Punct(dot) if dot.as_char() == '.'
                )
            })
        {
            return;
        }

        let Ok(value) = syn::parse2::<Expr>(
            tokens
                .iter()
                .cloned()
                .collect()
        )
        else {
            return;
        };

        let method_indent = base + self.indent;
        let method_break = format!("\n{}", " ".repeat(method_indent));
        let closure_indent = method_indent + self.indent;
        let mut methods = Vec::new();
        let mut current = &value;
        let mut expanded = false;

        while let Expr::MethodCall(call) = current {
            methods.push(call);
            current = &call.receiver;

            if call.args.len() == 1
                && let Some(Expr::Closure(closure)) = call.args.first()
                && let Expr::Macro(body) = &*closure.body
                && let Some(container) = json_container(&body.mac)
            {
                self.whitespace(
                    call.paren_token.span.open(),
                    closure.span(),
                    &format!("\n{}", " ".repeat(closure_indent)),
                );

                self.whitespace(closure.or2_token.span, body.span(), " ");
                self.json_entries(&container, closure_indent);
                self.whitespace(
                    call.args.span(),
                    call.paren_token.span.close(),
                    &method_break,
                );

                expanded = true;
            }
        }

        if expanded {
            for method in methods {
                self.whitespace(
                    method.receiver.span(),
                    method.dot_token.span,
                    &method_break,
                );
            }
        }
    }

    fn macro_spacing(&mut self, tokens: TokenStream) {
        if tokens
            .clone()
            .into_iter()
            .any(|token| {
                matches!(
                    token,
                    TokenTree::Ident(name) if name == "match"
                )
            }) && let Ok(expressions) =
            control::macro_matches.parse2(tokens.clone())
        {
            for expression in expressions {
                self.match_arms(&expression);

                for arm in &expression.arms {
                    self.visit_pat(&arm.pat);
                    self.align_guard(arm);
                }
            }
        }

        let mut tokens = tokens.into_iter().peekable();

        let mut previous_is_ident = false;

        while let Some(token) = tokens.next() {
            let is_ident = matches!(token, TokenTree::Ident(_));

            match token {
                TokenTree::Group(group) => self.macro_spacing(group.stream()),

                TokenTree::Punct(bang)
                    if previous_is_ident && bang.as_char() == '!'
                => {
                    if let Some(TokenTree::Group(group)) = tokens.peek()
                        && group.delimiter() == Delimiter::Brace
                    {
                        self.inline_space(bang.span(), group.span_open());

                        if let Some(fields) =
                            Fields::parse(group.delim_span(), group.stream())
                        {
                            self.macro_fields(
                                fields,
                                self.line_indent(bang.span()),
                            );
                        }
                    }
                }

                TokenTree::Punct(comma) if comma.as_char() == ',' => {
                    if let Some(next) = tokens.peek()
                        && !matches!(
                            next,
                            TokenTree::Punct(mark) if mark.as_char() == '>'
                        )
                    {
                        self.inline_space(comma.span(), next.span());
                    }
                }

                _ => {}
            }

            previous_is_ident = is_ident;
        }
    }

    fn arguments(
        &mut self,
        parens: syn::token::Paren,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
    ) {
        if args.len() == 1
            && let Some(Expr::Tuple(tuple)) = args.first()
        {
            self.tuple_argument(parens, tuple);
        }

        if args.len() == 1
            && let Some(Expr::Macro(argument)) = args.first()
            && let Some(container) =
                MacroArgument::expanded(&argument.mac, self.width)
        {
            let indent = self.wrap_single_argument(parens, args);

            match container {
                MacroArgument::Json(object) => {
                    self.wrapped_objects
                        .insert(object.span_open().byte_range().start);

                    self.json_entries(&object, indent);
                }

                MacroArgument::Record(fields) => {
                    self.macro_fields(fields, indent)
                }
            }
        }

        for (pair, next) in args.pairs().zip(args.iter().skip(1)) {
            if let Some(comma) = pair.punct() {
                self.inline_space(comma.span(), next.span());
                self.gap(comma.span(), next.span(), false);
            }
        }
    }

    fn wrap_single_argument(
        &mut self,
        parens: syn::token::Paren,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
    ) -> usize {
        let open = parens.span.open();
        let base = self.expression_indent(open);
        let indent = base + self.indent;
        self.whitespace(
            open,
            args.span(),
            &format!("\n{}", " ".repeat(indent)),
        );

        self.whitespace(
            args.span(),
            parens.span.close(),
            &format!("\n{}", " ".repeat(base)),
        );

        // rustfmt may add a trailing comma only on the first pass.
        if let Some(comma) =
            args
                .pairs()
                .next()
                .and_then(|pair| pair.punct().copied())
        {
            let range = comma.span().byte_range();
            self.edits.insert(range.start, (range.end, String::new()));
        }

        indent
    }

    fn chain_argument(&mut self, value: &Expr) {
        let (parens, args) = match value {
            Expr::Call(call) => (call.paren_token, &call.args),

            Expr::MethodCall(call) => (call.paren_token, &call.args),

            _ => return,
        };

        if args.len() == 1
            && let Some(argument) = args.first()
            && self.is_multiline(argument.span())
            && methods(argument).len() >= 2
        {
            self.indent_inline_expression(parens.span.open(), argument.span());
            self.wrap_single_argument(parens, args);
        }
    }

    // Shift only line-leading tokens, never the contents of multiline strings.
    fn indent_tokens(&mut self, tokens: TokenStream, offset: usize) {
        self.shift_tokens(tokens, offset, self.indent as isize);
    }

    fn indent_inline_expression(
        &mut self,
        previous: Span,
        element: Span,
    ) -> bool {
        let range = element.byte_range();

        if previous.end().line != element.start().line
            || !self.source[previous.byte_range().end..range.start]
                .trim()
                .is_empty()
        {
            return false;
        }

        let padding = " ".repeat(self.indent);

        // Include new lines introduced by nested expressions in this pass.
        for (&start, (end, text)) in self.edits.range_mut(range.clone()) {
            if text.contains('\n') && !self.source[start..*end].contains('\n') {
                text.push_str(&padding);
            }
        }

        if element.start().line != element.end().line
            && let Ok(tokens) = self.source[range.clone()].parse()
        {
            self.indent_tokens(tokens, range.start);
        }

        true
    }

    fn shift_tokens(
        &mut self,
        tokens: TokenStream,
        offset: usize,
        columns: isize,
    ) {
        for token in tokens {
            self.shift_token(token.span(), offset, columns);

            if let TokenTree::Group(group) = token {
                self.shift_tokens(group.stream(), offset, columns);
                self.shift_token(group.span_close(), offset, columns);
            }
        }
    }

    fn shift_token(&mut self, span: Span, offset: usize, columns: isize) {
        let start = offset + span.byte_range().start;

        if span.start().line > 1
            && self.source[..start]
                .rsplit_once('\n')
                .is_some_and(|(_, prefix)| prefix.trim().is_empty())
        {
            if columns < 0 {
                let remove = columns.unsigned_abs();

                if self.source[..start].ends_with(&" ".repeat(remove)) {
                    self.edits.insert(start - remove, (start, String::new()));
                }
            } else {
                self.edits
                    .entry(start)
                    .or_insert_with(|| (start, String::new()))
                    .1
                    .push_str(&" ".repeat(columns as usize));
            }
        }
    }

    fn wrap_field_chain(&mut self, field: &syn::FieldValue) {
        let calls = methods(&field.expr);

        if calls.len() >= 2 && !skipped(&field.attrs) {
            self.wrap_methods(&field.expr, calls);
        }
    }

    fn wrap_fallible_chain(&mut self, value: &Expr) {
        if let Some(calls) = fallible_chain(value) {
            self.wrap_methods(value, calls);
        }
    }

    fn chain(&mut self, value: &Expr) {
        let Expr::MethodCall(call) = value else {
            return;
        };

        if !self.chains.insert(call.dot_token.span.byte_range().start) {
            return;
        }

        let calls = methods(value);

        if split_chain(&calls) {
            self.wrap_methods(value, calls);
        }
    }

    fn wrap_methods(&mut self, value: &Expr, calls: Vec<&syn::ExprMethodCall>) {
        let base = self.expression_indent(value.span());
        let indent = " ".repeat(base + self.indent);

        for method in calls {
            let end = method.dot_token.span.byte_range().start;
            self.chains.insert(end);
            let prefix = &self.source[..end];
            let start = prefix.trim_end().len();

            if prefix[start..].contains('\n') {
                continue;
            }

            self.edits.insert(start, (end, format!("\n{indent}")));

            let parens = method.paren_token.span;
            let arguments = parens.open().byte_range().start
                ..parens.close().byte_range().end;

            if parens.open().start().line != parens.close().end().line
                && let Ok(tokens) =
                    self.source[arguments.clone()].parse::<TokenStream>()
            {
                self.indent_tokens(tokens, arguments.start);
            }
        }
    }
}

impl<'tree> Visit<'tree> for Layout<'_> {
    fn visit_macro(&mut self, invocation: &'tree syn::Macro) {
        if invocation.path.is_ident("macro_rules") {
            return;
        }

        if let syn::MacroDelimiter::Brace(braces) = &invocation.delimiter {
            self.inline_space(invocation.bang_token.span, braces.span.open());

            if !self
                .wrapped_objects
                .contains(&braces.span.open().byte_range().start)
                && let Some(fields) = Fields::from_macro(invocation)
            {
                self.macro_fields(fields, self.line_indent(invocation.span()));
            }
        }

        if let Some(object) = json_container(invocation)
            && !self
                .wrapped_objects
                .contains(&object.span_open().byte_range().start)
        {
            self.json_entries(&object, self.line_indent(invocation.span()));
        }

        if matches!(invocation.delimiter, syn::MacroDelimiter::Paren(_))
            && invocation.tokens
                .clone()
                .into_iter()
                .last()
                .is_some_and(
                    |token| {
                        matches!(
                            token,
                            TokenTree::Group(
                                group
                            ) if group.delimiter() == Delimiter::Brace
                        )
                    },
                )
            && let Ok(record) = invocation.parse_body::<syn::ExprStruct>()
        {
            self.inline_space(
                record.path.span(),
                record.brace_token.span.open(),
            );

            for field in &record.fields {
                if let Some(colon) = field.colon_token {
                    self.whitespace(field.member.span(), colon.span, "");
                    self.inline_space(colon.span, field.expr.span());
                    self.wrap_field_chain(field);
                }
            }
        }

        self.macro_spacing(invocation.tokens.clone());

        if invocation
            .path
            .segments
            .last()
            .is_some_and(|name| name.ident == "matches")
            && let Ok(pattern) =
                invocation.parse_body_with(control::matches_pattern)
        {
            self.visit_pat(&pattern);
        }

        if !invocation
            .path
            .segments
            .last()
            .is_some_and(|name| name.ident == "invalid")
        {
            return;
        }

        let tokens: Vec<_> = invocation.tokens
            .clone()
            .into_iter()
            .collect();

        for window in tokens.windows(4) {
            if let [
                key,
                TokenTree::Punct(equal),
                TokenTree::Punct(arrow),
                value,
            ] = window
                && equal.as_char() == '='
                && equal.spacing() == Spacing::Joint
                && arrow.as_char() == '>'
            {
                self.inline_space(key.span(), equal.span());
                self.inline_space(arrow.span(), value.span());
            }
        }
    }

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
        self.separate_imports(&file.items);
    }

    fn visit_item_use(&mut self, import: &'tree syn::ItemUse) {
        self.restore_import(import);
    }

    fn visit_item_struct(&mut self, item: &'tree syn::ItemStruct) {
        if skipped(&item.attrs) {
            return;
        }

        for field in &item.fields {
            if let Some(colon) = field.colon_token
                && !skipped(&field.attrs)
            {
                self.inline_space(colon.span, field.ty.span());
            }
        }

        visit::visit_item_struct(self, item);
    }

    fn visit_item_fn(&mut self, function: &'tree syn::ItemFn) {
        if !skipped(&function.attrs) {
            visit::visit_item_fn(self, function);
        }
    }

    fn visit_item_mod(&mut self, module: &'tree syn::ItemMod) {
        if !skipped(&module.attrs) {
            visit::visit_item_mod(self, module);

            if let Some((_, items)) = &module.content {
                self.separate_imports(items);
            }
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

        // Nested arguments can turn a short call into a multiline statement.
        visit::visit_block(self, block);

        for (index, pair) in block.stmts.windows(2).enumerate() {
            let ends_with_value = index + 2 == block.stmts.len()
                && matches!(pair[1], Stmt::Expr(_, None));

            let previous_is_import =
                matches!(pair[0], Stmt::Item(Item::Use(_)));

            let next_is_import = matches!(pair[1], Stmt::Item(Item::Use(_)));

            if ends_with_value
                || previous_is_import != next_is_import
                || separate(self, &pair[0], true)
                || separate(self, &pair[1], false)
            {
                self.gap(pair[0].span(), pair[1].span(), true);
            }
        }
    }

    fn visit_pat(&mut self, pattern: &'tree syn::Pat) {
        if let syn::Pat::Struct(record) = pattern
            && patterns::expands(pattern)
            && !skipped(&record.attrs)
        {
            self.struct_pattern(record);
        }

        visit::visit_pat(self, pattern);
    }

    fn visit_pat_or(&mut self, pattern: &'tree syn::PatOr) {
        for (pair, next) in
            pattern.cases.pairs().zip(pattern.cases.iter().skip(1))
        {
            if let Some(pipe) = pair.punct() {
                self.inline_space(pair.value().span(), pipe.span());
                self.inline_space(pipe.span(), next.span());
            }
        }

        visit::visit_pat_or(self, pattern);
    }

    fn visit_field_value(&mut self, field: &'tree syn::FieldValue) {
        self.wrap_field_chain(field);
        visit::visit_field_value(self, field);
    }

    fn visit_expr_await(&mut self, wait: &'tree syn::ExprAwait) {
        visit::visit_expr_await(self, wait);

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
                &format!("\n{}", " ".repeat(indent)),
            );
        }
    }

    fn visit_expr_array(&mut self, array: &'tree syn::ExprArray) {
        if skipped(&array.attrs) {
            return;
        }

        visit::visit_expr_array(self, array);

        if !array
            .elems
            .iter()
            .any(|element| self.is_multiline(element.span()))
        {
            return;
        }

        let brackets = array.bracket_token.span;
        let (body, closing) = self.indented_breaks(brackets.open());
        let mut previous = brackets.open();

        for pair in array.elems.pairs() {
            let element = pair.value().span();

            if self.indent_inline_expression(previous, element) {
                self.needs_reformat |= array.elems.len() > 1;
            }

            self.whitespace(previous, element, &body);
            previous = pair.punct().map_or(element, |comma| comma.span());
        }

        self.whitespace(previous, brackets.close(), &closing);
    }

    fn visit_expr_match(&mut self, expression: &'tree syn::ExprMatch) {
        self.match_arms(expression);
        visit::visit_expr_match(self, expression);
    }

    fn visit_arm(&mut self, arm: &'tree syn::Arm) {
        visit::visit_arm(self, arm);
        self.align_guard(arm);
    }

    fn visit_expr(&mut self, value: &'tree Expr) {
        match value {
            Expr::Let(binding) => {
                self.inline_space(binding.pat.span(), binding.eq_token.span);
                self.inline_space(binding.eq_token.span, binding.expr.span());
            }

            Expr::Assign(assignment) if !skipped(&assignment.attrs) => {
                self.wrap_fallible_chain(&assignment.right);
            }

            Expr::If(branch) => self.conditional(branch),

            Expr::Binary(binary) => {
                self.inline_space(binary.left.span(), binary.op.span());
                self.inline_space(binary.op.span(), binary.right.span());
            }

            Expr::Closure(closure) if matches!(*closure.body, Expr::Block(_))
            => {
                self.inline_space(closure.or2_token.span, closure.body.span());
            }

            Expr::Call(call) => self.arguments(call.paren_token, &call.args),

            Expr::MethodCall(call) => {
                self.arguments(call.paren_token, &call.args);
                self.chain(value);
            }

            _ => {}
        }

        visit::visit_expr(self, value);
        self.chain_argument(value);
    }
}

#[cfg(test)]
mod tests {
    use super::apply;

    #[test]
    fn separates_multiline_if_conditions_from_the_body() {
        let input = r#"async fn receive() {
    if let Some(event)=event
        && !super::webhook::record_event(
            tx,
            provider,
            event,
            connection,
            order,
            attempt,
            payload
        ).await? {
        return Ok(true)
    }

    if let Some(order)=order {
        process(order);
    }
}"#;

        let expected = input
            .replace(")=event", ") = event")
            .replace(")=order", ") = order")
            .replace(".await? {", ".await?\n    {");

        assert_eq!(apply(input, 4).unwrap(), expected);
        assert_eq!(apply(&expected, 4).unwrap(), expected);
    }

    #[test]
    fn aligns_let_else_with_the_last_method_in_a_chain() {
        let input = r#"async fn settle() {
    transaction(async |transaction| {
        if enabled {
            let Some(row) = settlement(order, attempt, provider, sum, account)
                .filter(db::raw!("upper(product_orders.currency)='BRL'")
                    & (col("a.external_checkout_id").eq(session)
                    | (col("a.external_payment_id").eq(session)
                    & (col("a.provider").eq("efi_bank")
                        | (col("a.provider").eq("asaas")
                            & col("a.external_checkout_id").is_null()))))
                )
                .first::<Settlement>().await? else {
                return Ok(false)
            };
        }
    });
}"#;

        let expected = input
            .replace("().await? else", "()\n                .await? else")
            .replace(
                "                return Ok(false)\n            };",
                "                    return Ok(false)\n                };",
            );

        assert_eq!(apply(input, 4).unwrap(), expected);
        assert_eq!(apply(&expected, 4).unwrap(), expected);
    }

    #[test]
    fn expands_compact_let_else_inside_a_transaction() {
        let input = r#"async fn store() {
    db::transaction(async |transaction| {
        for item in items {
            let Some(row) = row else{invalid!(attachment_ids=>crate::http::locale::validation_message(&user,"attachment_unavailable"));};
            save(row);
        }
    }).await?;
}"#;

        let expected = r#"async fn store() {
    db::transaction(async |transaction| {
        for item in items {
            let Some(row) = row else {
                invalid!(attachment_ids => crate::http::locale::validation_message(&user, "attachment_unavailable"));
            };

            save(row);
        }
    }).await?;
}"#;

        assert_eq!(apply(input, 4).unwrap(), expected);
        assert_eq!(apply(expected, 4).unwrap(), expected);
    }

    #[test]
    fn spaces_arguments_in_calls_and_nested_macros() {
        let input = r#"fn check() {
    send(first,second);
    custom![first,second,inner!(key=>lookup(&user,"a,b")),];
    invalid!(body => user.message(pair(1,2),"a,b"), name => nested!(one, two));
    log(first,/* keep */second,
        third,);
}"#;

        let expected = r#"fn check() {
    send(first, second);
    custom![first, second, inner!(key=>lookup(&user, "a,b")),];
    invalid!(body => user.message(pair(1, 2), "a,b"), name => nested!(one, two));
    log(first,/* keep */second,
        third,);
}"#;

        assert_eq!(apply(input, 4).unwrap(), expected);
        assert_eq!(apply(expected, 4).unwrap(), expected);
    }

    #[test]
    fn only_spaces_top_level_validation_arrows() {
        let input = r#"fn check() {
  invalid!(body=>message("a=>b"), name  =>nested!(key=>value));
  invalid!(field /* keep */ => "error");
  other!(field=>message);
  let Some(value) = data else{return;};
}"#;

        let expected = r#"fn check() {
  invalid!(body => message("a=>b"), name => nested!(key=>value));
  invalid!(field /* keep */ => "error");
  other!(field=>message);

  let Some(value) = data else {
    return;
  };
}"#;

        assert_eq!(apply(input, 2).unwrap(), expected);
        assert_eq!(apply(expected, 2).unwrap(), expected);
    }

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
    let row=create!(Record{id:read(first,second),name, ..}).await?;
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
