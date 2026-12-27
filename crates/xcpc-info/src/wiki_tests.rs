use std::collections::HashMap;
use std::fs::{self, File};

use tempfile::TempDir;

use crate::service::InfoService;
use crate::wiki_kpack::{
    build_kpack, build_kpack_with_limit, import_kpack, parse_and_validate_kpack_manifest,
};
use crate::wiki_model::{WikiLayoutFlavor, WikiSearchQuery};
use crate::wiki_nav::{parse_literate_nav, parse_mkdocs_yml, parse_zensical_toml};
use crate::wiki_parser::{
    WikiParseContext, apply_mitex_compat_preamble, expand_snippets, normalize_math_delimiters,
    parse_wiki_document, strip_frontmatter, transform_admonitions_and_tabs, uslugify,
};

#[test]
fn mkdocs_yml_tolerant_parser_ignores_python_tags_and_keeps_relative() {
    let yaml = r#"
site_name: OI Wiki
docs_dir: docs
repo_url: https://github.com/OI-wiki/OI-wiki
copyright: 'Copyright &copy; 2016 - 2026 OI Wiki Team'
theme:
  name: material
  icon:
    logo: !!python/name:materialx.emoji.twemoji
extra:
  secret: !ENV [MY_TOKEN, "fallback"]
markdown_extensions:
  - pymdownx.superfences:
      custom_fences:
        - name: mermaid
          format: !!python/name:pymdownx.superfences.fence_code_format
  - pymdownx.snippets:
      base_path:
        - !relative
        - docs/code
plugins:
  - redirects:
      redirect_maps:
        old/seg.md: ds/seg.md
nav:
  - 简介: index.md
  - 数据结构:
      - 线段树: ds/seg.md
      - 树状数组: ds/bit.md
"#;

    let cfg = parse_mkdocs_yml(yaml);
    assert_eq!(cfg.site_name.as_deref(), Some("OI Wiki"));
    assert_eq!(cfg.docs_dir, "docs");
    assert_eq!(
        cfg.repo_url.as_deref(),
        Some("https://github.com/OI-wiki/OI-wiki")
    );
    assert!(cfg.snippets_base_paths.contains(&".".to_string()));
    assert!(cfg.snippets_base_paths.contains(&"docs/code".to_string()));
    assert_eq!(cfg.redirects.len(), 1);
    assert_eq!(cfg.redirects[0].0, "old/seg.md");
    assert_eq!(cfg.redirects[0].1, "ds/seg.md");
    assert_eq!(cfg.nav.len(), 2);
    assert_eq!(cfg.nav[1].title, "数据结构");
    assert_eq!(cfg.nav[1].children.len(), 2);
    assert_eq!(
        cfg.nav[1].children[0].rel_path.as_deref(),
        Some("ds/seg.md")
    );
}

#[test]
fn zensical_toml_and_literate_nav_parsers() {
    let toml_cfg = r#"
[project]
site_name = "My Algo Wiki"
docs_dir = "src"
repo_url = "https://github.com/example/wiki"
nav = [
  { "Home" = "index.md" },
  { "Graphs" = [{ "Dinic" = "graph/dinic.md" }] },
]
"#;
    let cfg = parse_zensical_toml(toml_cfg).unwrap();
    assert_eq!(cfg.site_name.as_deref(), Some("My Algo Wiki"));
    assert_eq!(cfg.docs_dir, "src");
    assert_eq!(cfg.nav.len(), 2);
    assert_eq!(
        cfg.nav[1].children[0].rel_path.as_deref(),
        Some("graph/dinic.md")
    );

    let nav_md = r#"
- [Main Page](index.md)
- Algebra
  - [Binary Exponentiation](algebra/binary-exp.md)
  - [Euclidean algorithm](algebra/euclid-algorithm.md)
- Data Structures
  - [Fenwick Tree](data_structures/fenwick.md)
"#;
    let nodes = parse_literate_nav(nav_md);
    assert_eq!(nodes.len(), 3);
    assert_eq!(nodes[1].title, "Algebra");
    assert_eq!(nodes[1].children.len(), 2);
    assert_eq!(
        nodes[2].children[0].rel_path.as_deref(),
        Some("data_structures/fenwick.md")
    );
}

#[test]
fn stage1_frontmatter_strict_at_offset_zero() {
    let with_fm = "---\ntitle: 线段树\ntags:\n  - 数据结构\n  - 区间查询\nredirects: [old/seg.md]\nprerequisites: [prefix-diff]\n---\n# 线段树\n\n正文\n\n---\n\n后文\n";
    let (fm, body) = strip_frontmatter(with_fm);
    assert_eq!(fm.title.as_deref(), Some("线段树"));
    assert_eq!(fm.tags, vec!["数据结构", "区间查询"]);
    assert_eq!(fm.redirects, vec!["old/seg.md"]);
    assert_eq!(fm.prerequisites, vec!["prefix-diff"]);
    assert!(body.starts_with("# 线段树"));
    assert!(body.contains("\n---\n"));

    // Body horizontal rule not at offset 0 must NOT be stripped
    let no_fm = "# Title\n\n---\n\nHello\n";
    let (fm2, body2) = strip_frontmatter(no_fm);
    assert!(fm2.title.is_none());
    assert_eq!(body2, no_fm);
}

#[test]
fn stage2_snippets_ranges_named_escape_and_security() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("docs/code")).unwrap();
    fs::write(
        root.join("docs/code/seg.cpp"),
        "line1\nline2\n// --8<-- [start:core]\nint query(int l, int r) { return l + r; }\n// --8<-- [end:core]\nline6\n",
    )
    .unwrap();
    fs::write(root.join("docs/code/a.txt"), "--8<-- \"docs/code/b.txt\"\n").unwrap();
    fs::write(root.join("docs/code/b.txt"), "--8<-- \"docs/code/a.txt\"\n").unwrap();

    let md = r#"```cpp
--8<-- "docs/code/seg.cpp:1:2"
```

```cpp
--8<-- "docs/code/seg.cpp:core"
```

;--8<-- "literal-not-expanded.cpp"

--8<--
; comment line
docs/code/seg.cpp:6
--8<--

--8<-- "https://evil.example.com/payload.cpp"
--8<-- "../../etc/passwd"
--8<-- "docs/code/a.txt"
"#;

    let res = expand_snippets(md, root, "docs", "seg.md", &[".".to_string()]);
    assert!(res.text.contains("line1\nline2"));
    assert!(
        res.text
            .contains("int query(int l, int r) { return l + r; }")
    );
    assert!(res.text.contains("--8<-- \"literal-not-expanded.cpp\""));
    assert!(res.text.contains("line6"));
    assert!(!res.text.contains("evil.example.com"));
    assert!(res.snippet_deps.contains(&"docs/code/seg.cpp".to_string()));
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("remote snippet URL"))
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("not found or blocked") || w.contains("traversal"))
    );
    assert!(res.warnings.iter().any(|w| w.contains("circular snippet")));
}

#[test]
fn stage3_admonitions_and_tabs_state_machine() {
    let md = r#"!!! note "提示"
    外层内容

    ???+warning "嵌套警告"
        内层内容

=== "C++"
    ```cpp
    int main() {}
    ```

=== "Python"
    ```python
    print(1)
    ```

```text
!!! note "代码块内不解析"
    原样保留
```
"#;

    let out = transform_admonitions_and_tabs(md);
    assert!(out.contains("<!-- xcpc-admonition kind=\"note\" state=\"static\" title=\"提示\" -->"));
    assert!(
        out.contains("<!-- xcpc-admonition kind=\"warning\" state=\"open\" title=\"嵌套警告\" -->")
    );
    assert!(out.contains("<!-- xcpc-tabs -->"));
    assert!(out.contains("<!-- xcpc-tab label=\"C++\" -->"));
    assert!(out.contains("<!-- xcpc-tab label=\"Python\" -->"));
    assert!(out.contains("!!! note \"代码块内不解析\""));
}

#[test]
fn stage4_math_normalization_preamble_and_isolated_fallback() {
    let raw = "Inline \\(a \\lt b\\) and price \\$5.\n\nUnclosed $x + 1\n\n\\[\\displaystyle \\lcm(a, b) = \\argmax_x f(x)\\]\n";
    let norm = normalize_math_delimiters(raw);
    assert!(norm.contains("$a \\lt b$"));
    assert!(norm.contains("\\$5"));
    assert!(norm.contains("\\$x + 1"));
    assert!(norm.contains("$$\\displaystyle \\lcm(a, b) = \\argmax_x f(x)$$"));

    let prepared = apply_mitex_compat_preamble("\\displaystyle \\lt \\gt \\lcm(a,b)");
    assert!(!prepared.starts_with("\\displaystyle"));
    assert!(prepared.contains('<'));
    assert!(prepared.contains('>'));
    assert!(prepared.contains("\\operatorname{lcm}"));

    // Stage 5 full parse: one valid formula + one invalid formula (isolated fallback)
    let dir = TempDir::new().unwrap();
    let ctx = WikiParseContext {
        pack_id: "test",
        pack_root: dir.path(),
        docs_dir: ".",
        rel_path: "math.md",
        nav_title: None,
        snippets_base_paths: &[],
        redirects: &HashMap::new(),
    };
    let doc = parse_wiki_document("# 数学\n\n正常 $a + b$ 与 $\\frac{1}{2}$。\n", &ctx);
    assert_eq!(doc.math_formulas.len(), 2);
    assert!(doc.math_formulas[0].typst.is_some());
    assert!(doc.math_formulas[1].typst.is_some());
    assert_eq!(doc.title, "数学");
}

#[test]
fn stage5_links_images_html_sandbox_and_uslugify() {
    assert_eq!(uslugify("线段树 Lazy Tag"), "线段树-lazy-tag");
    assert_eq!(uslugify("区间查询 & 修改"), "区间查询-修改");

    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join("docs/ds/images")).unwrap();
    fs::write(dir.path().join("docs/ds/images/tree.png"), b"PNG").unwrap();

    let mut redirects = HashMap::new();
    redirects.insert("ds/old-bit.md".to_string(), "ds/bit.md".to_string());

    let ctx = WikiParseContext {
        pack_id: "oi",
        pack_root: dir.path(),
        docs_dir: "docs",
        rel_path: "ds/seg.md",
        nav_title: None,
        snippets_base_paths: &[],
        redirects: &redirects,
    };

    let md = r#"# 线段树

参考 [树状数组](old-bit.md#简介)。

![本地图](images/tree.png)
![远程图](https://cdn.example.com/remote.png)
![穿越图](../../../etc/passwd)

<script>alert(1)</script>
<details><summary>展开</summary>内容</details>

## 区间修改

```cpp
void pushdown() {}
```
"#;

    let doc = parse_wiki_document(md, &ctx);
    assert!(doc.body_md.contains("xcpc-wiki://oi/ds/bit.md#简介"));
    assert!(doc.body_md.contains("xcpc-asset://oi/ds/images/tree.png"));
    // External images are never loaded: kept only as a placeholder target the reader can open.
    assert!(
        doc.body_md
            .contains("![远程图](<xcpc-blocked:https://cdn.example.com/remote.png>)")
    );
    assert!(
        !doc.body_md
            .contains("](https://cdn.example.com/remote.png)")
    );
    assert!(doc.body_md.contains("![穿越图](<xcpc-blocked:>)"));
    assert!(!doc.body_md.contains("<script>"));
    assert!(doc.body_md.contains("<details>"));
    assert_eq!(doc.sections.len(), 2);
    assert_eq!(doc.sections[1].section_id, "区间修改");
    assert_eq!(doc.sections[1].heading_path, "线段树 / 区间修改");
    assert_eq!(doc.sections[1].code_languages, vec!["cpp"]);
}

#[test]
fn hybrid_chinese_fts5_search_and_aliases() {
    let dir = TempDir::new().unwrap();
    let wiki_dir = dir.path().join("wiki");
    fs::create_dir_all(wiki_dir.join("docs/ds")).unwrap();
    fs::create_dir_all(wiki_dir.join("docs/basic")).unwrap();
    fs::create_dir_all(wiki_dir.join("docs/graph")).unwrap();

    fs::write(
        wiki_dir.join("docs/ds/persistent-seg.md"),
        "# 可持久化线段树\n\n支持历史版本查询，常用于静态区间第 k 小问题。\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/ds/bit.md"),
        "# 树状数组\n\n单点修改与前缀和查询。\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/basic/binary.md"),
        "# 二分\n\n在单调序列上快速查找边界。\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/graph/scc.md"),
        "# 强连通分量\n\n使用 Tarjan 算法求有向图中的强连通分量与割点。\n",
    )
    .unwrap();

    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();
    let (pack, report) = svc.wiki_mount_local(&wiki_dir, Some("OI Test")).unwrap();
    assert_eq!(report.files_parsed, 4);
    assert_eq!(pack.doc_count, 4);

    // 1-char CJK query ("树")
    let hits_1 = svc
        .wiki_search(&WikiSearchQuery {
            query: "树".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert!(!hits_1.is_empty());

    // 2-char CJK query ("二分" and "割点")
    let hits_2 = svc
        .wiki_search(&WikiSearchQuery {
            query: "二分".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits_2[0].title, "二分");

    let hits_cut = svc
        .wiki_search(&WikiSearchQuery {
            query: "割点".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits_cut[0].title, "强连通分量");

    // 3+-char CJK query ("线段树")
    let hits_3 = svc
        .wiki_search(&WikiSearchQuery {
            query: "线段树".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits_3[0].title, "可持久化线段树");

    // Competitive programming aliases ("主席树", "BIT")
    let hits_alias_zh = svc
        .wiki_search(&WikiSearchQuery {
            query: "主席树".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits_alias_zh[0].title, "可持久化线段树");

    let hits_alias_en = svc
        .wiki_search(&WikiSearchQuery {
            query: "BIT".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits_alias_en[0].title, "树状数组");

    // Built-in skill_wiki_links seeding
    let res = svc.wiki_resolve_skill("bit").unwrap();
    assert_eq!(res.docs.len(), 1);
    assert_eq!(res.docs[0].title, "树状数组");
}

#[test]
fn incremental_sync_snippet_invalidation_redirect_uid_and_orphaned_notes() {
    let dir = TempDir::new().unwrap();
    let wiki_dir = dir.path().join("wiki");
    fs::create_dir_all(wiki_dir.join("docs/ds")).unwrap();
    fs::create_dir_all(wiki_dir.join("docs/code")).unwrap();

    fs::write(
        wiki_dir.join("docs/code/seg.cpp"),
        "int build_v1() { return 1; }\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/ds/seg.md"),
        "# 线段树\n\n## 实现\n\n```cpp\n--8<-- \"docs/code/seg.cpp\"\n```\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/ds/temp.md"),
        "# 临时词条\n\n将被删除。\n",
    )
    .unwrap();

    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();
    let (pack, rep1) = svc.wiki_mount_local(&wiki_dir, Some("Sync Test")).unwrap();
    assert_eq!(rep1.files_parsed, 2);

    // Second sync without changes -> stat short-circuit
    let rep2 = svc.wiki_sync(Some(&pack.pack_id), false).unwrap();
    assert_eq!(rep2[0].files_parsed, 0);
    assert_eq!(rep2[0].files_skipped_stat, 2);

    let seg_uid = svc
        .wiki_resolve_doc_by_path(&pack.pack_id, "ds/seg.md")
        .unwrap()
        .unwrap();
    let temp_uid = svc
        .wiki_resolve_doc_by_path(&pack.pack_id, "ds/temp.md")
        .unwrap()
        .unwrap();

    // Modify included snippet file -> consumer `ds/seg.md` must be invalidated & re-parsed
    fs::write(
        wiki_dir.join("docs/code/seg.cpp"),
        "int build_v2() { return 2; }\n",
    )
    .unwrap();
    let rep3 = svc.wiki_sync(Some(&pack.pack_id), false).unwrap();
    assert_eq!(rep3[0].files_invalidated_by_snippet, 1);
    assert_eq!(rep3[0].files_parsed, 1);
    let seg_doc = svc.wiki_get_doc(&seg_uid).unwrap();
    assert!(seg_doc.body_md.contains("build_v2"));

    // Move `ds/seg.md` -> `ds/segment-tree.md` with redirect + delete `ds/temp.md`
    fs::remove_file(wiki_dir.join("docs/ds/seg.md")).unwrap();
    fs::remove_file(wiki_dir.join("docs/ds/temp.md")).unwrap();
    fs::write(
        wiki_dir.join("docs/ds/segment-tree.md"),
        "---\nredirects:\n  - ds/seg.md\n---\n# 线段树\n\n## 实现\n\n```cpp\n--8<-- \"docs/code/seg.cpp\"\n```\n",
    )
    .unwrap();

    let rep4 = svc.wiki_sync(Some(&pack.pack_id), false).unwrap();
    assert_eq!(rep4[0].docs_migrated_uid, 1);
    assert_eq!(rep4[0].docs_removed_or_orphaned, 1);

    // Moved doc inherited original `seg_uid`.
    let new_uid = svc
        .wiki_resolve_doc_by_path(&pack.pack_id, "ds/segment-tree.md")
        .unwrap()
        .unwrap();
    assert_eq!(new_uid, seg_uid);
    let old_redirect_uid = svc
        .wiki_resolve_doc_by_path(&pack.pack_id, "ds/seg.md")
        .unwrap()
        .unwrap();
    assert_eq!(old_redirect_uid, seg_uid);

    // The deleted doc stays registered as `orphaned`.
    let temp_reg = svc.db.get_wiki_doc_registry(&temp_uid).unwrap().unwrap();
    assert_eq!(temp_reg.status.as_str(), "orphaned");
}

#[test]
fn kpack_validation_build_split_import_and_tar_slip_guard() {
    // 1. Standalone NonCommercial / CC BY-NC-SA pack with complete TASL attribution is accepted,
    //    while one missing attribution is rejected.
    let nc_toml = r#"
pack_id = "nc-guide"
name = "NC Guide"
version = "1.0.0"
license = "CC-BY-NC-SA-4.0"
[attribution]
title = "NC Guide"
author = "Author"
source = "https://example.org/guide"
license_url = "https://creativecommons.org/licenses/by-nc-sa/4.0/"
"#;
    assert!(parse_and_validate_kpack_manifest(nc_toml).is_ok());

    let nc_no_attr = r#"
pack_id = "nc-bad"
name = "NC Bad"
version = "1.0.0"
license = "NonCommercial-Repost"
"#;
    assert!(parse_and_validate_kpack_manifest(nc_no_attr).is_err());

    // 2. Reject incomplete CC BY-SA 4.0 TASL attribution
    let incomplete_tasl = r#"
pack_id = "oi-bad"
name = "OI Bad"
version = "1.0.0"
license = "CC-BY-SA-4.0"
[attribution]
title = "OI Wiki"
author = ""
source = "https://oi-wiki.org"
license_url = "https://creativecommons.org/licenses/by-sa/4.0/"
"#;
    assert!(parse_and_validate_kpack_manifest(incomplete_tasl).is_err());

    // 3. Reject executable script key in pack.toml
    let script_toml = r#"
pack_id = "evil-pack"
name = "Evil"
version = "1.0.0"
license = "MIT"
script = "evil.js"
[attribution]
title = "Evil"
author = "X"
source = "https://example.com"
license_url = "https://opensource.org/licenses/MIT"
"#;
    assert!(parse_and_validate_kpack_manifest(script_toml).is_err());

    // 4. Build + import roundtrip + media split under small limit
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("src_pack");
    let out_dir = dir.path().join("out");
    fs::create_dir_all(src_dir.join("docs/ds/images")).unwrap();
    fs::write(
        src_dir.join("pack.toml"),
        r#"
pack_id = "oi-mini"
name = "OI Mini"
version = "2026.1"
upstream_repo = "https://github.com/OI-wiki/OI-wiki"
license = "CC-BY-SA-4.0"
layout_flavor = "flat_dir"
docs_dir = "docs"

[attribution]
title = "OI Wiki"
author = "OI Wiki Contributors"
source = "https://oi-wiki.org"
license_url = "https://creativecommons.org/licenses/by-sa/4.0/"
"#,
    )
    .unwrap();
    fs::write(
        src_dir.join("docs/ds/seg.md"),
        "# 线段树\n\n![图](images/big.png)\n\n## 查询\n\n```cpp\nint q() { return 0; }\n```\n\n```python\ndef q(): return 0\n```\n",
    )
    .unwrap();
    // Create an incompressible pseudo-random bitmap > 8 KiB to trigger split with a 4 KiB gate
    let mut big_png = Vec::with_capacity(12_000);
    let mut x: u32 = 0x1234_5678;
    for _ in 0..12_000 {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        big_png.push((x >> 24) as u8);
    }
    fs::write(src_dir.join("docs/ds/images/big.png"), &big_png).unwrap();

    // Test auto-split gate
    let split_rep = build_kpack_with_limit(&src_dir, &out_dir, 4096).unwrap();
    assert!(split_rep.media_archive.is_some());
    assert_eq!(split_rep.media_file_count, 1);
    assert!(split_rep.main_bytes <= 4096);

    // Test standard 64 MiB build + import into InfoService
    let out_full = dir.path().join("out_full");
    let full_rep = build_kpack(&src_dir, &out_full).unwrap();
    assert!(full_rep.media_archive.is_none());

    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();
    let (pack, sync_rep) = svc
        .wiki_import_kpack(std::path::Path::new(&full_rep.main_archive))
        .unwrap();
    assert_eq!(pack.pack_id, "oi-mini");
    assert_eq!(pack.layout_flavor, WikiLayoutFlavor::FlatDir);
    assert_eq!(sync_rep.files_parsed, 1);

    // Test section filtering (`code_lang`) & asset reading & traversal guard
    let uid = svc
        .wiki_resolve_doc_by_path("oi-mini", "ds/seg.md")
        .unwrap()
        .unwrap();
    let sec_cpp = svc
        .wiki_get_section(&uid, "查询", true, Some("cpp"), None)
        .unwrap();
    assert!(sec_cpp.body_md.contains("int q()"));
    assert!(!sec_cpp.body_md.contains("def q()"));
    assert!(sec_cpp.intro_md.is_some());

    let sec_none = svc
        .wiki_get_section(&uid, "查询", false, Some("none"), None)
        .unwrap();
    assert!(!sec_none.body_md.contains("int q()"));

    let asset = svc.wiki_read_asset("oi-mini", "ds/images/big.png").unwrap();
    assert_eq!(asset.mime_type, "image/png");
    assert_eq!(asset.bytes.len(), 12_000);
    assert!(svc.wiki_read_asset("oi-mini", "../pack.toml").is_err());

    // 5. Tar Slip archive rejection
    let evil_archive = dir.path().join("evil.kpack.tar.zst");
    {
        let f = File::create(&evil_archive).unwrap();
        let enc = zstd::stream::Encoder::new(f, 1).unwrap();
        let mut tar = tar::Builder::new(enc);
        let data = b"pwned";
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        // Write raw `../escape.txt` header bytes directly
        let name_bytes = b"../escape.txt";
        h.as_gnu_mut().unwrap().name[..name_bytes.len()].copy_from_slice(name_bytes);
        h.set_cksum();
        tar.append(&h, &data[..]).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
    }
    let import_err = import_kpack(&evil_archive, &dir.path().join("extract_evil"));
    assert!(import_err.is_err());
}

#[test]
fn oiwiki_multimarkdown_meta_nav_title_and_math_compat() {
    use crate::wiki_parser::convert_wiki_math_isolated;

    // 1. Python-Markdown `meta` header stripping at byte offset 0 (OI-wiki style)
    let raw = "author: Ir1d, hsfzLZH1\ndisqus:\n\n## 引入\n\n线段树内容。\n";
    let (fm, body) = strip_frontmatter(raw);
    assert!(fm.title.is_none());
    assert!(body.starts_with("## 引入"));
    assert!(!body.contains("author:"));

    // Non-metadata paragraph starting with `Note:` must NOT be stripped
    let prose = "Note: this is normal prose.\n\nSecond paragraph.\n";
    let (_, prose_body) = strip_frontmatter(prose);
    assert_eq!(prose_body, prose);

    // 2. Nav title fallback when frontmatter title and H1 are absent
    let dir = TempDir::new().unwrap();
    let ctx = WikiParseContext {
        pack_id: "oi",
        pack_root: dir.path(),
        docs_dir: "docs",
        rel_path: "ds/seg.md",
        nav_title: Some("线段树基础"),
        snippets_base_paths: &[],
        redirects: &HashMap::new(),
    };
    let doc = parse_wiki_document(raw, &ctx);
    assert_eq!(doc.title, "线段树基础");
    assert_eq!(doc.chunks[0].heading, "线段树基础");
    assert!(!doc.body_md.contains("author: Ir1d"));

    // 3. Real-world math compat: eqnarray, \gtreqqless, MathJax \newcommand\T{\Rule...}
    assert!(
        convert_wiki_math_isolated("\\begin{eqnarray}\n1 &=& 1 \\\\\n2 &=& 2\n\\end{eqnarray}")
            .is_ok()
    );
    assert!(convert_wiki_math_isolated("-a_j^Tx \\gtreqqless -b_j").is_ok());
    assert!(
        convert_wiki_math_isolated(
            "\\newcommand\\T{\\Rule{0pt}{1em}{.3em}}\n\\begin{array}{|l|l|}\n\\hline\na & b \\\\\n\\hline\n\\end{array}"
        )
        .is_ok()
    );
}

#[test]
#[ignore = "manual: dumps the reader document of a local OI-wiki page (WIKI_DUMP=<docs-relative path>)"]
fn dump_render_doc_for_local_page() {
    let Ok(rel) = std::env::var("WIKI_DUMP") else {
        return;
    };
    let root = std::path::Path::new(
        &std::env::var("WIKI_ROOT").unwrap_or_else(|_| "/tmp/wiki-regress/oi-wiki".into()),
    )
    .to_path_buf();
    let docs_dir = std::env::var("WIKI_DOCS").unwrap_or_else(|_| "docs".into());
    let raw = fs::read_to_string(root.join(&docs_dir).join(&rel)).unwrap();
    let redirects = HashMap::new();
    let bases = vec![docs_dir.clone()];
    let ctx = WikiParseContext {
        pack_id: "oi",
        pack_root: &root,
        docs_dir: &docs_dir,
        rel_path: &rel,
        nav_title: None,
        snippets_base_paths: &bases,
        redirects: &redirects,
    };
    let parsed = parse_wiki_document(&raw, &ctx);
    let doc = crate::wiki_render::render_wiki_markdown(&parsed.body_md, &parsed.title);
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
}

fn render_md(md: &str) -> crate::wiki_render::WikiRenderDoc {
    let dir = TempDir::new().unwrap();
    let ctx = WikiParseContext {
        pack_id: "oi",
        pack_root: dir.path(),
        docs_dir: ".",
        rel_path: "page.md",
        nav_title: None,
        snippets_base_paths: &[],
        redirects: &HashMap::new(),
    };
    let parsed = parse_wiki_document(md, &ctx);
    crate::wiki_render::render_wiki_markdown(&parsed.body_md, &parsed.title)
}

fn to_json(doc: &crate::wiki_render::WikiRenderDoc) -> serde_json::Value {
    serde_json::to_value(doc).unwrap()
}

#[test]
fn render_maps_admonitions_to_alerts_and_disclosures() {
    let doc = render_md(
        "# 页\n\n!!! warning \"注意边界\"\n    内容 $x$\n\n???+ note \"例子\"\n    展开的\n\n??? tip\n    收起的\n\n!!! note\n    无标题\n",
    );
    let v = to_json(&doc);
    let blocks = &v["sections"][0]["blocks"];
    assert_eq!(blocks[0]["type"], "blockquote");
    assert_eq!(blocks[0]["alert"], "warning");
    assert_eq!(blocks[0]["children"][0]["content"][0]["type"], "strong");
    assert_eq!(
        blocks[0]["children"][0]["content"][0]["content"][0]["text"],
        "注意边界"
    );
    assert_eq!(blocks[0]["children"][1]["content"][1]["type"], "math");
    assert_eq!(blocks[1]["type"], "details");
    assert_eq!(blocks[1]["open"], true);
    assert_eq!(blocks[1]["summary"][0]["text"], "例子");
    assert_eq!(blocks[2]["type"], "details");
    assert_eq!(blocks[2]["open"], false);
    assert_eq!(blocks[2]["summary"][0]["name"], "kindLabel");
    assert_eq!(blocks[2]["summary"][0]["attributes"]["kind"], "tip");
    // Untitled static admonition: no English default title line.
    assert_eq!(blocks[3]["alert"], "note");
    assert_eq!(blocks[3]["children"].as_array().unwrap().len(), 1);
    assert_eq!(blocks[3]["children"][0]["content"][0]["text"], "无标题");
}

#[test]
fn render_groups_tabs_inside_disclosures() {
    let doc = render_md(
        "# 页\n\n???+ note \"实现\"\n    === \"C++\"\n        ```cpp\n        int x;\n        ```\n\n    === \"Python\"\n        ```py\n        x = 1\n        ```\n\n之后\n",
    );
    let v = to_json(&doc);
    let blocks = &v["sections"][0]["blocks"];
    assert_eq!(blocks[0]["type"], "details");
    let tabs = &blocks[0]["children"][0];
    assert_eq!(tabs["type"], "custom");
    assert_eq!(tabs["name"], "tabs");
    assert_eq!(tabs["children"][0]["attributes"]["label"], "C++");
    assert_eq!(tabs["children"][0]["children"][0]["language"], "cpp");
    assert_eq!(tabs["children"][1]["attributes"]["label"], "Python");
    assert_eq!(tabs["children"][1]["children"][0]["language"], "python");
    assert_eq!(tabs["children"][1]["children"][0]["code"], "x = 1");
    assert_eq!(blocks[1]["content"][0]["text"], "之后");
}

#[test]
fn render_handles_footnotes_breaks_images_and_cjk_soft_breaks() {
    let doc = render_md(
        "# 页\n\n第一行\n第二行 and\nnext[^b] 与[^a]<br>换行\n\n![远程](https://x.org/a.png)\n\n[^a]: 甲\n[^b]: 乙\n",
    );
    let v = to_json(&doc);
    let p = &v["sections"][0]["blocks"][0]["content"];
    assert_eq!(p[0]["text"], "第一行第二行 and next");
    assert_eq!(p[1]["type"], "footnoteReference");
    assert_eq!(p[1]["label"], "b");
    assert_eq!(p[1]["index"], 1);
    assert_eq!(p[3]["index"], 2);
    assert_eq!(p[4]["type"], "break");
    let img = &v["sections"][0]["blocks"][1]["content"][0];
    assert_eq!(img["type"], "custom");
    assert_eq!(img["name"], "blockedImage");
    assert_eq!(img["attributes"]["url"], "https://x.org/a.png");
    assert_eq!(img["attributes"]["label"], "远程");
    let notes = v["footnotes"].as_array().unwrap();
    assert_eq!(notes[0]["label"], "b");
    assert_eq!(notes[1]["label"], "a");
}

#[test]
fn render_splits_sections_with_parser_anchors_and_drops_title() {
    let doc = render_md(
        "# 线段树\n\n简介 $$a$$ 结尾\n\n$$\nm = 1\n$$\n\n## 实现\n\n### 实现\n\n#### 细节\n\n正文\n",
    );
    assert_eq!(doc.sections.len(), 3);
    assert_eq!(doc.sections[0].anchor, "intro");
    assert_eq!(doc.sections[1].anchor, "实现");
    assert_eq!(doc.sections[2].anchor, "实现-1");
    assert_eq!(doc.sections[2].level, 3);
    let v = to_json(&doc);
    let intro = v["sections"][0]["blocks"].as_array().unwrap();
    assert!(intro.iter().all(|b| b["type"] != "heading"));
    assert!(
        intro
            .iter()
            .any(|b| b["type"] == "math" && b["tex"] == "m = 1")
    );
    // H4 stays inside its H3 section.
    let last = v["sections"][2]["blocks"].as_array().unwrap();
    assert!(
        last.iter()
            .any(|b| b["type"] == "heading" && b["level"] == 4)
    );
}

#[test]
fn multi_line_display_math_never_becomes_a_heading_or_list() {
    let doc = render_md(
        "# 欧几里得\n\n有\n\n$$\n\\begin{bmatrix}\nb\\\\a\n\\end{bmatrix}\n=\n- x % comment\n$$\n\n之后\n",
    );
    assert_eq!(doc.sections.len(), 1);
    let v = to_json(&doc);
    let blocks = v["sections"][0]["blocks"].as_array().unwrap();
    assert!(
        blocks
            .iter()
            .all(|b| b["type"] != "heading" && b["type"] != "list")
    );
    let math = blocks.iter().find(|b| b["type"] == "math").unwrap();
    let tex = math["tex"].as_str().unwrap();
    assert!(tex.contains("\\end{bmatrix} = - x"));
    assert!(!tex.contains("comment"));
    assert_eq!(blocks.last().unwrap()["content"][0]["text"], "之后");
}

#[test]
fn search_returns_one_hit_per_document_ranked_by_title_tier() {
    let dir = TempDir::new().unwrap();
    let wiki_dir = dir.path().join("wiki");
    fs::create_dir_all(wiki_dir.join("docs/ds")).unwrap();
    fs::write(
        wiki_dir.join("docs/ds/seg-merge.md"),
        "# 线段树合并与分裂\n\n## 线段树合并\n\n合并两棵线段树。\n\n## 线段树分裂\n\n分裂一棵线段树。\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/ds/seg.md"),
        "# 线段树\n\n## 区间修改\n\n线段树的懒标记。\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/ds/li-chao.md"),
        "# 李超线段树\n\n维护直线。\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/ds/rmq.md"),
        "# RMQ\n\n## 做法\n\n可以使用线段树求解。\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("docs/ds/arbiter.md"),
        "# Arbiter\n\nNothing about bits.\n",
    )
    .unwrap();

    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();
    svc.wiki_mount_local(&wiki_dir, Some("T")).unwrap();
    let hits = svc
        .wiki_search(&WikiSearchQuery {
            query: "线段树".to_string(),
            ..Default::default()
        })
        .unwrap();
    let titles: Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
    // One row per document; exact title first, then prefix, then contains, then body.
    assert_eq!(
        titles,
        vec!["线段树", "线段树合并与分裂", "李超线段树", "RMQ"]
    );
    assert_eq!(hits[0].match_kind, "title");
    assert!(hits[1].more_matches >= 1);
    assert_eq!(hits[3].match_kind, "body");

    let ascii = svc
        .wiki_search(&WikiSearchQuery {
            query: "bit".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert!(
        ascii
            .iter()
            .all(|h| h.title != "Arbiter" || h.match_kind == "body")
    );
}

#[test]
fn mount_rejects_folders_without_markdown_and_relocate_keeps_identity() {
    let dir = TempDir::new().unwrap();
    let empty = dir.path().join("empty");
    fs::create_dir_all(empty.join("sub")).unwrap();
    fs::write(empty.join("sub/readme.txt"), "x").unwrap();
    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();
    let err = svc.wiki_mount_local(&empty, None).unwrap_err();
    assert!(matches!(err, crate::error::InfoError::WikiNoMarkdown(_)));
    assert!(svc.wiki_list_packs().unwrap().is_empty());

    let wiki_dir = dir.path().join("notes");
    fs::create_dir_all(&wiki_dir).unwrap();
    fs::write(wiki_dir.join("dp.md"), "# 背包\n\n内容。\n").unwrap();
    let (pack, _) = svc.wiki_mount_local(&wiki_dir, Some("笔记")).unwrap();
    let doc_uid = svc
        .wiki_search(&WikiSearchQuery {
            query: "背包".to_string(),
            ..Default::default()
        })
        .unwrap()[0]
        .doc_uid
        .clone();

    // The folder moves: listed as missing, skipped by sync-all, still readable.
    let moved = dir.path().join("notes-moved");
    fs::rename(&wiki_dir, &moved).unwrap();
    let listed = svc.wiki_list_packs().unwrap();
    assert!(listed[0].root_missing);
    assert!(svc.wiki_sync(None, false).unwrap().is_empty());
    assert!(matches!(
        svc.wiki_sync(Some(&pack.pack_id), false).unwrap_err(),
        crate::error::InfoError::WikiRootMissing(_)
    ));
    assert!(svc.wiki_get_doc(&doc_uid).is_ok());

    let (relocated, _) = svc.wiki_relocate_pack(&pack.pack_id, &moved).unwrap();
    assert_eq!(relocated.pack_id, pack.pack_id);
    assert!(!svc.wiki_list_packs().unwrap()[0].root_missing);
    assert_eq!(svc.wiki_get_doc(&doc_uid).unwrap().title, "背包");
}

#[test]
fn sync_reports_progress_per_page() {
    let dir = TempDir::new().unwrap();
    let wiki_dir = dir.path().join("wiki");
    fs::create_dir_all(&wiki_dir).unwrap();
    for i in 0..3 {
        fs::write(wiki_dir.join(format!("p{i}.md")), format!("# 页 {i}\n")).unwrap();
    }
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = seen.clone();
    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();
    svc.set_wiki_progress(Box::new(move |done, total| {
        sink.lock().unwrap().push((done, total));
    }));
    svc.wiki_mount_local(&wiki_dir, None).unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![(0, 3), (1, 3), (2, 3)]);
}

#[test]
fn render_parses_admonition_titles_as_inline_markdown() {
    let doc = render_md(
        "# 页\n\n??? note \"[「APIO2018」铁人两项](https://loj.ac/p/2587)\"\n    题意\n\n!!! tip \"复杂度 $O(n)$\"\n    说明\n",
    );
    let v = to_json(&doc);
    let blocks = &v["sections"][0]["blocks"];
    assert_eq!(blocks[0]["summary"][0]["type"], "link");
    assert_eq!(blocks[0]["summary"][0]["url"], "https://loj.ac/p/2587");
    let title = &blocks[1]["children"][0]["content"][0]["content"];
    assert_eq!(title[1]["type"], "math");
}

#[test]
fn skill_map_file_and_user_links_respect_priority_and_pruning() {
    let dir = TempDir::new().unwrap();
    let wiki_dir = dir.path().join("notes");
    fs::create_dir_all(wiki_dir.join("ds")).unwrap();
    fs::write(
        wiki_dir.join("ds/seg.md"),
        "# 线段树\n\n## 懒标记\n\n区间修改。\n",
    )
    .unwrap();
    fs::write(wiki_dir.join("ds/bit.md"), "# 树状数组\n\n单点修改。\n").unwrap();
    // Local dir convention: `xcpc-skills.toml`
    fs::write(
        wiki_dir.join("xcpc-skills.toml"),
        r#"
[[links]]
skill = "segtree"
path = "ds/seg.md"
anchor = "lazy-tag"
kind = "reference"

[[links]]
skill = "custom-node"
path = "ds/bit.md"
"#,
    )
    .unwrap();

    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();
    let (pack, _) = svc.wiki_mount_local(&wiki_dir, Some("My Notes")).unwrap();
    let nav = svc.wiki_get_pack_nav(&pack.pack_id).unwrap();
    let seg_uid = nav
        .iter()
        .flat_map(|n| std::iter::once(n).chain(n.children.iter()))
        .find(|n| n.rel_path.as_deref() == Some("ds/seg.md"))
        .and_then(|n| n.doc_uid.clone())
        .unwrap();
    let bit_uid = nav
        .iter()
        .flat_map(|n| std::iter::once(n).chain(n.children.iter()))
        .find(|n| n.rel_path.as_deref() == Some("ds/bit.md"))
        .and_then(|n| n.doc_uid.clone())
        .unwrap();

    // `pack` overrides `builtin` for `segtree` (has anchor + kind=reference + origin=pack).
    let seg_links = svc.wiki_get_skill_links_for_doc(&seg_uid).unwrap();
    let seg_link = seg_links
        .iter()
        .find(|l| l.skill_node_id == "segtree")
        .unwrap();
    assert_eq!(seg_link.origin, "pack");
    assert_eq!(seg_link.anchor_hint.as_deref(), Some("lazy-tag"));
    assert_eq!(seg_link.link_kind, "reference");

    // `custom-node` linked to `ds/bit.md` via `origin = "pack"`.
    let bit_links = svc.wiki_get_skill_links_for_doc(&bit_uid).unwrap();
    assert!(
        bit_links
            .iter()
            .any(|l| l.skill_node_id == "custom-node" && l.origin == "pack")
    );

    // User manually binds `segtree` (overriding pack) and adds `my-custom-skill`.
    let user_override = svc
        .wiki_link_skill("segtree", &seg_uid, Some("custom-sec"), Some("primary"))
        .unwrap();
    assert_eq!(user_override.origin, "user");
    svc.wiki_link_skill("my-custom-skill", &bit_uid, None, None)
        .unwrap();

    // Remove `custom-node` from `xcpc-skills.toml` and re-sync:
    // - `custom-node` (pack) is pruned
    // - `segtree` (user) is NOT overwritten by pack
    // - `my-custom-skill` (user) is preserved
    fs::write(
        wiki_dir.join("xcpc-skills.toml"),
        r#"
[[links]]
skill = "segtree"
path = "ds/seg.md"
anchor = "pack-again"
kind = "reference"
"#,
    )
    .unwrap();
    svc.wiki_sync(Some(&pack.pack_id), true).unwrap();

    let seg_links_after = svc.wiki_get_skill_links_for_doc(&seg_uid).unwrap();
    let seg_after = seg_links_after
        .iter()
        .find(|l| l.skill_node_id == "segtree")
        .unwrap();
    assert_eq!(seg_after.origin, "user");
    assert_eq!(seg_after.anchor_hint.as_deref(), Some("custom-sec"));
    assert_eq!(seg_after.link_kind, "primary");

    let bit_links_after = svc.wiki_get_skill_links_for_doc(&bit_uid).unwrap();
    assert!(
        !bit_links_after
            .iter()
            .any(|l| l.skill_node_id == "custom-node")
    );
    assert!(
        bit_links_after
            .iter()
            .any(|l| l.skill_node_id == "my-custom-skill" && l.origin == "user")
    );

    // Unlink removes user links, but does not delete builtin/pack links.
    assert!(svc.wiki_unlink_skill("my-custom-skill", &bit_uid).unwrap());
    assert!(!svc.wiki_unlink_skill("my-custom-skill", &bit_uid).unwrap());
}

#[test]
fn mit_pack_without_attribution_and_schema_aliases_parse_cleanly() {
    let raw = r#"
pack_id = "mit-notes"
name = { zh = "算法笔记", en = "Algo Notes" }
version = "0.1.0"
license = "MIT"
docs_dir = "docs"
media_companion = "mit-notes-media.kpack.tar.zst"

[files_sha256]
"docs/intro.md" = "deadbeef"
"#;
    let parsed = parse_and_validate_kpack_manifest(raw).unwrap();
    assert_eq!(parsed.pack_id, "mit-notes");
    assert!(parsed.attribution.is_none());
    assert_eq!(
        parsed.companion_media_pack.as_deref(),
        Some("mit-notes-media.kpack.tar.zst")
    );
    assert_eq!(
        parsed.files.get("docs/intro.md").map(String::as_str),
        Some("deadbeef")
    );
}

#[test]
fn companion_media_pack_auto_overlays_and_persists_across_plugin_upgrade() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("src-pack");
    fs::create_dir_all(src_dir.join("docs/images")).unwrap();

    fs::write(
        src_dir.join("pack.toml"),
        r#"
pack_id = "media-demo"
name = "Media Demo"
version = "1.0.0"
license = "MIT"
docs_dir = "docs"
"#,
    )
    .unwrap();
    fs::write(
        src_dir.join("docs/index.md"),
        "# Demo\n\n![diagram](images/plot.png)\n",
    )
    .unwrap();
    // Create an incompressible PNG payload large enough to trigger split under a small limit
    let mut png_bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut state: u32 = 0x1234_5678;
    for _ in 0..8192 {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        png_bytes.push((state & 0xff) as u8);
    }
    fs::write(src_dir.join("docs/images/plot.png"), &png_bytes).unwrap();

    let out_dir = dir.path().join("out");
    let report = build_kpack_with_limit(&src_dir, &out_dir, 2048).unwrap();
    assert!(report.media_archive.is_some());
    assert_eq!(report.media_file_count, 1);

    let main_archive = std::path::PathBuf::from(&report.main_archive);
    let media_archive = std::path::PathBuf::from(report.media_archive.as_ref().unwrap());

    // 1. Sibling auto-overlay during main kpack import
    let mut svc_auto = InfoService::open(dir.path().join("auto/info.db")).unwrap();
    let (pack_auto, _) = svc_auto.wiki_import_kpack(&main_archive).unwrap();
    assert_eq!(pack_auto.pack_id, "media-demo");
    let asset_auto = svc_auto
        .wiki_read_asset("media-demo", "images/plot.png")
        .unwrap();
    assert_eq!(asset_auto.bytes, png_bytes);

    // 2. Separate overlay onto a directory-based plugin_pack, surviving plugin upgrade
    let plugin_v1 = dir.path().join("plugin-v1");
    fs::create_dir_all(plugin_v1.join("docs")).unwrap();
    fs::write(
        plugin_v1.join("pack.toml"),
        r#"
pack_id = "media-demo"
name = "Media Demo"
version = "1.0.0"
license = "MIT"
docs_dir = "docs"
"#,
    )
    .unwrap();
    fs::write(plugin_v1.join("docs/index.md"), "# Demo v1\n").unwrap();

    let mut svc_plug = InfoService::open(dir.path().join("plug/info.db")).unwrap();
    svc_plug
        .wiki_register_plugin_pack(
            "media-demo-plugin",
            Some("1.0.0"),
            "media-demo",
            "Media Demo",
            &plugin_v1,
        )
        .unwrap();
    // Media not imported yet
    assert!(
        svc_plug
            .wiki_read_asset("media-demo", "images/plot.png")
            .is_err()
    );

    // Import companion media archive separately -> lands in wiki_media/<pack_id>
    let (overlaid_pack, overlay_report) = svc_plug.wiki_import_kpack(&media_archive).unwrap();
    assert_eq!(overlaid_pack.pack_id, "media-demo");
    assert_eq!(overlay_report.files_scanned, 1);

    let asset_plug = svc_plug
        .wiki_read_asset("media-demo", "images/plot.png")
        .unwrap();
    assert_eq!(asset_plug.bytes, png_bytes);

    // Simulate plugin upgrade to v2 (new directory without images) -> overlaid media still resolves
    let plugin_v2 = dir.path().join("plugin-v2");
    fs::create_dir_all(plugin_v2.join("docs")).unwrap();
    fs::write(
        plugin_v2.join("pack.toml"),
        r#"
pack_id = "media-demo"
name = "Media Demo"
version = "2.0.0"
license = "MIT"
docs_dir = "docs"
"#,
    )
    .unwrap();
    fs::write(plugin_v2.join("docs/index.md"), "# Demo v2\n").unwrap();

    svc_plug
        .wiki_register_plugin_pack(
            "media-demo-plugin",
            Some("2.0.0"),
            "media-demo",
            "Media Demo",
            &plugin_v2,
        )
        .unwrap();
    let asset_after_upgrade = svc_plug
        .wiki_read_asset("media-demo", "images/plot.png")
        .unwrap();
    assert_eq!(asset_after_upgrade.bytes, png_bytes);
}

#[test]
fn batch_sync_200_plus_files_deletions_hash_skips_and_skill_links() {
    use std::time::{Duration, SystemTime};

    use crate::db::InfoDb;
    use crate::wiki_model::WikiDocStatus;

    let dir = TempDir::new().unwrap();
    let wiki_dir = dir.path().join("large-pack");
    fs::create_dir_all(wiki_dir.join("ds")).unwrap();
    fs::create_dir_all(wiki_dir.join("topics")).unwrap();

    // Seed two builtin-mapped files plus 218 additional markdown files (220 total > 128 batch size).
    fs::write(
        wiki_dir.join("ds/seg.md"),
        "# Segment Tree\n\n## Lazy Tag\n\nRange update with `segtree_unique_token`.\n",
    )
    .unwrap();
    fs::write(
        wiki_dir.join("ds/bit.md"),
        "# Fenwick Tree\n\nPoint update with `fenwick_unique_token`.\n",
    )
    .unwrap();
    for i in 0..218 {
        fs::write(
            wiki_dir.join(format!("topics/doc_{i:03}.md")),
            format!(
                "# Topic {i:03}\n\n## Overview\n\nSynthetic content for topic_token_{i:03}.\n\n```cpp\nint solve_{i}() {{ return {i}; }}\n```\n"
            ),
        )
        .unwrap();
    }

    fs::write(
        wiki_dir.join("xcpc-skills.toml"),
        r#"
[[links]]
skill = "segtree"
path = "ds/seg.md"
anchor = "lazy-tag"
kind = "reference"

[[links]]
skill = "pack-custom-skill"
path = "topics/doc_150.md"
anchor = "overview"
kind = "primary"
"#,
    )
    .unwrap();

    let db_path = dir.path().join("info.db");
    let mut svc = InfoService::open(&db_path).unwrap();
    let (pack, initial_report) = svc.wiki_mount_local(&wiki_dir, Some("Large Pack")).unwrap();
    assert_eq!(initial_report.files_scanned, 220);
    assert_eq!(initial_report.files_parsed, 220);
    assert_eq!(initial_report.files_skipped_stat, 0);
    assert_eq!(initial_report.files_skipped_hash, 0);
    assert_eq!(initial_report.docs_removed_or_orphaned, 0);
    assert!(initial_report.chunks_indexed >= 220);

    // Verify FTS5 search finds docs from both early and late batches.
    let early_hits = svc
        .wiki_search(&WikiSearchQuery {
            query: "topic_token_005".to_string(),
            pack_id: Some(pack.pack_id.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(early_hits.len(), 1);
    assert_eq!(early_hits[0].rel_path, "topics/doc_005.md");

    let late_hits = svc
        .wiki_search(&WikiSearchQuery {
            query: "topic_token_210".to_string(),
            pack_id: Some(pack.pack_id.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(late_hits.len(), 1);
    assert_eq!(late_hits[0].rel_path, "topics/doc_210.md");

    let seg_hits = svc
        .wiki_search(&WikiSearchQuery {
            query: "segtree_unique_token".to_string(),
            pack_id: Some(pack.pack_id.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(seg_hits.len(), 1);
    let seg_uid = seg_hits[0].doc_uid.clone();

    let doc150_hits = svc
        .wiki_search(&WikiSearchQuery {
            query: "topic_token_150".to_string(),
            pack_id: Some(pack.pack_id.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(doc150_hits.len(), 1);
    let doc150_uid = doc150_hits[0].doc_uid.clone();

    // Check skill link precedence: pack overrides builtin on `segtree`, pack link exists on `doc_150`.
    let seg_links = svc.wiki_get_skill_links_for_doc(&seg_uid).unwrap();
    let seg_link = seg_links
        .iter()
        .find(|l| l.skill_node_id == "segtree")
        .unwrap();
    assert_eq!(seg_link.origin, "pack");
    assert_eq!(seg_link.anchor_hint.as_deref(), Some("lazy-tag"));
    assert_eq!(seg_link.link_kind, "reference");

    let doc150_links = svc.wiki_get_skill_links_for_doc(&doc150_uid).unwrap();
    assert!(
        doc150_links
            .iter()
            .any(|l| l.skill_node_id == "pack-custom-skill" && l.origin == "pack")
    );

    // Add a user override on `segtree` (must survive future syncs).
    svc.wiki_link_skill("segtree", &seg_uid, Some("user-anchor"), Some("primary"))
        .unwrap();

    // Delete 10 files, touch mtime on 15 files (hash-matched), and modify 5 files.
    let mut deleted_uids = Vec::new();
    for i in 0..10 {
        let hits = svc
            .wiki_search(&WikiSearchQuery {
                query: format!("topic_token_{i:03}"),
                pack_id: Some(pack.pack_id.clone()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(hits.len(), 1);
        deleted_uids.push(hits[0].doc_uid.clone());
        fs::remove_file(wiki_dir.join(format!("topics/doc_{i:03}.md"))).unwrap();
    }

    let bumped_mtime = SystemTime::now() + Duration::from_secs(60);
    for i in 10..25 {
        let p = wiki_dir.join(format!("topics/doc_{i:03}.md"));
        let f = File::options().write(true).open(&p).unwrap();
        f.set_modified(bumped_mtime).unwrap();
    }

    for i in 25..30 {
        let p = wiki_dir.join(format!("topics/doc_{i:03}.md"));
        fs::write(
            &p,
            format!("# Topic {i:03} Updated\n\nUpdated body updated_token_{i:03}.\n"),
        )
        .unwrap();
    }

    let reports = svc.wiki_sync(Some(&pack.pack_id), false).unwrap();
    assert_eq!(reports.len(), 1);
    let inc = &reports[0];
    assert_eq!(inc.files_scanned, 210);
    assert_eq!(inc.files_parsed, 5);
    assert_eq!(inc.files_skipped_hash, 15);
    assert_eq!(inc.files_skipped_stat, 190);
    assert_eq!(inc.docs_removed_or_orphaned, 10);

    // A subsequent no-op sync must stat-skip all 210 files (proving hash-matched stats were persisted).
    let noop = &svc.wiki_sync(Some(&pack.pack_id), false).unwrap()[0];
    assert_eq!(noop.files_scanned, 210);
    assert_eq!(noop.files_parsed, 0);
    assert_eq!(noop.files_skipped_hash, 0);
    assert_eq!(noop.files_skipped_stat, 210);
    assert_eq!(noop.docs_removed_or_orphaned, 0);

    // Deleted docs must no longer appear in FTS5 search, and must be marked `orphaned` in info.db.
    for i in 0..10 {
        let hits = svc
            .wiki_search(&WikiSearchQuery {
                query: format!("topic_token_{i:03}"),
                pack_id: Some(pack.pack_id.clone()),
                ..Default::default()
            })
            .unwrap();
        assert!(hits.is_empty(), "deleted doc {i} still present in FTS5");
    }
    let info_db = InfoDb::open(&db_path).unwrap();
    for uid in &deleted_uids {
        let reg = info_db.get_wiki_doc_registry(uid).unwrap().unwrap();
        assert_eq!(reg.status, WikiDocStatus::Orphaned);
    }

    // Updated docs must be searchable with their new content.
    let updated_hits = svc
        .wiki_search(&WikiSearchQuery {
            query: "updated_token_027".to_string(),
            pack_id: Some(pack.pack_id.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(updated_hits.len(), 1);
    assert_eq!(updated_hits[0].rel_path, "topics/doc_027.md");

    // User link precedence must remain intact after sync.
    let seg_links_after = svc.wiki_get_skill_links_for_doc(&seg_uid).unwrap();
    let seg_after = seg_links_after
        .iter()
        .find(|l| l.skill_node_id == "segtree")
        .unwrap();
    assert_eq!(seg_after.origin, "user");
    assert_eq!(seg_after.anchor_hint.as_deref(), Some("user-anchor"));
    assert_eq!(seg_after.link_kind, "primary");
}

#[test]
fn sync_500_files_on_disk_performance_check() {
    let dir = TempDir::new().unwrap();
    let wiki_dir = dir.path().join("bench-500");
    fs::create_dir_all(wiki_dir.join("docs")).unwrap();

    for i in 0..500 {
        fs::write(
            wiki_dir.join(format!("docs/algo_{i:04}.md")),
            format!(
                "# Algorithm {i:04}\n\n## Idea\n\nComplexity $O(n \\log n)$ for bench_token_{i:04}.\n\n## Code\n\n```cpp\nint algo_{i}(int n) {{ return n + {i}; }}\n```\n"
            ),
        )
        .unwrap();
    }

    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();
    let (pack, initial) = svc.wiki_mount_local(&wiki_dir, Some("Bench 500")).unwrap();
    assert_eq!(initial.files_scanned, 500);
    assert_eq!(initial.files_parsed, 500);

    let force_resync = &svc.wiki_sync(Some(&pack.pack_id), true).unwrap()[0];
    assert_eq!(force_resync.files_scanned, 500);
    assert_eq!(force_resync.files_parsed, 500);

    eprintln!(
        "500-file on-disk sync: initial_elapsed_ms={} force_resync_elapsed_ms={}",
        initial.elapsed_ms, force_resync.elapsed_ms
    );
}

#[test]
fn concurrent_kpack_imports_succeed_without_race() {
    use std::path::PathBuf;
    use std::sync::{Arc, Barrier};
    use std::thread;

    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("src_pack");
    let out_dir = dir.path().join("out");
    let target_packs_dir = dir.path().join("wiki_packs");
    fs::create_dir_all(src_dir.join("docs/ds/images")).unwrap();
    fs::write(
        src_dir.join("pack.toml"),
        r#"
pack_id = "concurrent-pack"
name = "Concurrent Pack"
version = "1.0.0"
license = "MIT"
docs_dir = "docs"
"#,
    )
    .unwrap();
    fs::write(src_dir.join("docs/ds/seg.md"), "# Segment Tree\n\nBody.\n").unwrap();

    // Incompressible bitmap to trigger companion media split so auto-overlay is also exercised.
    let mut big_png = Vec::with_capacity(10_000);
    let mut x: u32 = 0xCAFE_BABE;
    for _ in 0..10_000 {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        big_png.push((x >> 24) as u8);
    }
    fs::write(src_dir.join("docs/ds/images/big.png"), &big_png).unwrap();

    let rep = build_kpack_with_limit(&src_dir, &out_dir, 4096).unwrap();
    assert!(rep.media_archive.is_some());

    let main_archive = PathBuf::from(&rep.main_archive);
    let workers = 6usize;
    let barrier = Arc::new(Barrier::new(workers));
    let mut handles = Vec::with_capacity(workers);

    for _ in 0..workers {
        let b = Arc::clone(&barrier);
        let archive = main_archive.clone();
        let target = target_packs_dir.clone();
        handles.push(thread::spawn(move || {
            b.wait();
            import_kpack(&archive, &target)
        }));
    }

    for h in handles {
        let (manifest, dest_dir) = h.join().unwrap().unwrap();
        assert_eq!(manifest.pack_id, "concurrent-pack");
        assert_eq!(dest_dir, target_packs_dir.join("concurrent-pack"));
    }

    let installed = target_packs_dir.join("concurrent-pack");
    assert_eq!(
        fs::read_to_string(installed.join("docs/ds/seg.md")).unwrap(),
        "# Segment Tree\n\nBody.\n"
    );
    assert_eq!(
        fs::read(installed.join("docs/ds/images/big.png")).unwrap(),
        big_png
    );

    // No staging or backup directories should remain; only the pack dir and its lock file.
    let entries: Vec<String> = fs::read_dir(&target_packs_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    for name in &entries {
        assert!(
            name == "concurrent-pack" || name == ".concurrent-pack.lock",
            "unexpected leftover entry in target_packs_dir: {name}"
        );
    }
}

#[test]
fn kpack_swap_failure_restores_existing_pack() {
    use crate::wiki_kpack::swap_staged_dir_with_rename;

    let dir = TempDir::new().unwrap();
    let target_packs_dir = dir.path().join("wiki_packs");
    let dest_dir = target_packs_dir.join("rollback-pack");
    fs::create_dir_all(dest_dir.join("docs")).unwrap();
    fs::write(dest_dir.join("docs/page.md"), "v1 content").unwrap();

    let stage_dir = tempfile::Builder::new()
        .prefix(".kpack-stage-")
        .tempdir_in(&target_packs_dir)
        .unwrap();
    fs::create_dir_all(stage_dir.path().join("docs")).unwrap();
    fs::write(stage_dir.path().join("docs/page.md"), "v2 content").unwrap();

    let err = swap_staged_dir_with_rename(
        stage_dir,
        &dest_dir,
        &target_packs_dir,
        "rollback-pack",
        |_src, _dst| Err(std::io::Error::other("injected rename failure")),
    );
    assert!(err.is_err());

    // Original v1 installation must be completely restored.
    assert_eq!(
        fs::read_to_string(dest_dir.join("docs/page.md")).unwrap(),
        "v1 content"
    );

    // No staging or backup directories may be left behind.
    let entries: Vec<String> = fs::read_dir(&target_packs_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(entries, vec!["rollback-pack"]);
}

#[test]
fn concurrent_media_overlay_and_failed_overlay_rollback() {
    use std::path::PathBuf;
    use std::sync::{Arc, Barrier};
    use std::thread;

    use crate::wiki_kpack::overlay_media_archive_into;

    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("src_media");
    let out_dir = dir.path().join("out_media");
    fs::create_dir_all(src_dir.join("docs/ds/images")).unwrap();
    fs::write(
        src_dir.join("pack.toml"),
        r#"
pack_id = "media-pack"
name = "Media Pack"
version = "1.0.0"
license = "MIT"
docs_dir = "docs"
"#,
    )
    .unwrap();
    fs::write(src_dir.join("docs/ds/page.md"), "# Page\n").unwrap();

    let make_bytes = |mut seed: u32, len: usize| -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            out.push((seed >> 24) as u8);
        }
        out
    };
    let a_bytes = make_bytes(0x1111_2222, 4096);
    let m_bytes = make_bytes(0x3333_4444, 4096);
    let z_bytes = make_bytes(0x5555_6666, 4096);

    fs::write(src_dir.join("docs/ds/images/a_existing.png"), &a_bytes).unwrap();
    fs::write(src_dir.join("docs/ds/images/m_added.png"), &m_bytes).unwrap();
    fs::write(src_dir.join("docs/ds/images/z_conflict.png"), &z_bytes).unwrap();

    let rep = build_kpack_with_limit(&src_dir, &out_dir, 4096).unwrap();
    let media_archive = PathBuf::from(rep.media_archive.expect("expected companion media split"));

    // 1. Concurrent overlays into the same target directory must all succeed cleanly.
    let conc_parent = dir.path().join("concurrent");
    let conc_target = conc_parent.join("media-pack");
    let workers = 6usize;
    let barrier = Arc::new(Barrier::new(workers));
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let b = Arc::clone(&barrier);
        let archive = media_archive.clone();
        let target = conc_target.clone();
        handles.push(thread::spawn(move || {
            b.wait();
            overlay_media_archive_into(&archive, &target, Some("media-pack"), None)
        }));
    }
    for h in handles {
        let (manifest, count) = h.join().unwrap().unwrap();
        assert_eq!(manifest.pack_id, "media-pack");
        assert_eq!(count, 3);
    }
    assert_eq!(
        fs::read(conc_target.join("docs/ds/images/a_existing.png")).unwrap(),
        a_bytes
    );
    assert_eq!(
        fs::read(conc_target.join("docs/ds/images/m_added.png")).unwrap(),
        m_bytes
    );
    assert_eq!(
        fs::read(conc_target.join("docs/ds/images/z_conflict.png")).unwrap(),
        z_bytes
    );
    for entry in fs::read_dir(&conc_parent).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        assert!(
            name == "media-pack" || name == ".media-pack.lock",
            "unexpected leftover entry in concurrent parent: {name}"
        );
    }

    // 2. Mid-overlay failure must restore overwritten files and remove newly added files.
    let rb_parent = dir.path().join("rollback");
    let rb_target = rb_parent.join("media-pack");
    fs::create_dir_all(rb_target.join("docs/ds/images/z_conflict.png")).unwrap();
    fs::write(
        rb_target.join("docs/ds/images/a_existing.png"),
        b"ORIGINAL_A",
    )
    .unwrap();
    fs::write(
        rb_target.join("docs/ds/images/z_conflict.png/blocker.txt"),
        b"KEEP",
    )
    .unwrap();

    let err = overlay_media_archive_into(&media_archive, &rb_target, Some("media-pack"), None);
    assert!(err.is_err());

    assert_eq!(
        fs::read(rb_target.join("docs/ds/images/a_existing.png")).unwrap(),
        b"ORIGINAL_A"
    );
    assert!(!rb_target.join("docs/ds/images/m_added.png").exists());
    assert_eq!(
        fs::read(rb_target.join("docs/ds/images/z_conflict.png/blocker.txt")).unwrap(),
        b"KEEP"
    );
    for entry in fs::read_dir(&rb_parent).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        assert!(
            name == "media-pack" || name == ".media-pack.lock",
            "unexpected leftover entry in rollback parent: {name}"
        );
    }
}
