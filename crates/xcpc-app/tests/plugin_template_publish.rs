#[test]
fn phase7a_plugin_template_render_eject_missing_and_frozen_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let ws_root = dir.path().join("ws");
    let ws = xcpc_storage::init_workspace(&ws_root).unwrap();
    ws.create_problem("a-plus-b", "A + B").unwrap();
    ws.write(
        "problems/a-plus-b/statement.md",
        b"Given $a$ and $b$, output $a+b$.\n\n## Input\nTwo integers.\n\n## Output\nOne integer.\n",
    )
    .unwrap();
    ws.write("problems/a-plus-b/samples/01.in", b"1 2\n")
        .unwrap();
    ws.write("problems/a-plus-b/samples/01.ans", b"3\n")
        .unwrap();

    // Create a mock template plugin directory with a helper module + SVG asset.
    let plugin_root = dir.path().join("plugin-pack");
    std::fs::create_dir_all(plugin_root.join("templates")).unwrap();
    std::fs::create_dir_all(plugin_root.join("assets")).unwrap();
    std::fs::write(
        plugin_root.join("assets/logo.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#0B6989"/></svg>"##,
    )
    .unwrap();
    std::fs::write(
        plugin_root.join("templates/helper.typ"),
        "#let badge() = image(\"../assets/logo.svg\", height: 10pt)\n",
    )
    .unwrap();
    std::fs::write(
        plugin_root.join("templates/ec.typ"),
        r##"
#import "/templates/defaults.typ": section, samples, subsection, runin
#import "/xcpc/fonts.typ": lm-roman-10, cjk-song
#import "./helper.typ": badge

#let schema = (
  kind: "statement",
  name: (zh: "EC 模板", en: "EC Template"),
  fields: (
    (key: "show-logo", label: "Logo", type: "bool", scope: "book", default: true),
  ),
)

#let render(doc) = {
  set page(paper: "a4")
  set text(font: (lm-roman-10, cjk-song), size: 10pt)
  show math.equation: set text(font: "Latin Modern Math")
  for p in doc.problems {
    [#metadata((label: p.label)) <xcpc-problem>]
    badge()
    [= #p.title]
    p.body
  }
}
"##,
    )
    .unwrap();

    let mount = xcpc_engine::PluginMount {
        plugin_id: "icpc-pack".into(),
        plugin_name: "ICPC Pack".into(),
        version: "1.0.0".into(),
        root: plugin_root.clone(),
        font_dirs: Vec::new(),
        templates: vec![xcpc_engine::PluginTemplateEntry {
            id: "ec".into(),
            entry: "templates/ec.typ".into(),
            kind: Some(xcpc_domain::TemplateKind::Statement),
            name: Some("ICPC EC".into()),
            description: Some("EC Layout".into()),
        }],
    };

    let mut engine = xcpc_app::publish::engine(&ws, &xcpc_engine::FontOptions::from_env());
    engine.set_plugin_mounts(vec![mount]);

    // 1. Discovery lists plugin template with Plugin source.
    let templates = xcpc_app::publish::list_templates(&ws, &engine);
    let found = templates
        .iter()
        .find(|t| t.id == "plugin:icpc-pack/ec")
        .expect("plugin template listed");
    assert_eq!(
        found.source,
        xcpc_domain::TemplateSource::Plugin {
            plugin_id: "icpc-pack".into(),
            plugin_name: "ICPC Pack".into(),
            template_id: "ec".into(),
        }
    );
    assert!(found.schema.fields.iter().any(|f| f.key == "show-logo"));

    // 2. Compose contest using plugin template & compile cleanly.
    ws.write(
        "contests/round1/contest.toml",
        b"name = \"Round 1\"\nlanguage = \"english\"\ntemplate = \"plugin:icpc-pack/ec\"\n\n[[problem]]\nid = \"a-plus-b\"\nlabel = \"A\"\n",
    )
    .unwrap();
    let (compiled, _doc, report) = xcpc_app::publish::check(
        &ws,
        &mut engine,
        &xcpc_app::publish::Target::Contest("round1".into()),
        xcpc_app::publish::Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(report.ok, "compile diagnostics: {:?}", report.diagnostics);
    assert!(compiled.is_some());

    // 3. Eject copies bundle + wrapper into workspace templates/, compiling without any plugin mount.
    let (ejected_id, ejected_rel) =
        xcpc_app::publish::eject_plugin_template(&ws, &engine, "icpc-pack", "ec", Some("ec-local"))
            .unwrap();
    assert_eq!(ejected_id, "ec-local");
    assert_eq!(ejected_rel, "templates/ec-local.typ");
    assert!(ws_root.join("templates/ec-local.typ").is_file());
    assert!(ws_root.join("templates/ec-local/assets/logo.svg").is_file());

    // 4. Freeze contest archives plugin template bundle into snapshot/template/, then unmounting
    //    the plugin still allows frozen contest to compile cleanly offline!
    let frozen = xcpc_app::publish::freeze_contest(&ws, &mut engine, "round1").unwrap();
    assert!(
        frozen.frozen,
        "freeze report: {:?}",
        frozen.report.diagnostics
    );
    assert!(
        ws_root
            .join("contests/round1/snapshot/template/templates/ec.typ")
            .is_file()
    );
    assert!(
        ws_root
            .join("contests/round1/snapshot/template/assets/logo.svg")
            .is_file()
    );

    // Unmount all plugins -> frozen contest STILL compiles!
    engine.set_plugin_mounts(Vec::new());
    let (frozen_compiled, _, frozen_report) = xcpc_app::publish::check(
        &ws,
        &mut engine,
        &xcpc_app::publish::Target::Contest("round1".into()),
        xcpc_app::publish::Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        frozen_report.ok,
        "frozen offline report: {:?}",
        frozen_report.diagnostics
    );
    assert!(frozen_compiled.is_some());

    // And ejected template compiles cleanly with zero plugins mounted!
    let (ejected_compiled, _, ejected_report) = xcpc_app::publish::check_with_template(
        &ws,
        &mut engine,
        &xcpc_app::publish::Target::Problem("a-plus-b".into()),
        xcpc_app::publish::Kind::Statements,
        None,
        None,
        Some("ec-local"),
    )
    .unwrap();
    assert!(
        ejected_report.ok,
        "ejected report: {:?}",
        ejected_report.diagnostics
    );
    assert!(ejected_compiled.is_some());

    // 5. Missing plugin template emits PLUGIN_TEMPLATE_NOT_FOUND.
    let (missing_compiled, _, missing_report) = xcpc_app::publish::check_with_template(
        &ws,
        &mut engine,
        &xcpc_app::publish::Target::Problem("a-plus-b".into()),
        xcpc_app::publish::Kind::Statements,
        None,
        None,
        Some("plugin:icpc-pack/ec"),
    )
    .unwrap();
    assert!(!missing_report.ok);
    assert!(missing_compiled.is_none());
    assert!(
        missing_report
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(xcpc_app::publish::PLUGIN_TEMPLATE_NOT_FOUND))
    );
}

#[test]
fn editorial_template_kind_precedence_and_frozen_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let ws_root = dir.path().join("ws");
    let ws = xcpc_storage::init_workspace(&ws_root).unwrap();
    ws.create_problem("a-plus-b", "A + B Problem").unwrap();
    ws.write(
        "problems/a-plus-b/statement.md",
        b"Given $a, b$, output $a+b$.\n",
    )
    .unwrap();
    ws.write("problems/a-plus-b/samples/01.in", b"1 2\n")
        .unwrap();
    ws.write("problems/a-plus-b/samples/01.ans", b"3\n")
        .unwrap();
    ws.write(
        "problems/a-plus-b/editorial.md",
        b"## Statement\n\nAdd $a$ and $b$.\n\n## Complexity\n\n$O(1)$ time.\n",
    )
    .unwrap();

    // Create an editorial-only plugin template.
    let plugin_root = dir.path().join("plugins/editorial-slides");
    std::fs::create_dir_all(plugin_root.join("templates")).unwrap();
    std::fs::write(
        plugin_root.join("templates/slides.typ"),
        r##"#import "/xcpc/fonts.typ": cjk-hei, lm-sans-10

#let schema = (
  kind: "editorial",
  name: (zh: "题解演示", en: "Editorial Slides"),
  fields: (
    (key: "accent", label: "Accent", type: "color", scope: "book", default: "#0B6989"),
  ),
)

#let render(doc) = {
  set page(width: 16cm, height: 9cm, margin: 1cm)
  set text(font: (lm-sans-10, cjk-hei), size: 11pt)
  show math.equation: set text(font: "Latin Modern Math")
  for p in doc.problems {
    [#metadata((label: p.label)) <xcpc-tutorial>]
    [= #p.title]
    p.body
  }
}
"##,
    )
    .unwrap();

    let mount = xcpc_engine::PluginMount {
        plugin_id: "editorial-slides".into(),
        plugin_name: "Editorial Slides".into(),
        version: "0.1.0".into(),
        root: plugin_root,
        font_dirs: Vec::new(),
        templates: vec![xcpc_engine::PluginTemplateEntry {
            id: "slides".into(),
            entry: "templates/slides.typ".into(),
            kind: Some(xcpc_domain::TemplateKind::Editorial),
            name: Some("Editorial Slides".into()),
            description: Some("Slide deck editorial layout".into()),
        }],
    };

    let mut engine = xcpc_app::publish::engine(&ws, &xcpc_engine::FontOptions::from_env());
    engine.set_plugin_mounts(vec![mount]);

    // 1. TemplateKind::Editorial stays isolated from Statement-only listing.
    let stmt_only = xcpc_app::publish::list_templates_by_kind(
        &ws,
        &engine,
        xcpc_domain::TemplateKind::Statement,
    );
    assert!(
        !stmt_only
            .iter()
            .any(|t| t.id == "plugin:editorial-slides/slides")
    );
    let ed_only = xcpc_app::publish::list_templates_by_kind(
        &ws,
        &engine,
        xcpc_domain::TemplateKind::Editorial,
    );
    assert!(
        ed_only
            .iter()
            .any(|t| t.id == "plugin:editorial-slides/slides")
    );
    let both = xcpc_app::publish::list_statement_and_editorial_templates(&ws, &engine);
    assert!(both.iter().any(|t| t.id == "olymp-classic"));
    assert!(
        both.iter()
            .any(|t| t.id == "plugin:editorial-slides/slides")
    );

    // 2. Contest with statement template = olymp-classic and editorial-template = plugin:...
    ws.write(
        "contests/round1/contest.toml",
        b"name = \"Round 1\"\nlanguage = \"english\"\ntemplate = \"olymp-classic\"\neditorial-template = \"plugin:editorial-slides/slides\"\n\n[[problem]]\nid = \"a-plus-b\"\nlabel = \"A\"\n",
    )
    .unwrap();

    let (stmt_compiled, stmt_doc, stmt_report) = xcpc_app::publish::check(
        &ws,
        &mut engine,
        &xcpc_app::publish::Target::Contest("round1".into()),
        xcpc_app::publish::Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        stmt_report.ok,
        "stmt diagnostics: {:?}",
        stmt_report.diagnostics
    );
    assert!(stmt_compiled.is_some());
    assert!(
        stmt_doc
            .expect("stmt doc")
            .source
            .contains("/templates/olymp-classic.typ")
    );

    let (ed_compiled, ed_doc, ed_report) = xcpc_app::publish::check(
        &ws,
        &mut engine,
        &xcpc_app::publish::Target::Contest("round1".into()),
        xcpc_app::publish::Kind::Editorial,
        None,
        None,
    )
    .unwrap();
    assert!(ed_report.ok, "ed diagnostics: {:?}", ed_report.diagnostics);
    assert!(ed_compiled.is_some());
    assert!(
        ed_doc
            .expect("ed doc")
            .source
            .contains("/plugins/editorial-slides/templates/slides.typ")
    );

    // 3. Freeze archives both statement template and distinct editorial plugin template!
    let frozen = xcpc_app::publish::freeze_contest(&ws, &mut engine, "round1").unwrap();
    assert!(
        frozen.frozen,
        "freeze report: {:?}",
        frozen.report.diagnostics
    );
    assert!(
        ws_root
            .join("contests/round1/snapshot/editorial-template.toml")
            .is_file()
    );
    assert!(
        ws_root
            .join("contests/round1/snapshot/editorial-template/templates/slides.typ")
            .is_file()
    );

    // Unmount all plugins -> frozen contest editorial STILL compiles offline!
    engine.set_plugin_mounts(Vec::new());
    let (frozen_ed, frozen_ed_doc, frozen_ed_report) = xcpc_app::publish::check(
        &ws,
        &mut engine,
        &xcpc_app::publish::Target::Contest("round1".into()),
        xcpc_app::publish::Kind::Editorial,
        None,
        None,
    )
    .unwrap();
    assert!(
        frozen_ed_report.ok,
        "frozen editorial report: {:?}",
        frozen_ed_report.diagnostics
    );
    assert!(frozen_ed.is_some());
    assert!(
        frozen_ed_doc
            .expect("frozen ed doc")
            .source
            .contains("/contests/round1/snapshot/editorial-template/templates/slides.typ")
    );
}
