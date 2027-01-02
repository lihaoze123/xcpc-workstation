//! Info Hub feeds, OPML import/export, boards, Virtual Participation, and offline wiki bridge.

use std::collections::BTreeMap;

use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use xcpc_app::{
    ActionResult, BoardContestSummaryResultJs, BoardDirectoryResultJs, BoardStandingsResultJs,
    BoardTeamTimelineResultJs, DialogLabelsJs, InfoIconsResultJs, InfoOpmlImportResultJs,
    InfoRenderedItemResultJs, InfoSyncResultsJs, VpFinishSummaryResultJs, WikiPackActionResultJs,
    WikiSyncResultJs,
};

use crate::Preview;
use crate::bridge::label_or;

pub(crate) async fn info_sync_async(
    this: Instance<Preview>,
    source_id: Option<String>,
    force: bool,
) -> InfoSyncResultsJs {
    if this.is_disposed() {
        return InfoSyncResultsJs::err("disposed", "disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.info_sync(source_id.as_deref(), force))
        .await
        .unwrap_or_else(|e| InfoSyncResultsJs::err("internal", e.to_string()))
}

pub(crate) async fn info_render_item_async(
    this: Instance<Preview>,
    id: String,
) -> InfoRenderedItemResultJs {
    if this.is_disposed() {
        return InfoRenderedItemResultJs::err("disposed", "disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.info_render_item(&id))
        .await
        .unwrap_or_else(|e| InfoRenderedItemResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_icons_resolve_async(
    this: Instance<Preview>,
    keys: Vec<String>,
) -> InfoIconsResultJs {
    if this.is_disposed() || keys.is_empty() {
        return InfoIconsResultJs::ok(BTreeMap::new(), Vec::new());
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.info_icons_resolve(&keys))
        .await
        .unwrap_or_else(|e| InfoIconsResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_import_opml_dialog(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> InfoOpmlImportResultJs {
    if this.is_disposed() {
        return InfoOpmlImportResultJs::err("disposed", "disposed");
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "导入 OPML",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "导入",
    );
    let filter_label = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "OPML 订阅文件",
    );
    let dialog = OpenDialog::files()
        .title(title)
        .button_label(button)
        .filter(FileFilter::new(filter_label, ["opml", "xml"]));
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(err) => {
            return InfoOpmlImportResultJs::err("dialog", err);
        }
    };
    let Some(path) = picked else {
        return InfoOpmlImportResultJs::err("cancelled", "cancelled");
    };
    let state = this.with(|p| p.app.state.clone());
    blocking(move || xcpc_app::file_transfer::import_opml_from_path(&state, &path))
        .await
        .unwrap_or_else(|e| InfoOpmlImportResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_export_opml_dialog(
    this: Instance<Preview>,
    title: Option<String>,
    default_name: Option<String>,
    labels: Option<DialogLabelsJs>,
) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    let exported = state.info_export_opml(title.as_deref());
    let Some(opml) = exported.opml.filter(|_| exported.ok) else {
        return ActionResult::err(
            exported.code.unwrap_or_else(|| "export".to_owned()),
            exported
                .error
                .unwrap_or_else(|| "failed to export OPML".to_owned()),
        );
    };
    let dialog_title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "导出 OPML",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "导出",
    );
    let filter_label = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "OPML 订阅文件",
    );
    let file_name = default_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("xcpc-feeds.opml");
    let dialog = SaveDialog::new()
        .title(dialog_title)
        .button_label(button)
        .file_name(file_name)
        .filter(FileFilter::new(filter_label, ["opml", "xml"]));
    match pick_save_path(dialog).await {
        Ok(Some(path)) => {
            match blocking(move || {
                xcpc_app::file_transfer::write_atomic_file(&path, opml.as_bytes())
            })
            .await
            {
                Ok(Ok(())) => ActionResult::ok(),
                Ok(Err(e)) => ActionResult::err("io", e),
                Err(e) => ActionResult::err("io", format!("export OPML task failed: {e}")),
            }
        }
        Ok(None) => ActionResult::err("cancelled", "cancelled"),
        Err(e) => ActionResult::err("dialog", e),
    }
}

pub(crate) async fn info_import_local_board_dialog(
    this: Instance<Preview>,
    pick_folder: bool,
    labels: Option<DialogLabelsJs>,
) -> BoardContestSummaryResultJs {
    if this.is_disposed() {
        return BoardContestSummaryResultJs::err("disposed", "disposed");
    }
    let dialog = if pick_folder {
        let title = label_or(
            labels.as_ref().and_then(|l| l.title.as_deref()),
            "导入本地榜单目录",
        );
        let button = label_or(
            labels.as_ref().and_then(|l| l.button_label.as_deref()),
            "导入",
        );
        OpenDialog::folders().title(title).button_label(button)
    } else {
        let title = label_or(
            labels.as_ref().and_then(|l| l.title.as_deref()),
            "导入本地榜单文件",
        );
        let button = label_or(
            labels.as_ref().and_then(|l| l.button_label.as_deref()),
            "导入",
        );
        let filter_label = label_or(
            labels.as_ref().and_then(|l| l.filter_label.as_deref()),
            "榜单文件 (.srk.json, .zip)",
        );
        OpenDialog::files()
            .title(title)
            .button_label(button)
            .filter(FileFilter::new(filter_label, ["json", "zip"]))
    };
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(err) => {
            return BoardContestSummaryResultJs::err("dialog", err);
        }
    };
    let Some(path) = picked else {
        return BoardContestSummaryResultJs::err("cancelled", "cancelled");
    };
    let state = this.with(|p| p.app.state.clone());
    let path_str = path.to_string_lossy().into_owned();
    blocking(move || state.info_import_local_board(&path_str))
        .await
        .unwrap_or_else(|e| BoardContestSummaryResultJs::err("internal", e.to_string()))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn info_list_board_directory(
    preview: &Preview,
    source_id: Option<String>,
    query: Option<String>,
    year: Option<i32>,
    category: Option<String>,
    cached_only: bool,
    limit: Option<u32>,
    offset: Option<u32>,
) -> BoardDirectoryResultJs {
    preview.app.info_list_board_directory(
        source_id,
        query,
        year,
        category,
        cached_only,
        limit,
        offset,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn info_get_board_standings_async(
    this: Instance<Preview>,
    contest_id: String,
    cutoff_seconds: Option<u32>,
    apply_freeze: bool,
    rule_set: Option<String>,
    group_filter: Option<String>,
    team_query: Option<String>,
    org_query: Option<String>,
) -> BoardStandingsResultJs {
    if this.is_disposed() {
        return BoardStandingsResultJs::err("disposed", "disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || {
        state.info_get_board_standings(
            &contest_id,
            cutoff_seconds.map(u64::from),
            apply_freeze,
            rule_set.as_deref(),
            group_filter.as_deref(),
            team_query.as_deref(),
            org_query.as_deref(),
        )
    })
    .await
    .unwrap_or_else(|e| BoardStandingsResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_get_board_team_timeline_async(
    this: Instance<Preview>,
    contest_id: String,
    team_id: String,
    cutoff_seconds: Option<u32>,
    apply_freeze: bool,
) -> BoardTeamTimelineResultJs {
    if this.is_disposed() {
        return BoardTeamTimelineResultJs::err("disposed", "disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || {
        state.info_get_board_team_timeline(
            &contest_id,
            &team_id,
            cutoff_seconds.map(u64::from),
            apply_freeze,
        )
    })
    .await
    .unwrap_or_else(|e| BoardTeamTimelineResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_compute_vp_standings_async(
    this: Instance<Preview>,
    session_id: String,
    group_filter: Option<String>,
    team_query: Option<String>,
    org_query: Option<String>,
) -> BoardStandingsResultJs {
    if this.is_disposed() {
        return BoardStandingsResultJs::err("disposed", "disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || {
        state.info_compute_vp_standings(
            &session_id,
            group_filter.as_deref(),
            team_query.as_deref(),
            org_query.as_deref(),
        )
    })
    .await
    .unwrap_or_else(|e| BoardStandingsResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_finish_vp_async(
    this: Instance<Preview>,
    session_id: String,
    elapsed_seconds: Option<u32>,
) -> VpFinishSummaryResultJs {
    if this.is_disposed() {
        return VpFinishSummaryResultJs::err("disposed", "disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.info_finish_vp(&session_id, elapsed_seconds.map(u64::from)))
        .await
        .unwrap_or_else(|e| VpFinishSummaryResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_wiki_mount_local_dialog(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> WikiPackActionResultJs {
    if this.is_disposed() {
        return WikiPackActionResultJs::err("disposed", "disposed");
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "挂载本地百科目录",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "挂载",
    );
    let dialog = OpenDialog::folders().title(title).button_label(button);
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(err) => {
            return WikiPackActionResultJs::err("dialog", err);
        }
    };
    let Some(path) = picked else {
        return WikiPackActionResultJs::cancelled();
    };
    let state = this.with(|p| p.app.state.clone());
    let path_str = path.to_string_lossy().into_owned();
    blocking(move || state.info_wiki_mount_local(&path_str, None))
        .await
        .unwrap_or_else(|e| WikiPackActionResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_wiki_relocate_pack_dialog(
    this: Instance<Preview>,
    pack_id: String,
    labels: Option<DialogLabelsJs>,
) -> WikiPackActionResultJs {
    if this.is_disposed() {
        return WikiPackActionResultJs::err("disposed", "disposed");
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "重新定位知识库",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "选择",
    );
    let dialog = OpenDialog::folders().title(title).button_label(button);
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(err) => {
            return WikiPackActionResultJs::err("dialog", err);
        }
    };
    let Some(path) = picked else {
        return WikiPackActionResultJs::cancelled();
    };
    let state = this.with(|p| p.app.state.clone());
    let path_str = path.to_string_lossy().into_owned();
    blocking(move || state.info_wiki_relocate_pack(&pack_id, &path_str))
        .await
        .unwrap_or_else(|e| WikiPackActionResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_wiki_import_kpack_dialog(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> WikiPackActionResultJs {
    if this.is_disposed() {
        return WikiPackActionResultJs::err("disposed", "disposed");
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "导入知识包 (.kpack.tar.zst)",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "导入",
    );
    let filter_label = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "知识包归档 (.kpack.tar.zst)",
    );
    let dialog = OpenDialog::files()
        .title(title)
        .button_label(button)
        .filter(FileFilter::new(filter_label, ["zst"]));
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(err) => {
            return WikiPackActionResultJs::err("dialog", err);
        }
    };
    let Some(path) = picked else {
        return WikiPackActionResultJs::cancelled();
    };
    let state = this.with(|p| p.app.state.clone());
    let path_str = path.to_string_lossy().into_owned();
    blocking(move || state.info_wiki_import_kpack(&path_str))
        .await
        .unwrap_or_else(|e| WikiPackActionResultJs::err("internal", e.to_string()))
}

pub(crate) async fn info_wiki_sync_async(
    this: Instance<Preview>,
    pack_id: Option<String>,
) -> WikiSyncResultJs {
    if this.is_disposed() {
        return WikiSyncResultJs::err("disposed", "disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.info_wiki_sync(pack_id.as_deref()))
        .await
        .unwrap_or_else(|e| WikiSyncResultJs::err("internal", e.to_string()))
}
