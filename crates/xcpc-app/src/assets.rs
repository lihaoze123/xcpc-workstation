//! Workspace-level problem asset helpers combining `xcpc_convert` Markdown
//! scanning/rewriting with `xcpc_storage::Workspace` file operations.

use xcpc_convert::{
    find_asset_references, set_asset_width_in_markdown, try_rewrite_asset_reference,
};
use xcpc_domain::ASSET_MARKDOWN_DOCS;
use xcpc_storage::{
    AssetEntry, CleanUnusedResult, RenameAssetResult, Result as StorageResult, ScannedAssetRef,
    Workspace,
};

/// Lists all assets in `<problem_dir>/assets/` with dimensions and exact Markdown references.
pub fn list_problem_assets(ws: &Workspace, problem_dir: &str) -> StorageResult<Vec<AssetEntry>> {
    ws.list_assets_with(problem_dir, scan_for_storage)
}

/// Renames `<problem_dir>/assets/<old_name>` to `<new_name>` and updates Markdown references
/// with full rollback on failure. Refuses to rename if any reference cannot be safely rewritten.
pub fn rename_problem_asset(
    ws: &Workspace,
    problem_dir: &str,
    old_name: &str,
    new_name: &str,
) -> StorageResult<RenameAssetResult> {
    ws.rename_asset_with(problem_dir, old_name, new_name, try_rewrite_asset_reference)
}

/// Deletes `<problem_dir>/assets/<name>`, returning its workspace-relative path.
pub fn delete_problem_asset(
    ws: &Workspace,
    problem_dir: &str,
    name: &str,
) -> StorageResult<String> {
    ws.delete_asset(problem_dir, name)
}

/// Removes all unreferenced assets in `<problem_dir>/assets/`.
pub fn clean_unused_problem_assets(
    ws: &Workspace,
    problem_dir: &str,
) -> StorageResult<CleanUnusedResult> {
    ws.clean_unused_assets_with(problem_dir, scan_for_storage)
}

/// Updates `{width=NN%}` for `asset_name` in `doc_rel` (or across all `statement*.md` and
/// `editorial.md` files in `problem_dir` when `doc_rel` is `None`), returning the list of
/// workspace-relative Markdown paths written.
pub fn set_problem_asset_width(
    ws: &Workspace,
    problem_dir: &str,
    asset_name: &str,
    width_pct: Option<f64>,
    doc_rel: Option<&str>,
) -> StorageResult<Vec<String>> {
    let docs: Vec<String> = match doc_rel {
        Some(path) => vec![path.to_owned()],
        None => ASSET_MARKDOWN_DOCS
            .iter()
            .map(|name| format!("{problem_dir}/{name}"))
            .collect(),
    };
    let mut updated_docs = Vec::new();
    for rel in docs {
        let Ok(orig) = ws.read_text(&rel) else {
            continue;
        };
        let (updated, count) = set_asset_width_in_markdown(&orig, asset_name, width_pct);
        if count > 0 && updated != orig {
            ws.write(&rel, updated.as_bytes())?;
            updated_docs.push(rel);
        }
    }
    Ok(updated_docs)
}

fn scan_for_storage(markdown: &str) -> Vec<ScannedAssetRef> {
    find_asset_references(markdown)
        .into_iter()
        .map(|r| ScannedAssetRef {
            asset_name: r.asset_name,
            line: r.line,
            width_pct: r.width_pct,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problem_asset_ops_protect_typst_refs_rewrite_refstyle_and_handle_colon_names() {
        let dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
        ws.write("problems/p1/problem.toml", b"title = \"Assets Test\"\n")
            .unwrap();
        ws.write(
            "problems/p1/statement.md",
            "\
![md](assets/md.png)
![ref][r]

```typst
#image(\"assets/typst.png\")
```

[r]: assets/refstyle.png
"
            .as_bytes(),
        )
        .unwrap();

        let assets_dir = dir.path().join("problems/p1/assets");
        std::fs::create_dir_all(&assets_dir).unwrap();
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut names = vec![
            "a_unused.png",
            "a..b.png",
            "c_unused.png",
            "md.png",
            "refstyle.png",
            "typst.png",
        ];
        #[cfg(unix)]
        names.push("b:colon.png");
        for name in names {
            std::fs::write(assets_dir.join(name), b"dummy").unwrap();
        }

        // 1. typst.png and refstyle.png must both be counted as referenced.
        let list = list_problem_assets(&ws, "problems/p1").unwrap();
        let refs_of = |name: &str| {
            list.iter()
                .find(|a| a.name == name)
                .unwrap()
                .references
                .len()
        };
        assert_eq!(refs_of("typst.png"), 1);
        assert_eq!(refs_of("refstyle.png"), 1);
        assert_eq!(refs_of("md.png"), 1);
        #[cfg(unix)]
        assert_eq!(refs_of("b:colon.png"), 0);

        // 2. Renaming typst.png is rejected before touching disk.
        assert!(rename_problem_asset(&ws, "problems/p1", "typst.png", "typst2.png").is_err());
        assert!(assets_dir.join("typst.png").is_file());
        assert!(!assets_dir.join("typst2.png").exists());

        // 3. Renaming reference-style image updates `[r]: ...` cleanly.
        let ren = rename_problem_asset(&ws, "problems/p1", "refstyle.png", "ref2.png").unwrap();
        assert_eq!(ren.updated_docs, vec!["problems/p1/statement.md"]);
        assert!(assets_dir.join("ref2.png").is_file());
        assert!(!assets_dir.join("refstyle.png").exists());
        let stmt = ws.read_text("problems/p1/statement.md").unwrap();
        assert!(stmt.contains("[r]: assets/ref2.png"));

        // 4. Externally placed `b:colon.png` can be renamed to a safe name (Unix only; `:` is invalid on NTFS).
        #[cfg(unix)]
        {
            rename_problem_asset(&ws, "problems/p1", "b:colon.png", "b_clean.png").unwrap();
            assert!(assets_dir.join("b_clean.png").is_file());
            assert!(!assets_dir.join("b:colon.png").exists());

            // Put another colon-named unused file back to verify batch cleanup removes it too.
            std::fs::write(assets_dir.join("b:colon2.png"), b"dummy").unwrap();
        }

        // 5. Batch cleanup removes all unused files (including `b:colon2.png` and `a..b.png`)
        //    and preserves `md.png`, `ref2.png`, and `typst.png`.
        let cleaned = clean_unused_problem_assets(&ws, "problems/p1").unwrap();
        assert!(cleaned.failed.is_empty());
        #[cfg(unix)]
        assert_eq!(
            cleaned.removed,
            vec![
                "a..b.png",
                "a_unused.png",
                "b:colon2.png",
                "b_clean.png",
                "c_unused.png"
            ]
        );
        #[cfg(not(unix))]
        assert_eq!(
            cleaned.removed,
            vec!["a..b.png", "a_unused.png", "c_unused.png"]
        );
        assert!(assets_dir.join("md.png").is_file());
        assert!(assets_dir.join("ref2.png").is_file());
        assert!(assets_dir.join("typst.png").is_file());
    }
}
