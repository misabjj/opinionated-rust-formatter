use super::Layout;
use syn::{Pat, PatStruct, spanned::Spanned};

pub(super) fn expands(pattern: &Pat) -> bool {
    match pattern {
        Pat::Type(typed) => expands(&typed.pat),

        Pat::Struct(record) => {
            record.fields.len() + usize::from(record.rest.is_some()) >= 3
                || record.span().start().line != record.span().end().line
        }

        _ => false,
    }
}

impl Layout<'_> {
    pub(super) fn struct_pattern(&mut self, record: &PatStruct) {
        let braces = record.brace_token.span;
        let (body, closing) = self.indented_breaks(record.path.span());
        self.inline_space(record.path.span(), braces.open());
        let mut previous = braces.open();

        for pair in record.fields.pairs() {
            let field = pair.value();
            self.whitespace(previous, field.span(), &body);

            if let Some(colon) = field.colon_token {
                self.whitespace(field.member.span(), colon.span, "");
                self.inline_space(colon.span, field.pat.span());
            }

            previous = pair
                .punct()
                .map_or_else(|| field.span(), |comma| comma.span());
        }

        if let Some(rest) = &record.rest {
            self.whitespace(previous, rest.span(), &body);
            previous = rest.span();
        }

        self.whitespace(previous, braces.close(), &closing);
    }
}

#[cfg(test)]
mod tests {
    use super::super::apply;

    #[test]
    fn expands_struct_bindings_even_when_rustfmt_skips_the_block() {
        let input = r#"fn process() {
    let EbookDelivery{id,ebook_file_id:fid,product_entitlement_id:grant,settings_hash:settings,source_checksum:sum,..} = job;
    let retries = query();
}"#;

        let expected = r#"fn process() {
    let EbookDelivery {
        id,
        ebook_file_id: fid,
        product_entitlement_id: grant,
        settings_hash: settings,
        source_checksum: sum,
        ..
    } = job;

    let retries = query();
}"#;

        assert_eq!(apply(input, 4).unwrap(), expected);
        assert_eq!(apply(expected, 4).unwrap(), expected);
    }
}
