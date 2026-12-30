use super::{Layout, comma_separated};
use syn::{PatStruct, spanned::Spanned};

impl Layout<'_> {
    pub(super) fn struct_pattern(&mut self, record: &PatStruct) {
        let entries = record.fields.len() + usize::from(record.rest.is_some());

        if entries < 3
            && record.span().start().line == record.span().end().line {
            return;
        }

        let braces = record.brace_token.span;
        let (body, closing) = self.indented_breaks(record.path.span());
        self.inline_space(record.path.span(), braces.open());
        let mut previous = braces.open();

        for (field, end) in comma_separated(&record.fields) {
            self.whitespace(previous, field.span(), &body);

            if let Some(colon) = field.colon_token {
                self.named_field(
                    field.member.span(),
                    colon.span,
                    field.pat.span(),
                );
            }

            previous = end;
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
