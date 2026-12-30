use super::{Layout, chains};
use syn::{Expr, Item, Stmt, spanned::Spanned};

#[derive(Default)]
struct StatementSpacing {
    before: bool,
    after: bool,
}

impl StatementSpacing {
    const BOTH: Self = Self {
        before: true,
        after:  true,
    };
}

impl Layout<'_> {
    pub(super) fn separate_statements(&mut self, statements: &[Stmt]) {
        if statements.len() < 2 {
            return;
        }

        let mut previous = None;

        for (index, statement) in statements.iter().enumerate() {
            let import = matches!(statement, Stmt::Item(Item::Use(_)));
            let spacing = self.statement_spacing(statement);
            let tail = index + 1 == statements.len()
                && matches!(statement, Stmt::Expr(_, None));

            if let Some((span, after, was_import)) = previous
                && (after || spacing.before || tail || was_import != import)
            {
                self.gap(span, statement.span(), true);
            }

            previous = Some((statement.span(), spacing.after, import));
        }
    }

    fn statement_spacing(&self, statement: &Stmt) -> StatementSpacing {
        let mut spacing = StatementSpacing::default();

        let (value, standalone) = match statement {
            Stmt::Item(Item::Use(import))
                if self.is_multiline(import.tree.span())
            => {
                return StatementSpacing::BOTH;
            }

            Stmt::Item(Item::Struct(_)) => return StatementSpacing::BOTH,

            Stmt::Local(binding) => {
                let Some(init) = &binding.init else {
                    return spacing;
                };

                if init.diverge.is_some() {
                    return StatementSpacing::BOTH;
                }

                // Include breaks introduced by child rules without predicting
                // which patterns, macros or chains those rules will expand.
                spacing.after = self.spans_lines(
                    binding.let_token.span,
                    binding.semi_token.span,
                );

                (&*init.expr, false)
            }

            Stmt::Expr(Expr::Assign(assignment), _) => {
                if self.is_multiline(statement.span()) {
                    return StatementSpacing::BOTH;
                }

                (&*assignment.right, false)
            }

            Stmt::Expr(value, _) => (value, true),

            _ => return spacing,
        };

        let (inner, fallible_await) = chains::peel_suffixes(value);

        if fallible_await {
            spacing.after = true;

            spacing.before =
                matches!(statement, Stmt::Expr(Expr::Try(_), Some(_)));
        }

        if standalone
            && matches!(statement, Stmt::Expr(_, Some(_)))
            && matches!(inner, Expr::Call(_) | Expr::MethodCall(_))
            && self.is_multiline(value.span())
        {
            spacing.after = true;
        }

        match inner {
            Expr::If(_)
            | Expr::ForLoop(_)
            | Expr::Loop(_)
            | Expr::While(_)
            | Expr::Match(_)
            | Expr::Block(_)
            | Expr::Closure(_) => return StatementSpacing::BOTH,

            Expr::Return(_) | Expr::Continue(_) => spacing.before = true,

            Expr::Array(_) | Expr::Struct(_) => {
                spacing.after |= self.is_multiline(inner.span());
            }

            Expr::Call(call) if call
                .args
                .iter()
                .any(|argument| matches!(argument, Expr::Closure(_)))
            => {
                return StatementSpacing::BOTH;
            }

            Expr::MethodCall(_) => {
                if chains::wraps_by_default(value) {
                    return StatementSpacing::BOTH;
                }

                spacing.before |= standalone && chains::starts_new_group(value);
            }

            _ => {}
        }

        spacing
    }
}
