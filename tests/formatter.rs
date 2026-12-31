use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn invoke(root: &Path, args: &[&str], input: &str) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_orustfmt"))
        .current_dir(root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    process
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();

    process.wait_with_output().unwrap()
}

fn run(root: &Path, args: &[&str], input: &str) -> String {
    let output = invoke(root, args, input);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).unwrap()
}

fn formatted(input: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    let result = run(directory.path(), &[], input);
    assert_eq!(run(directory.path(), &[], &result), result);

    result
}

#[test]
fn aligns_nested_boolean_operators_and_their_method_chains() {
    let source = r#"fn refresh() {
    if reset {
        for item in &prices {
            if item["active"] == true
                && !keep.contains(price)
                && (managed_prices.contains(price)
                    || item["product"]
                        .as_str()
                        .is_some_and(|id| managed_products.contains(id)))
            {
                obsolete.push(price.to_owned());
            }
        }
    }
}
"#;

    let expected = source
        .replace("                    ||", "                ||")
        .replace("                        .", "                    .");

    assert_eq!(formatted(source), expected);
}

#[test]
fn aligns_reversed_boolean_groups_with_newly_wrapped_chains() {
    let source = r#"fn check() {
    if user.is_administrator()
        || (user.has_membership() && (settings.enabled() || policy.lookup().resolve().is_allowed()))
    {
        allow();
    }

    if done && (ready || pending) {
        run();
    }
}
"#;

    let expected = r#"fn check() {
    if user.is_administrator()
        || (user.has_membership()
        && (settings.enabled() || policy
            .lookup()
            .resolve()
            .is_allowed()))
    {
        allow();
    }

    if done && (ready || pending) {
        run();
    }
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn applies_chain_spacing_once_at_each_statement_boundary() {
    let source = r#"async fn process() {
    let source = read();
    let value = source.get().decode()?;
    // Keep this with the assignment.
    store.value = source.get().decode()?;
    let other = source.get().decode();
    save(other);
    let status = send(other).await?;
    report(status);
    Ok(value)
}
"#;

    let expected = r#"async fn process() {
    let source = read();
    let value = source
        .get()
        .decode()?;

    // Keep this with the assignment.
    store.value = source
        .get()
        .decode()?;

    let other = source.get().decode();
    save(other);
    let status = send(other).await?;

    report(status);

    Ok(value)
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn formats_single_arguments_identically_in_functions_and_methods() {
    for callee in ["consume", "cache.consume"] {
        let source = format!(
            "fn collect() {{ {callee}(rows.iter().cloned().collect()); {callee}(rows.iter().count()); }}"
        );

        let expected = format!(
            r#"fn collect() {{
    {callee}(
        rows
            .iter()
            .cloned()
            .collect()
    );

    {callee}(rows.iter().count());
}}
"#
        );

        assert_eq!(formatted(&source), expected);
    }
}

#[test]
fn separates_adjacent_functions_and_keeps_documentation_attached() {
    let expected = r#"trait Example {
    fn first();

    /// Keep this doc.
    fn second();
}

impl Example for Action {
    fn first() {}

    fn second() {}
}

fn first() {}

fn second() {}
"#;

    assert_eq!(formatted(&expected.replace("\n\n", "\n")), expected);
}

#[test]
fn formats_top_level_and_nested_record_macros_consistently() {
    let source = r#"fn macros() {
    fields!{name:record.id,description=>describe(first,second)};
    wrap!(fields!{name:record.id,description=>describe(first,second)});
}
"#;

    let expected = r#"fn macros() {
    fields! {name: record.id, description => describe(first, second)};
    wrap!(fields! {name: record.id, description => describe(first, second)});
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_bindings_and_assignments_that_expand_during_formatting() {
    let source = r#"fn create() {
    let title = "hello";
    let view = json!({"title":title});
    render(view);
    image = consume(data.clone().iter().collect());
    done();
}
"#;

    let expected = r#"fn create() {
    let title = "hello";
    let view = json!({
        "title": title
    });

    render(view);

    image = consume(
        data
            .clone()
            .iter()
            .collect()
    );

    done();
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn respects_skip_in_both_spacing_and_width_passes() {
    let source = r#"fn log() {
    #[rustfmt::skip]
    fields!{label:"hello",other:arg(2,3)};
}

trait Runner {
    #[rustfmt::skip]
    fn run(){consume(rows.iter().cloned().collect());}
}
"#;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("orustfmt.json"), r#"{"maxWidth":32}"#).unwrap();
    assert_eq!(run(root, &[], source), source);
}

#[test]
fn formats_awaited_create_inside_transaction() {
    let input = r#"async fn store() {
    let result = db::transaction(async |transaction| {
        let row=create!(CommunityPost{id:post.clone(),creator_site_id:site.clone(),user_id:uid.to_string(),body:body.map(str::to_owned),..}).await?;
        Ok(row)
    }).await?;
}"#;

    let result = formatted(input);
    assert!(
        result.contains(
            r#"        let row = create!(CommunityPost {
            id: post.clone(),
            creator_site_id: site.clone(),
            user_id: uid.to_string(),
            body: body.map(str::to_owned),
            ..
        }).await?;

        Ok(row)"#
        ),
        "{result}"
    );
}

#[test]
fn splits_method_chains_in_macro_struct_fields() {
    let source = r#"async fn duplicate() {
    create!(CheckoutSettings {
        product_id: id.clone(),
        collect_phone: settings.as_ref().is_some_and(|row| row.collect_phone),
        collect_tax_id: settings.as_ref().is_some_and(|row| row.collect_tax_id),
        ..
    })
    .await?;
}
"#;

    let expected = source.replace(
        "settings.as_ref().is_some_and",
        "settings\n            .as_ref()\n            .is_some_and",
    );

    assert_eq!(formatted(source), expected);
}

#[test]
fn splits_field_chains_without_expanding_short_bindings_or_single_methods() {
    let source = r#"fn build() {
    let name = input.trim().to_owned();
    let entry = Entry {
        name: input.trim().to_owned(),
        code: value.clone(),
    };
}
"#;

    let expected = source.replace(
        "name: input.trim().to_owned()",
        "name: input\n            .trim()\n            .to_owned()",
    );

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_comments_and_unrelated_macro_awaits() {
    let input = r#"async fn store() {
    let row = create!(Record {
        id: read(first, second),
        // Use the default fields.
        ..
    }).await?;
    let unrelated = another!(Record { id: read(first, second), .. }).await?;
}"#;

    let result = formatted(input);
    assert!(result.contains("// Use the default fields.\n        .."));
    assert!(result.contains("}).await?;"));
    assert!(result.contains("another!(Record"));
}

#[test]
fn separates_multiline_bindings_only_after_the_initializer() {
    let expected = r#"fn apply() {
    let source = read();
    let file =
        syn::parse_file(source).context("could not parse rustfmt output")?;

    let mut layout = Layout {
        source,
        indent,
        edits: BTreeMap::new(),
        chains: HashSet::new(),
    };

    layout.visit_file(&file);
}
"#;

    let input = expected.replace("\n\n", "\n");
    assert_eq!(formatted(&input), expected);
}

#[test]
fn separates_let_else_from_preceding_bindings_and_keeps_leading_comments() {
    let source = r#"async fn load() {
    let id = queued.id;
    let Some(row) = Invitation::pending()
        .filter(Invitation::id.eq(&id) & Invitation::token.is_not_null())
        .first()
        .await?
    else {
        return Ok(());
    };
    let token = row.token;
    // Decode the invitation.
    let Ok(payload) = decode(token) else {
        return Ok(());
    };
}
"#;

    let expected = source
        .replace("queued.id;\n", "queued.id;\n\n")
        .replace("};\n    let token", "};\n\n    let token")
        .replace("row.token;\n", "row.token;\n\n");

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_short_bindings_together() {
    let source =
        "fn run() {\n    let first = read()?;\n    let second = read()?;\n}\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn separates_ticket_and_guard() {
    let result = formatted(
        "fn store(){let ticket=Ticket{raffle_id:1,number:2};let result=claim(ticket);if result.is_err(){return;}notify();}",
    );

    assert_eq!(
        result,
        "fn store() {\n    let ticket = Ticket {\n        raffle_id: 1,\n        number:    2,\n    };\n\n    let result = claim(ticket);\n\n    if result.is_err() {\n        return;\n    }\n\n    notify();\n}\n"
    );
}

#[test]
fn aligns_multiline_match_guards_with_their_patterns() {
    let source = r#"fn check() {
    match result {
        Err(error)
            if error
                .downcast_ref::<db::DatabaseError>()
                .is_some_and(
                    |database_error| database_error.is_unique_violation(),
                ) =>
        {
            invalid!(
                subdomain => laravel::lang::get!(
                    "This subdomain is already taken."
                )
            )
        }

        Err(error) => return Err(error),

        Ok(_) => {}
    }
}
"#;

    let expected = r#"fn check() {
    match result {
        Err(error) if error
            .downcast_ref::<db::DatabaseError>()
            .is_some_and(
                |database_error| database_error.is_unique_violation(),
            )
        => {
            invalid!(
                subdomain => laravel::lang::get!(
                    "This subdomain is already taken."
                )
            )
        }

        Err(error) => return Err(error),

        Ok(_) => {}
    }
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn aligns_guards_expanded_by_chain_formatting_and_keeps_short_guards_inline() {
    let source = r#"fn handle() {
    match state {
        Some(entry) if entry.owner().name().is_empty() => {
            reject();
        }

        Some(entry) if entry.ready() => {
            accept();
        }

        _ => {}
    }
}
"#;

    let expected = source.replace(
        "entry.owner().name().is_empty() =>",
        "entry\n            .owner()\n            .name()\n            .is_empty()\n        =>",
    );

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_guard_comments_and_multiline_string_contents() {
    let source = r##"fn inspect() {
    match input {
        Some(record)
            if record.text().contains(
                r#"two lines
                preserve these spaces"#,
            ) && record.check_all_registered_users() =>
        {
            ready();
        }

        Some(record) // Keep this note.
            if record.check_all_registered_users() && record.key.is_active() =>
        {
            handle();
        }

        _ => {}
    }
}
"##;

    let output = formatted(source);
    assert!(
        output.contains("two lines\n                preserve these spaces")
    );
    assert!(
        output
            .contains("Some(record) // Keep this note.\n            if record")
    );
    assert_eq!(output.matches("\n        => {").count(), 2);
}

#[test]
fn keeps_else_and_separates_match_arms() {
    let output = formatted(
        "fn run(){if ready(){one();}else{two();}match mode{1=>fast(),_=>slow()}}",
    );

    assert!(output.contains("} else {"));
    assert!(output.contains(
        "}\n\n    match mode {\n        1 => fast(),\n\n        _ => slow()"
    ));
}

#[test]
fn indents_a_multiline_chain_inside_a_result() {
    let source = r#"fn collect_media() {
    Ok(banners
        .into_iter()
        .map(|banner| super::super::StoredMedia {
            disk: banner.disk,
            path: banner.path,
        })
        .collect())
}
"#;

    let expected = r#"fn collect_media() {
    Ok(
        banners
            .into_iter()
            .map(|banner| super::super::StoredMedia {
                disk: banner.disk,
                path: banner.path,
            })
            .collect()
    )
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn indents_chains_expanded_inside_method_arguments_and_keeps_short_calls() {
    let source = r#"fn store() {
    cache.store(items.iter().cloned().collect());
    save(input.trim().to_owned());
}
"#;

    let expected = r#"fn store() {
    cache.store(
        items
            .iter()
            .cloned()
            .collect()
    );

    save(input.trim().to_owned());
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn indents_chain_arguments_relative_to_the_wrapped_outer_method() {
    let source = "fn save() { cache.get().store(data.iter().cloned().collect()).flush(); }";
    let expected = r#"fn save() {
    cache
        .get()
        .store(
            data
                .iter()
                .cloned()
                .collect()
        )
        .flush();
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn puts_await_on_its_own_line_in_wrapped_method_chains() {
    let source = r#"async fn load() {
    let banners = query
        .clone()
        .lock_for_update()
        .get().await?;

    let next = cache.get(key).await?;
}
"#;

    let expected = source.replace(".get().await?", ".get()\n        .await?");
    assert_eq!(formatted(source), expected);
}

#[test]
fn aligns_plain_and_fallible_awaits_with_surrounding_methods() {
    let source = r#"async fn sync() {
    client.fetch().await?.prepare().save().await;
}
"#;

    let expected = r#"async fn sync() {
    client
        .fetch()
        .await?
        .prepare()
        .save()
        .await;
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn methods_and_chains() {
    let result = formatted(
        "impl App {fn start(){client.find().send().read();}fn end(){let data=source.get().read();finish(data);}}",
    );

    assert!(result.contains(
        "client\n            .find()\n            .send()\n            .read();"
    ));
    assert!(result.contains("}\n\n    fn end()"));
    assert!(result.contains("source.get().read()"));
}

#[test]
fn preserves_raw_strings_comments_and_skip() {
    let source = r##"#[rustfmt::skip]
fn skip(){let obj=Obj{value:4};do_it();}
fn demo(){let label="café"; // keep
let text=r#"match token {
    data => data,

    _ => "}",
}"#;
let dados=ação.um().dois().três();}
"##;

    let result = formatted(source);
    assert!(result.contains("fn skip(){let obj=Obj{value:4};do_it();}"));
    assert!(result.contains("// keep"));
    assert!(result.contains("data => data,\n\n    _ =>"));
    assert!(result.contains("ação\n        .um()"));
}

#[test]
fn only_reads_the_current_configuration_filename() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("orfmt.json"), r#"{"ignore":["demo.rs"]}"#).unwrap();
    let arguments = ["--stdin-filepath", "demo.rs"];
    let source = "fn demo(){}";
    assert_eq!(run(root, &arguments, source), "fn demo() {}\n");
    run(root, &["init"], "");
    let config = root.join("orustfmt.json");
    assert!(config.is_file());
    fs::write(config, r#"{"ignore":["demo.rs"]}"#).unwrap();
    assert_eq!(run(root, &arguments, source), source);
}

#[test]
fn config_and_exclusions() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    run(root, &["init"], "");
    let config = root.join("orustfmt.json");
    let starter = fs::read_to_string(&config).unwrap();
    assert!(starter.contains("\"maxWidth\": 80"));
    assert_eq!(invoke(root, &["init"], "").status.code(), Some(2));
    assert_eq!(fs::read_to_string(&config).unwrap(), starter);
    fs::write(
        config,
        r#"{"indentSize":2,"ignore":["generated/","*.generated.rs"]}"#,
    )
    .unwrap();

    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/orustfmt.json"), r#"{"maxWidth":40}"#).unwrap();
    let result = run(
        root,
        &["--stdin-filepath", "src/demo.rs"],
        "fn run(){save(first_name, last_name, contact_details);}",
    );

    assert!(result.contains("\n  save(\n    first_name,"), "{result}");

    for name in ["generated/ignored.rs", "test.generated.rs"] {
        assert_eq!(
            run(root, &["--stdin-filepath", name], "invalid !"),
            "invalid !"
        );
    }
}

#[test]
fn check_write_and_invalid_input() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let file = root.join("main.rs");
    fs::write(&file, "fn main(){}").unwrap();
    fs::create_dir(root.join("target")).unwrap();
    fs::write(root.join("target/bad.rs"), "fn (").unwrap();
    let report = invoke(root, &["--check", "."], "");
    assert_eq!(report.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&report.stdout).contains("main.rs"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "fn main(){}");
    run(root, &["-w", "."], "");
    run(root, &["--check", "."], "");
    fs::write(&file, "fn (").unwrap();
    assert_eq!(invoke(root, &["-w", "main.rs"], "").status.code(), Some(2));
    assert_eq!(fs::read_to_string(&file).unwrap(), "fn (");
}

#[test]
fn invalid_options_do_not_write() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();

    for config in [
        r#"{"indentSize":3}"#,
        r#"{"maxWidth":0}"#,
        r#"{"unknown":true}"#,
    ] {
        fs::write(root.join("orustfmt.json"), config).unwrap();
        assert_eq!(invoke(root, &[], "").status.code(), Some(2));
    }
}

#[test]
fn parallel_output_is_ordered_and_ignores_generated_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join(".gitignore"), "generated.rs\n").unwrap();
    fs::write(root.join("generated.rs"), "fn (").unwrap();
    let mut expected = String::new();

    for index in 0..7 {
        let code = format!("fn item_{index}() {{}}\n");
        fs::write(root.join(format!("{index}.rs")), &code).unwrap();
        expected.push_str(&code);
    }

    assert_eq!(run(root, &["."], ""), expected);
}

#[test]
fn keeps_crlf_and_ignores_macro_contents() {
    let result = formatted(
        "fn call() {\r\n    println!(\"{{}}\");\r\n    return;\r\n}\r\n",
    );

    assert!(result.contains("println!(\"{{}}\");\r\n\r\n    return;"));
}

#[test]
fn expands_json_inside_method_calls() {
    let source = r#"fn add() {
    files.push(json!({"id":id,"name":row.original_name,"mimeType":row.mime_type,
                "sizeBytes":row.size_bytes,"url":format!("/communities/{site}/media/{id}")}));
}"#;

    let expected = r#"fn add() {
    files.push(
        json!({
            "id": id,
            "name": row.original_name,
            "mimeType": row.mime_type,
            "sizeBytes": row.size_bytes,
            "url": format!("/communities/{site}/media/{id}")
        })
    );
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn preserves_json_values_and_trailing_commas() {
    let source = r#"fn send() {
    deliver(serde_json::json!({"author":{"name":lookup(first,second)},"url":"a,b:c",}));
    let empty = json!({});
}"#;

    let expected = r#"fn send() {
    deliver(
        serde_json::json!({
            "author": {
                "name": lookup(first, second)
            },
            "url": "a,b:c",
        })
    );

    let empty = json!({});
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn expands_nested_json_in_a_transaction_result() {
    let source = r#"fn create() {
    transaction(|| {
        Ok(json!({"id":post, "body":body, "author":{"id":uid, "name":user.name}, "likesCount":0, "commentsCount":0, "isLiked":false, "canDelete":true, "attachments":files, "createdAt":created}))
    })
}"#;

    let expected = r#"fn create() {
    transaction(|| {
        Ok(
            json!({
                "id": post,
                "body": body,
                "author": {
                    "id": uid,
                    "name": user.name
                },
                "likesCount": 0,
                "commentsCount": 0,
                "isLiked": false,
                "canDelete": true,
                "attachments": files,
                "createdAt": created
            })
        )
    })
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn wraps_macro_calls_at_the_configured_width() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let source = r#"fn check() {
    invalid!(attachment_ids=>crate::http::locale::validation_message(&user,"attachment_unavailable"));
}"#;

    let default = run(root, &[], source);
    assert!(default.lines().all(|line| line.len() <= 80), "{default}");
    assert_eq!(default, run(root, &[], &default));

    fs::write(root.join("orustfmt.json"), r#"{"maxWidth":120}"#).unwrap();
    let wide = run(root, &[], source);
    assert!(
        wide.contains(r#"validation_message(&user, "attachment_unavailable")"#)
    );
    assert!(wide.lines().any(|line| line.len() > 80));

    fs::write(
        root.join("orustfmt.json"),
        r#"{"maxWidth":48,"indentSize":2}"#,
    )
    .unwrap();

    let narrow = run(
        root,
        &[],
        r#"fn send(){custom!(key=>lookup(first_argument,second_argument,third_argument));}"#,
    );

    assert!(narrow.lines().all(|line| line.len() <= 48), "{narrow}");
    assert_eq!(narrow, run(root, &[], &narrow));
}

#[test]
fn wraps_long_json_values_without_splitting_literals() {
    let source = r#"fn send() {
    files.push(json!({"url": format!("/communities/{}/media/{}", community_identifier, attachment_identifier)}));
}"#;

    let result = formatted(source);
    assert!(result.lines().all(|line| line.len() <= 80), "{result}");
    assert!(result.contains(r#""/communities/{}/media/{}""#));
}

#[test]
fn leaves_skipped_long_calls_alone() {
    let source = r#"#[rustfmt::skip]
fn skip(){custom!(first_argument,second_argument,third_argument,fourth_argument,fifth_argument);}
"#;

    assert_eq!(formatted(source), source);
}

#[test]
fn separates_fallible_awaits_before_transactions_and_results() {
    let source = r#"async fn delete() {
    Site::access(&user, &site).await?;
    let uid = user.id;
    let post = str::ulid().to_string();
    let scope = Site::access(&user, &site).await?;
    db::transaction(async |_tx|{
        CommunityPost::scoped(&site, &post).delete().await?;
        Ok(())
    }).await?;
    Ok(Json(json!({"deletedPostId":post})))
}"#;

    let result = formatted(source);
    assert!(result.contains("await?;\n\n    let uid = user.id;\n    let post"));
    assert!(result.contains("await?;\n\n    db::transaction(async |_tx| {"));
    assert!(result.contains("await?;\n\n        Ok(())"));
    assert!(result.contains("await?;\n\n    Ok(Json("));
}

#[test]
fn uses_a_single_space_before_field_types() {
    let source = r#"pub struct Post {
    #[validate(max_length(10000))]
    body:           Option<String>,
    #[serde(default)]
    #[validate(max_items(10))]
    attachment_ids: Vec<String>,
}
"#;

    assert_eq!(
        formatted(source),
        source.replace("body:           ", "body: ")
    );
}

#[test]
fn separates_local_structs_before_their_attributes() {
    let source = r#"fn checkout() {
    let seller_mode = test_seller();
    let attempt = &checkout.attempt_id;
    let account = &checkout.account;
    #[derive(db::FromRow)]
    struct CheckoutData {
        secret: String,
        token: String,
        product_id: String,
        customer_name: String,
    }
}
"#;

    let expected = source.replace("account;\n", "account;\n\n");
    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_local_structs_from_following_bindings() {
    let source = r#"fn reviews() {
    #[derive(db::FromRow)]
    struct Rating {
        count: i64,
        average: Option<f64>,
    }
    let courses = CourseRecord::query()
        .filter(
            CourseRecord::product_id.eq(&product_id)
                & CourseRecord::deleted_at.is_null(),
        )
        .select_column(CourseRecord::id);
}
"#;

    let expected = source.replace("    }\n    let", "    }\n\n    let");
    assert_eq!(formatted(source), expected);
}

#[test]
fn indents_multiline_array_elements_without_an_inner_trailing_comma() {
    let source = r#"fn save() {
    CreatorSite::upsert(
        [row!(CreatorSite {
            id: site.to_string(),
            user_id: uid.to_string(),
            organization_id: Some(id.clone()),
            name: name,
            facebook_url: facebook,
            instagram_url: instagram,
            youtube_url: youtube,
            twitter_url: twitter,
        })],
        [CreatorSite::organization_id],
    );
}
"#;

    let expected = r#"fn save() {
    CreatorSite::upsert(
        [
            row!(CreatorSite {
                id: site.to_string(),
                user_id: uid.to_string(),
                organization_id: Some(id.clone()),
                name: name,
                facebook_url: facebook,
                instagram_url: instagram,
                youtube_url: youtube,
                twitter_url: twitter,
            })
        ],
        [CreatorSite::organization_id],
    );
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn expands_arrays_after_formatting_elements_and_keeps_short_arrays_inline() {
    let source = r#"fn build() {
    let rows = [json!({"id": first}), json!({"id": second})];
    let keys = [first, second];
}
"#;

    let expected = r#"fn build() {
    let rows = [
        json!({
            "id": first
        }),
        json!({
            "id": second
        }),
    ];

    let keys = [first, second];
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn indents_nested_arrays_after_expanding_a_single_element() {
    let source = r#"fn build() {
    let records = [[json!({"id": key})]];
    let keys = [key];
}
"#;

    let expected = r#"fn build() {
    let records = [
        [
            json!({
                "id": key
            })
        ]
    ];

    let keys = [key];
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn expands_json_arrays_of_objects() {
    let source = r#"fn checkout() {
    let payload = json!({
        "items": [{
            "id": product,
            "title": checkout.title.chars().take(256).collect::<String>(),
            "description": checkout.offer.chars().take(256).collect::<String>(),
            "quantity": 1,
            "currency_id": "BRL",
            "unit_price": number
        }],
        "tags": ["first", "second"]
    });
}"#;

    let expected = r#"fn checkout() {
    let payload = json!({
        "items": [
            {
                "id": product,
                "title": checkout.title.chars().take(256).collect::<String>(),
                "description": checkout.offer.chars().take(256).collect::<String>(),
                "quantity": 1,
                "currency_id": "BRL",
                "unit_price": number
            }
        ],
        "tags": ["first", "second"]
    });
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn expands_multiple_json_objects_and_keeps_trailing_comma() {
    let result = formatted(
        r#"fn send(){let entries = json!([{"id":first},{"id":second},]);}"#,
    );

    assert!(
        result.contains(
            r#"json!([
        {
            "id": first
        },
        {
            "id": second
        },
    ])"#
        ),
        "{result}"
    );
}

#[test]
fn expands_chains_with_json_closures_inside_json_fields() {
    let source = r#"fn checkout() {
    let payload = json!({
        "payment_methods": {
            "excluded_payment_types": exclusions.into_iter().map(
                |id|json!({"id":id})
            ).collect::<Vec<_>>()
        }
    });
}"#;

    let expected = r#"fn checkout() {
    let payload = json!({
        "payment_methods": {
            "excluded_payment_types": exclusions
                .into_iter()
                .map(
                    |id| json!({
                        "id": id
                    })
                )
                .collect::<Vec<_>>()
        }
    });
}
"#;

    assert_eq!(formatted(source), expected);
    let compact = source.replace(
        ".map(\n                |id|json!({\"id\":id})\n            )",
        ".map(|id|json!({\"id\":id}))",
    );

    assert_eq!(formatted(&compact), expected);
}

#[test]
fn separates_multiline_assignments_including_breaks_after_equals() {
    let source = r#"fn configure() {
    config.queue.add_connection(
        "database",
        DatabaseQueue::from_env(env)
            .table(table("DB_QUEUE_TABLE", "membree_jobs")),
    );
    config.queue.failed = DatabaseFailedJobs::from_env(env)
        .table(table("DB_QUEUE_FAILED_TABLE", "membree_failed_jobs"))
        .into();
    config.queue.batches.table =
        table("DB_QUEUE_BATCH_TABLE", "membree_job_batches");
    config.queue.batches.jobs_table =
        table("DB_QUEUE_BATCH_JOBS_TABLE", "membree_job_batch_jobs");
    config.ready = true;
    config.enabled = true;
}
"#;

    let expected = source
        .replace(";\n    config.queue.", ";\n\n    config.queue.")
        .replace(";\n    config.ready", ";\n\n    config.ready");

    assert_eq!(formatted(source), expected);
}

#[test]
fn spaces_arithmetic_in_indices_without_changing_string_keys() {
    let source = r#"fn update() {
    daily[(day-1) as usize]["users"] = json!(count);
    totals[week+1]["day-1"] = json!(value);
}
"#;

    let expected = r#"fn update() {
    daily[(day - 1) as usize]["users"] = json!(count);
    totals[week + 1]["day-1"] = json!(value);
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_expanded_json_assignments_from_surrounding_statements() {
    let source = r#"fn checkout() {
    let receipt = &checkout.return_url;
    payload["back_urls"] = json!({
        "success": format!("{receipt}?checkout=success"),
        "pending": format!("{receipt}?checkout=pending"),
        "failure": format!("{receipt}?checkout=cancelled"),
    });
    payload["active"] = json!(true);
    payload["extra"] = json!({});
}
"#;

    let expected = source
        .replace("return_url;\n", "return_url;\n\n")
        .replace("    });\n", "    });\n\n");

    assert_eq!(formatted(source), expected);
    let compact =
        formatted(r#"fn save(){prepare();payload["data"]=json!({"id":id});}"#);

    assert!(compact.contains("prepare();\n\n    payload"));
}

#[test]
fn spaces_braced_macros_without_changing_sql() {
    let source = r#"fn update() {
    query.update_values(
        db::values!{
            status:status,
            payment_method:method,
            external_payment_id:payment,
            external_checkout_id:db::raw!(
                "CASE WHEN status='requires_action' THEN COALESCE(external_checkout_id,external_payment_id) ELSE external_checkout_id END"
            )
        }
    );
    custom!(key=>fields!{status:status});
}
"#;

    let expected = source
        .replace(");\n    custom!", ");\n\n    custom!")
        .replace("!{", "! {")
        .replace("status:status", "status: status")
        .replace("payment_method:method", "payment_method: method")
        .replace(
            "external_payment_id:payment",
            "external_payment_id: payment",
        )
        .replace(
            "external_checkout_id:db::raw!",
            "external_checkout_id: db::raw!",
        );

    assert_eq!(formatted(source), expected);
}

#[test]
fn splits_method_chains_with_multiline_arguments() {
    let source = r#"fn migrate() {
    schema.create("orders", |table| {
        if enabled {
            table.index(["provider", "external_payment_id"]).name(
                "product_payment_attempts_provider_external_payment_id_index",
            );
        }
    });
}
"#;

    let expected = r#"fn migrate() {
    schema.create("orders", |table| {
        if enabled {
            table
                .index(["provider", "external_payment_id"])
                .name(
                    "product_payment_attempts_provider_external_payment_id_index",
                );
        }
    });
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn splits_chains_when_the_first_method_has_multiline_arguments() {
    let source = r#"fn configure() {
    table.index([
        "account_identifier",
        "external_payment_identifier",
        "provider_transaction_identifier",
    ]).unique();
    table.index(["provider"]).unique();
}
"#;

    let expected = r#"fn configure() {
    table
        .index([
            "account_identifier",
            "external_payment_identifier",
            "provider_transaction_identifier",
        ])
        .unique();

    table.index(["provider"]).unique();
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn splits_two_methods_with_a_multiline_closure() {
    let source = r#"fn checkout() {
    let id = pref["id"].as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 255
            && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    })?;
}
"#;

    let expected = r#"fn checkout() {
    let id = pref["id"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 255
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })?;
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn indents_nested_closure_chains_without_editing_raw_strings() {
    let source = r##"fn check() {
    groups.iter().any(|group| {
        group.entries.iter().any(|entry| {
            entry.active && entry.name == r#"first
second"#
        })
    })
}"##;

    let result = formatted(source);
    assert!(
        result.contains(
            "            group.entries\n                .iter()\n                .any(|entry| {\n                    entry.active"
        ),
        "{result}"
    );
    assert!(result.contains("first\nsecond"));
}

#[test]
fn separates_multiline_method_calls_from_following_short_calls() {
    let source = r#"fn configure() {
    Application::configure()
        .with_errors(|errors, _| {
            errors.dont_flash(
                ["access_token", "api_key", "client_secret", "webhook_secret"]
            );
            errors.respond(crate::http::locale::error_response);
            errors.report(log_error);
        })
        .build();
}
"#;

    let output = formatted(source);
    assert!(output.contains(
        ");

            errors.respond(crate::http::locale::error_response);
            errors.report(log_error);"
    ));
}

#[test]
fn separates_calls_expanded_by_the_formatter_before_leading_comments() {
    let source = r#"fn send() {
    deliver(json!({"id": key}));
    // Keep this with the next call.
    finish();
}
"#;

    let output = formatted(source);
    assert!(output.contains(
        "    );\n\n    // Keep this with the next call.\n    finish();"
    ));
}

#[test]
fn separates_standalone_methods_with_multiline_closures() {
    let source = r#"fn configure() {
    middleware.replace(laravel::cookie::EncryptCookies::except([
        "appearance",
        "sidebar_state",
    ]));
    middleware.web(|web| {
        web.append(crate::http::locale::localize);
        web.append(inertia::middleware(HandleInertiaRequests));
    });
}
"#;

    let expected = source.replace("]));\n", "]));\n\n");
    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_inline_method_closures_compact() {
    let source = r#"fn configure() {
    registry.clear();
    registry.add(|handler| handler.enable());
}
"#;

    assert_eq!(formatted(source), source);
}

#[test]
fn separates_standalone_chains_wrapped_by_rustfmt() {
    let source = r#"fn configure() {
    app.with_routing(|routing, config| {
        let origin = config.app.url.clone();
        routing
            .web(move |route| routes::web::routes(route, &origin))
            .health("/up");
    });
    let name = config.name.clone();
    router.get(name).enable();
}
"#;

    let expected = source
        .replace("clone();\n        routing", "clone();\n\n        routing")
        .replace("});\n    let name", "});\n\n    let name");

    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_chains_before_leading_comments() {
    let source = r#"fn register() {
    schedule
        .job(crate::http::handlers::reader::personalize::PrepareEbooks)
        .name("ebooks.personalize")
        .every_minute()
        .without_overlapping();
    // Offset the full scan from the bounded five-minute provider checks.
    schedule
        .call(|| async { super::sync_pending().await?.ensure_success() })
        .name("payments:sync-pending")
        .hourly_at(1)
        .on_one_runner()
        .without_overlapping();
}
"#;

    let expected = source.replace(";\n    //", ";\n\n    //");
    assert_eq!(formatted(source), expected);
}

#[test]
fn preserves_and_separates_multiline_local_imports() {
    let source = r#"fn lookup() {
    use super::organization::Organization;
    use laravel::{
        db,
        prelude::*,
    };
    let record = lookup_record();
}
"#;

    let expected = source
        .replace("Organization;\n", "Organization;\n\n")
        .replace("};\n", "};\n\n");

    assert_eq!(formatted(source), expected);
}

#[test]
fn preserves_vertical_imports_with_crlf_and_sorted_members() {
    let source = "use crate::config::Config;\r\nuse db::{\r\n    query,\r\n    col,\r\n};\r\n";
    let expected = "use crate::config::Config;\r\n\r\nuse db::{\r\n    col,\r\n    query,\r\n};\r\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_multiline_imports_in_files_and_inline_modules() {
    let source = r#"use crate::config::Config;
use laravel::{
    db,
    prelude::*,
};
use std::io;

mod nested {
    use crate::models::Product;
    // Shared database utilities.
    use laravel::{
        db,
        prelude::*,
    };
}
"#;

    let expected = source
        .replace("Config;\n", "Config;\n\n")
        .replace("};\nuse", "};\n\nuse")
        .replace("Product;\n", "Product;\n\n");

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_short_imports_compact_even_if_another_scope_expands_them() {
    let source = r#"use crate::settings::Settings;
use laravel::{db, prelude::*};

fn lookup() {
    use crate::models::Product;
    use laravel::{
        db,
        prelude::*,
    };
}
"#;

    let expected = source.replace("Product;\n", "Product;\n\n");
    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_local_imports_from_following_code() {
    let source = r#"fn lookup() {
    use crate::db::col;
    use crate::models::organization::Organization;
    let org = Organization::query().filter(
        col("organizations.id").eq(col("p.organization_id"))
            & Organization::deleted_at.is_null(),
    );
}
"#;

    let expected = source.replace("Organization;\n", "Organization;\n\n");
    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_local_imports_before_their_leading_comment() {
    let source = r#"fn lookup() {
    let prefix = gateway.session_prefix();
    // A buyer may close the Stripe tab without visiting the receipt. Bound the work per run.
    use crate::models::organization::Organization;
    use crate::models::payment::Payment;
}
"#;

    let expected = source.replace("prefix();\n", "prefix();\n\n");
    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_continue_from_preceding_statements() {
    let source = r#"fn process() {
    for result in results {
        match result {
            Err(error) if !cancel => {
                failure = Some(error);
                continue;
            }

            _ => {
                continue;
            }
        }
    }
}
"#;

    let expected = source.replace("Some(error);\n", "Some(error);\n\n");
    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_closure_calls_through_await_and_try() {
    let source = r#"async fn process() {
    for outcome in outcomes {
        if let Some(outcome) = outcome {
            let paid = matches!(outcome, Outcome::Paid { .. });
            db::transaction(async |tx| settle(tx, &payment, outcome).await)
                .await?;
            notify(paid);
        }
    }
}
"#;

    let expected = source
        .replace("});\n", "});\n\n")
        .replace(".await?;\n", ".await?;\n\n");

    assert_eq!(formatted(source), expected);
}

#[test]
fn uses_one_space_before_local_struct_field_types() {
    let source = r#"fn access() {
    #[derive(db::FromRow)]
    struct AccessWindow {
        starts_at:            laravel::time::Timestamp,
        access_duration_days: Option<i32>,
    }
}
"#;

    let expected = source.replace("starts_at:            ", "starts_at: ");
    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_standalone_fallible_awaits_from_bindings() {
    let source = r#"async fn refund() {
    let product = path.product;
    let order = path.related.or_abort(404)?;
    access::authorize(&user, &product).await?;
}

async fn publish() {
    let topic = config.topic;
    let message = encode(topic)?;
    // Send the prepared message.
    queue.send(message).await?;
}

async fn fetch() {
    let key = config.key;
    let entry = cache.get(key).await?;
}
"#;

    let expected = source
        .replace("404)?;\n", "404)?;\n\n")
        .replace("encode(topic)?;\n", "encode(topic)?;\n\n");

    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_block_tail_expressions_from_prior_statements() {
    let source = r#"fn update() {
    let changed = before != events.len();
    Ok((events, changed))
}

fn reject() {
    let error = error_message();
    Err(error)
}

fn count() {
    let total = entries.len();
    total
}

fn process() {
    let value = read();
    send(value);
}

fn empty() {
    Ok(())
}
"#;

    let expected = source
        .replace("events.len();\n", "events.len();\n\n")
        .replace("error_message();\n", "error_message();\n\n")
        .replace("entries.len();\n", "entries.len();\n\n");

    assert_eq!(formatted(source), expected);
}

#[test]
fn splits_fallible_two_method_bindings_before_the_next_statement() {
    let source = r#"fn lookup() {
    let code = plan["code"].as_str().or_abort(500)?;
    let existing = products
        .iter()
        .find(|product| product["metadata"]["platform_billing_plan"] == code);
}
"#;

    let expected = r#"fn lookup() {
    let code = plan["code"]
        .as_str()
        .or_abort(500)?;

    let existing = products
        .iter()
        .find(|product| product["metadata"]["platform_billing_plan"] == code);
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_short_bindings_compact_around_a_fallible_chain() {
    let source = r#"fn load() {
    let input = read()?;
    let count = input.trim().parse::<usize>()?;
    let name = input.trim().to_owned();
    let next = read()?;
}
"#;

    let expected = source.replace(
        "input.trim().parse::<usize>()?;",
        "input\n        .trim()\n        .parse::<usize>()?;\n",
    );

    assert_eq!(formatted(source), expected);
}

#[test]
fn splits_fallible_chains_in_typed_bindings_and_reassignments() {
    let source = r#"fn load() {
    let session: Session = response.json().ok()?;
    let url = url::Url::parse(&session.url).ok()?;
    state.count = input.trim().parse::<usize>()?;
    state.label = input.trim().to_owned();
    state.url = url::Url::parse(&session.url).ok()?;
}
"#;

    let expected = r#"fn load() {
    let session: Session = response
        .json()
        .ok()?;

    let url = url::Url::parse(&session.url).ok()?;

    state.count = input
        .trim()
        .parse::<usize>()?;

    state.label = input.trim().to_owned();
    state.url = url::Url::parse(&session.url).ok()?;
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn expands_a_multiline_tuple_as_one_method_argument() {
    let source = r#"fn load() {
    let modules = CourseModule::for_course(id)
        .order_by(CourseModule::position.asc())
        .order_by(CourseModule::id.asc())
        .select_column(CourseModule::id)
        .add_select(
            (CourseModule::parent_id,CourseModule::title,CourseModule::description,CourseModule::position,
            db::raw!(
                "COALESCE(release_mode,CASE WHEN parent_id IS NULL THEN 'immediate' ELSE 'inherit' END)"
            ).alias(
                "release_mode"
            ),
            CourseModule::release_delay_days,CourseModule::release_at,thumbnail.alias(
                "thumbnail_id"
            ))
        )
        .get::<Module>().await?;
}
"#;

    let expected = r#"fn load() {
    let modules = CourseModule::for_course(id)
        .order_by(CourseModule::position.asc())
        .order_by(CourseModule::id.asc())
        .select_column(CourseModule::id)
        .add_select((
            CourseModule::parent_id,
            CourseModule::title,
            CourseModule::description,
            CourseModule::position,
            db::raw!(
                "COALESCE(release_mode,CASE WHEN parent_id IS NULL THEN 'immediate' ELSE 'inherit' END)"
            ).alias("release_mode"),
            CourseModule::release_delay_days,
            CourseModule::release_at,
            thumbnail.alias("thumbnail_id"),
        ))
        .get::<Module>()
        .await?;
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_short_tuples_and_singletons_compact() {
    let source = "fn submit() {
    send((first, second));
    send((only,));
    send(());
}
";

    assert_eq!(formatted(source), source);
}

#[test]
fn separates_match_arms_inside_macro_fields() {
    let source = r#"async fn shared() {
    Ok(props! {
        notifications => match user.as_ref() {
            Some(user)=>handlers::notifications::inbox(user).await?,
            None=>serde_json::Value::Null
        },
        label => "Some(user)=>value"
    })
}
"#;

    let expected = r#"async fn shared() {
    Ok(props! {
        notifications => match user.as_ref() {
            Some(user) => handlers::notifications::inbox(user).await?,

            None => serde_json::Value::Null
        },
        label => "Some(user)=>value"
    })
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn formats_matches_in_nested_macro_groups_and_map_arrows() {
    let source = r#"fn show() {
    panel! {
        first=>widget!(match mode{1|2=>small,_=>large}),
        second=>match state {
            Some(entry) if ready=>entry,
            // No current entry.
            _=>fallback
        }
    }
}
"#;

    let expected = r#"fn show() {
    panel! {
        first => widget!(match mode {
            1 | 2 => small,

            _ => large
        }),
        second => match state {
            Some(entry) if ready => entry,

            // No current entry.
            _ => fallback
        }
    }
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn indents_compact_nested_matches_relative_to_the_expanded_arm() {
    let source = r#"fn show() {
    panel! {
        payload => match item{Some(entry)=>match entry.kind{1=>small,_=>large},None=>empty}
    }
}
"#;

    let expected = r#"fn show() {
    panel! {
        payload => match item {
            Some(entry) => match entry.kind {
                1 => small,

                _ => large
            },

            None => empty
        }
    }
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn preserves_match_arm_spacing_when_aligning_json_fields() {
    let source = r#"fn show() {
    let body = json!({"status":match code{1=>true,_=>false}});
}
"#;

    let expected = r#"fn show() {
    let body = json!({
        "status": match code {
            1 => true,

            _ => false
        }
    });
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn separates_braced_macro_arguments_and_spaces_field_values() {
    let source = r#"fn cancel() {
    query.update_values(db::values! {
        status:"canceled",
        ended_at:col("current_period_ends_at"),
        cancel_at_period_end:false,
        provider_event_at:now
    });
}
"#;

    let expected = r#"fn cancel() {
    query.update_values(
        db::values! {
            status: "canceled",
            ended_at: col("current_period_ends_at"),
            cancel_at_period_end: false,
            provider_event_at: now
        }
    );
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn expands_json_inside_mapped_fields_with_shorthand() {
    let source = r#"fn page() {
    render("index", props! {
        products,
        filters=>json!({"type":kind.raw, "status":status.raw}),
        organization=>links(&organization)
    });
}
"#;

    let expected = r#"fn page() {
    render(
        "index",
        props! {
            products,
            filters => json!({
                "type": kind.raw,
                "status": status.raw
            }),
            organization => links(&organization)
        },
    );
}
"#;

    assert_eq!(formatted(source), expected);
}

#[test]
fn reflows_an_awaited_call_when_macro_fields_move_to_new_lines() {
    let source = r#"async fn update() {
    db::transaction(async |connection| {
        if enabled {
            asset().update_values(
                db::values! {deletion_attempts:db::raw!("deletion_attempts+1"),
                deletion_last_attempt_at:db::raw!("CURRENT_TIMESTAMP"),
                    deletion_claimed_until:db::raw!(
                        "CURRENT_TIMESTAMP+INTERVAL '15 minutes'"
                    )
                }
            ).await?;
        }
    }).await
}"#;

    let result = formatted(source);
    assert!(result.contains("deletion_attempts: db::raw!"));
}

#[test]
fn formats_mapped_fields_in_other_macros_without_changing_paths_or_strings() {
    let source = r#"fn show() {
    view! {
        title,
        data=>serde_json::json!({"caption":"a:b=>c","active":true}),
        state=>crate::State::Ready
    }
}"#;

    let result = formatted(source);
    assert!(result.contains(
        "data => serde_json::json!({\n            \"caption\": \"a:b=>c\","
    ));
    assert!(result.contains("state => crate::State::Ready"));
}

#[test]
fn separates_declarations_and_spaces_json_comparisons() {
    let output = formatted(
        r#"#[derive(Clone)]
struct Comment { id: String }
impl Comment {
    fn payload(self) -> Value {
        json!({"canDelete": moderator || self.id==viewer.id.to_string(), "other": {"visible": count!=0}})
    }
}
async fn access() {}
mod nested {
    struct Record;
    // Keep this with the implementation.
    impl Record {}
    #[test]
    fn check() {}
}"#,
    );

    assert!(output.contains("}\n\nimpl Comment"));
    assert!(output.contains("}\n\nasync fn access"));
    assert!(output.contains("moderator || self.id == viewer.id.to_string()"));
    assert!(output.contains(r#""visible": count != 0"#));
    assert!(output.contains("struct Record;\n\n    // Keep this"));
    assert!(output.contains("impl Record {}\n\n    #[test]\n    fn check"));
}

#[test]
fn spaces_comparisons_in_rust_and_macro_expressions() {
    let output = formatted(
        r#"fn compare() {
    let allowed = actual==expected && count!=0;
    checks! {
        equal: actual==expected,
        different: actual!=expected,
        lower: actual<expected,
        higher: actual>expected,
        minimum: actual>=expected,
        maximum: actual<=expected
    }
    rules!(active => allowed && count>0);
    outer!(nested!{valid: values.iter().any(|entry| entry.id==target)});
    report!{lookup::<Vec<u8>>()!=None, "keep==this", count<<2}
    #[rustfmt::skip]
    report!{left==right}
    let present = matches!(entry, Some(value) if value>=threshold);
    let data = json!({"valid": test(count<=limit)});
}"#,
    );

    for operator in ["==", "!=", "<", ">", ">=", "<="] {
        assert!(
            output.contains(&format!("actual {operator} expected")),
            "{output}"
        );
    }

    for fragment in [
        "actual == expected && count != 0",
        "allowed && count > 0",
        "entry.id == target",
        "lookup::<Vec<u8>>() != None",
        "test(count <= limit)",
        "report!{left==right}",
        "value >= threshold",
        "count<<2",
        r#""keep==this""#,
    ] {
        assert!(output.contains(fragment), "{output}");
    }
}
