//! Plugin installation, repository catalogs, verification, UI SDK dialogs, and watcher bridge.

use std::path::Path;

use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use xcpc_app::{
    ActionResult, DialogLabelsJs, InstallPluginResultJs, JsonReportResultJs,
    PluginPickFileResultJs, PluginPickFilesResultJs, PluginRepoCatalogJs, PluginWatchEventJs,
    PluginWorkspaceResultJs, RepoCatalogResultJs, SaveReportResultJs, VerifyPluginResultJs,
};

use crate::Preview;
use crate::bridge::label_or;

pub(crate) async fn install_plugin_from_dialog(
    this: Instance<Preview>,
    kind: String,
    labels: Option<DialogLabelsJs>,
) -> InstallPluginResultJs {
    if this.is_disposed() {
        return InstallPluginResultJs {
            ok: false,
            cancelled: false,
            plugin_id: None,
            overview: None,
            error: Some("preview disposed".into()),
        };
    }
    let is_zip = kind.trim().eq_ignore_ascii_case("zip");
    let dialog = if is_zip {
        let title = label_or(
            labels.as_ref().and_then(|l| l.title.as_deref()),
            "安装插件（ZIP）",
        );
        let button = label_or(
            labels.as_ref().and_then(|l| l.button_label.as_deref()),
            "安装",
        );
        let filter = label_or(
            labels.as_ref().and_then(|l| l.filter_label.as_deref()),
            "插件包 (.zip)",
        );
        OpenDialog::files()
            .title(title)
            .button_label(button)
            .filter(FileFilter::new(filter, ["zip"]))
    } else {
        let title = label_or(
            labels.as_ref().and_then(|l| l.title.as_deref()),
            "安装本地插件目录",
        );
        let button = label_or(
            labels.as_ref().and_then(|l| l.button_label.as_deref()),
            "安装",
        );
        OpenDialog::folders().title(title).button_label(button)
    };

    let picked = match pick_paths(dialog).await {
        Ok(Some(mut paths)) if !paths.is_empty() => paths.remove(0),
        Ok(_) => {
            return InstallPluginResultJs {
                ok: false,
                cancelled: true,
                plugin_id: None,
                overview: None,
                error: None,
            };
        }
        Err(err) => {
            return InstallPluginResultJs {
                ok: false,
                cancelled: false,
                plugin_id: None,
                overview: None,
                error: Some(err),
            };
        }
    };

    if this.is_disposed() {
        return InstallPluginResultJs {
            ok: false,
            cancelled: false,
            plugin_id: None,
            overview: None,
            error: Some("preview disposed".into()),
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.install_plugin_from_path(&picked, is_zip))
        .await
        .unwrap_or_else(|e| InstallPluginResultJs {
            ok: false,
            cancelled: false,
            plugin_id: None,
            overview: None,
            error: Some(format!("install plugin task failed: {e}")),
        })
}

pub(crate) async fn fetch_plugin_repo_catalog(
    this: Instance<Preview>,
    url: String,
) -> RepoCatalogResultJs {
    if this.is_disposed() {
        return RepoCatalogResultJs {
            ok: false,
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.fetch_plugin_repo_catalog(&url))
        .await
        .unwrap_or_else(|e| RepoCatalogResultJs {
            ok: false,
            error: Some(format!("fetch repo catalog failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn fetch_all_plugin_repo_catalogs(this: Instance<Preview>) -> PluginRepoCatalogJs {
    if this.is_disposed() {
        return PluginRepoCatalogJs {
            ok: false,
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.fetch_all_plugin_repo_catalogs())
        .await
        .unwrap_or_else(|e| PluginRepoCatalogJs {
            ok: false,
            error: Some(format!("fetch all repo catalogs failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn install_plugin_from_repo(
    this: Instance<Preview>,
    repo_url: String,
    plugin_id: String,
) -> InstallPluginResultJs {
    if this.is_disposed() {
        return InstallPluginResultJs {
            ok: false,
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.install_plugin_from_repo(&repo_url, &plugin_id))
        .await
        .unwrap_or_else(|e| InstallPluginResultJs {
            ok: false,
            error: Some(format!("install plugin from repo failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn verify_plugin(
    this: Instance<Preview>,
    plugin_id: String,
    handle: Option<String>,
) -> VerifyPluginResultJs {
    if this.is_disposed() {
        return VerifyPluginResultJs {
            ok: false,
            message: None,
            handle: None,
            display_name: None,
            uid: None,
            error: Some("preview disposed".into()),
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.verify_plugin(&plugin_id, handle.as_deref()))
        .await
        .unwrap_or_else(|e| VerifyPluginResultJs {
            ok: false,
            message: None,
            handle: None,
            display_name: None,
            uid: None,
            error: Some(format!("verify plugin failed: {e}")),
        })
}

pub(crate) async fn plugin_run_tool(
    this: Instance<Preview>,
    plugin_id: String,
    tool_id: String,
    inputs_json: String,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.plugin_run_tool(&plugin_id, &tool_id, &inputs_json))
        .await
        .unwrap_or_else(|e| JsonReportResultJs::err("task", format!("run tool failed: {e}")))
}

pub(crate) async fn plugin_render_typst(
    this: Instance<Preview>,
    plugin_id: String,
    source: String,
    opts_json: Option<String>,
) -> PluginWorkspaceResultJs {
    if this.is_disposed() {
        return PluginWorkspaceResultJs {
            ok: false,
            data_json: None,
            error: Some("preview disposed".into()),
            error_code: Some("DISPOSED".into()),
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.plugin_render_typst(&plugin_id, &source, opts_json.as_deref()))
        .await
        .unwrap_or_else(|e| PluginWorkspaceResultJs {
            ok: false,
            data_json: None,
            error: Some(format!("render typst task failed: {e}")),
            error_code: Some("RENDER_ERROR".into()),
        })
}

pub(crate) async fn plugin_render_math(
    this: Instance<Preview>,
    plugin_id: String,
    latex: String,
    opts_json: Option<String>,
) -> PluginWorkspaceResultJs {
    if this.is_disposed() {
        return PluginWorkspaceResultJs {
            ok: false,
            data_json: None,
            error: Some("preview disposed".into()),
            error_code: Some("DISPOSED".into()),
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.plugin_render_math(&plugin_id, &latex, opts_json.as_deref()))
        .await
        .unwrap_or_else(|e| PluginWorkspaceResultJs {
            ok: false,
            data_json: None,
            error: Some(format!("render math task failed: {e}")),
            error_code: Some("RENDER_ERROR".into()),
        })
}

pub(crate) async fn plugin_save_binary_dialog(
    base64_data: String,
    default_name: String,
    title: Option<String>,
    extensions: Option<Vec<String>>,
) -> SaveReportResultJs {
    let bytes = match xcpc_app::file_transfer::decode_plugin_binary_base64(&base64_data) {
        Ok(b) => b,
        Err(err) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: false,
                path: None,
                error: Some(err),
            };
        }
    };
    let file_name = if default_name.trim().is_empty() {
        "output.bin"
    } else {
        default_name.trim()
    };
    let mut dialog = SaveDialog::new()
        .title(title.as_deref().unwrap_or("保存文件"))
        .button_label("保存")
        .file_name(file_name);
    if let Some(exts) = extensions {
        let clean: Vec<String> = exts
            .into_iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        if !clean.is_empty() {
            let refs: Vec<&str> = clean.iter().map(String::as_str).collect();
            dialog = dialog.filter(FileFilter::new("Files", refs));
        }
    } else if let Some(ext) = Path::new(file_name).extension().and_then(|e| e.to_str())
        && !ext.is_empty()
    {
        dialog = dialog.filter(FileFilter::new(ext, [ext]));
    }
    let picked = match pick_save_path(dialog).await {
        Ok(Some(path)) => path,
        Ok(None) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: true,
                path: None,
                error: None,
            };
        }
        Err(err) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: false,
                path: None,
                error: Some(err),
            };
        }
    };
    let path_str = picked.display().to_string();
    match blocking(move || xcpc_app::file_transfer::write_atomic_file(&picked, &bytes)).await {
        Ok(Ok(())) => SaveReportResultJs {
            ok: true,
            cancelled: false,
            path: Some(path_str),
            error: None,
        },
        Ok(Err(err)) => SaveReportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            error: Some(err),
        },
        Err(err) => SaveReportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            error: Some(format!("save binary task failed: {err}")),
        },
    }
}

pub(crate) async fn plugin_save_png_dialog(
    png_base64: String,
    default_name: String,
    labels: Option<DialogLabelsJs>,
) -> SaveReportResultJs {
    let bytes = match xcpc_app::file_transfer::decode_png_base64(&png_base64) {
        Ok(b) => b,
        Err(err) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: false,
                path: None,
                error: Some(err),
            };
        }
    };
    let title = label_or(labels.as_ref().and_then(|l| l.title.as_deref()), "保存图片");
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "保存",
    );
    let filter = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "PNG 图片",
    );
    let file_name = if default_name.trim().is_empty() {
        "output.png"
    } else {
        default_name.trim()
    };
    let dialog = SaveDialog::new()
        .title(title)
        .button_label(button)
        .file_name(file_name)
        .filter(FileFilter::new(filter, ["png"]));
    let picked = match pick_save_path(dialog).await {
        Ok(Some(path)) => path,
        Ok(None) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: true,
                path: None,
                error: None,
            };
        }
        Err(err) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: false,
                path: None,
                error: Some(err),
            };
        }
    };
    let path_str = picked.display().to_string();
    match blocking(move || xcpc_app::file_transfer::write_atomic_file(&picked, &bytes)).await {
        Ok(Ok(())) => SaveReportResultJs {
            ok: true,
            cancelled: false,
            path: Some(path_str),
            error: None,
        },
        Ok(Err(err)) => SaveReportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            error: Some(err),
        },
        Err(err) => SaveReportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            error: Some(format!("save png task failed: {err}")),
        },
    }
}

pub(crate) async fn plugin_write_clipboard_image(png_src: String) -> ActionResult {
    match blocking(move || xcpc_app::clipboard::write_clipboard_image_png(&png_src)).await {
        Ok(Ok(true)) => ActionResult::ok(),
        Ok(Ok(false)) => {
            ActionResult::err("unsupported_platform", "native image clipboard not used")
        }
        Ok(Err(err)) => ActionResult::err("clipboard_failed", err),
        Err(err) => ActionResult::err("clipboard_failed", format!("clipboard task failed: {err}")),
    }
}

pub(crate) async fn plugin_save_text_dialog(
    text: String,
    default_name: String,
    labels: Option<DialogLabelsJs>,
) -> SaveReportResultJs {
    let title = label_or(labels.as_ref().and_then(|l| l.title.as_deref()), "保存文件");
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "保存",
    );
    let file_name = if default_name.trim().is_empty() {
        "output.txt"
    } else {
        default_name.trim()
    };
    let mut dialog = SaveDialog::new()
        .title(title)
        .button_label(button)
        .file_name(file_name);
    if let Some(ext) = Path::new(file_name).extension().and_then(|e| e.to_str())
        && !ext.is_empty()
    {
        let filter = label_or(labels.as_ref().and_then(|l| l.filter_label.as_deref()), ext);
        dialog = dialog.filter(FileFilter::new(filter, [ext]));
    }
    let picked = match pick_save_path(dialog).await {
        Ok(Some(path)) => path,
        Ok(None) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: true,
                path: None,
                error: None,
            };
        }
        Err(err) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: false,
                path: None,
                error: Some(err),
            };
        }
    };
    let path_str = picked.display().to_string();
    let bytes = text.into_bytes();
    match blocking(move || xcpc_app::file_transfer::write_atomic_file(&picked, &bytes)).await {
        Ok(Ok(())) => SaveReportResultJs {
            ok: true,
            cancelled: false,
            path: Some(path_str),
            error: None,
        },
        Ok(Err(err)) => SaveReportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            error: Some(err),
        },
        Err(err) => SaveReportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            error: Some(format!("save text task failed: {err}")),
        },
    }
}

pub(crate) async fn plugin_pick_file_dialog(
    extensions: Option<Vec<String>>,
    title: Option<String>,
) -> PluginPickFileResultJs {
    let mut dialog = OpenDialog::files().title(title.as_deref().unwrap_or("选择文件"));
    if let Some(exts) = extensions {
        let clean: Vec<String> = exts
            .into_iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        if !clean.is_empty() {
            let refs: Vec<&str> = clean.iter().map(String::as_str).collect();
            dialog = dialog.filter(FileFilter::new("Files", refs));
        }
    }
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(err) => {
            return PluginPickFileResultJs {
                ok: false,
                cancelled: false,
                error: Some(err),
                ..Default::default()
            };
        }
    };
    let Some(path) = picked else {
        return PluginPickFileResultJs {
            ok: false,
            cancelled: true,
            ..Default::default()
        };
    };
    match blocking(move || xcpc_app::file_transfer::read_plugin_picked_file(&path)).await {
        Ok(Ok((name, text, content_base64))) => PluginPickFileResultJs {
            ok: true,
            cancelled: false,
            name: Some(name),
            text,
            content_base64: Some(content_base64),
            error: None,
        },
        Ok(Err(err)) => PluginPickFileResultJs {
            ok: false,
            cancelled: false,
            error: Some(err),
            ..Default::default()
        },
        Err(err) => PluginPickFileResultJs {
            ok: false,
            cancelled: false,
            error: Some(format!("read file task failed: {err}")),
            ..Default::default()
        },
    }
}

pub(crate) async fn plugin_pick_files_dialog(
    extensions: Option<Vec<String>>,
    title: Option<String>,
    multiple: Option<bool>,
    max_bytes: Option<u32>,
) -> PluginPickFilesResultJs {
    let mut dialog = OpenDialog::files()
        .title(title.as_deref().unwrap_or("选择文件"))
        .multiple(multiple.unwrap_or(true));
    if let Some(exts) = extensions {
        let clean: Vec<String> = exts
            .into_iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        if !clean.is_empty() {
            let refs: Vec<&str> = clean.iter().map(String::as_str).collect();
            dialog = dialog.filter(FileFilter::new("Files", refs));
        }
    }
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) if !paths.is_empty() => paths,
        Ok(_) => {
            return PluginPickFilesResultJs {
                ok: false,
                cancelled: true,
                files: Vec::new(),
                error: None,
            };
        }
        Err(err) => {
            return PluginPickFilesResultJs {
                ok: false,
                cancelled: false,
                files: Vec::new(),
                error: Some(err),
            };
        }
    };

    match blocking(move || xcpc_app::file_transfer::read_plugin_picked_files(&picked, max_bytes))
        .await
    {
        Ok(Ok(files)) => PluginPickFilesResultJs {
            ok: true,
            cancelled: false,
            files,
            error: None,
        },
        Ok(Err(err)) => PluginPickFilesResultJs {
            ok: false,
            cancelled: false,
            files: Vec::new(),
            error: Some(err),
        },
        Err(err) => PluginPickFilesResultJs {
            ok: false,
            cancelled: false,
            files: Vec::new(),
            error: Some(format!("read files task failed: {err}")),
        },
    }
}

pub(crate) async fn next_plugin_change(this: Instance<Preview>) -> PluginWatchEventJs {
    let closed = || PluginWatchEventJs {
        kind: "closed".into(),
        paths: Vec::new(),
        changed_plugin_ids: Vec::new(),
    };
    if this.is_disposed() {
        return closed();
    }
    let rx = this.with(|p| p.app.state.ensure_plugin_watcher());
    let state = this.with(|p| p.app.state.clone());
    let Some(rx) = rx else {
        return closed();
    };
    blocking(move || {
        let guard = match rx.lock() {
            Ok(g) => g,
            Err(_) => return closed(),
        };
        match guard.recv() {
            Ok(ev) => {
                state.sync_engine_plugin_mounts();
                ev
            }
            Err(_) => closed(),
        }
    })
    .await
    .unwrap_or_else(|_| closed())
}

pub(crate) async fn plugin_run_command(
    this: Instance<Preview>,
    plugin_id: String,
    command_id: String,
    context_payload_json: String,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.plugin_run_command(&plugin_id, &command_id, &context_payload_json))
        .await
        .unwrap_or_else(|e| JsonReportResultJs::err("task", format!("run command failed: {e}")))
}

pub(crate) async fn plugin_run_importer(
    this: Instance<Preview>,
    plugin_id: String,
    importer_id: String,
    labels: Option<DialogLabelsJs>,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs::err("disposed", "preview disposed");
    }
    let exts = this.with(|p| {
        p.app
            .state
            .plugin_importer_extensions(&plugin_id, &importer_id)
    });
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "选择导入文件",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "导入",
    );
    let mut dialog = OpenDialog::files()
        .title(title)
        .button_label(button)
        .multiple(true);
    if !exts.is_empty() {
        let filter = label_or(
            labels.as_ref().and_then(|l| l.filter_label.as_deref()),
            "导入文件",
        );
        let ext_refs: Vec<&str> = exts.iter().map(String::as_str).collect();
        dialog = dialog.filter(FileFilter::new(filter, ext_refs));
    }
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) if !paths.is_empty() => paths,
        Ok(_) => return JsonReportResultJs::err("cancelled", "import cancelled"),
        Err(err) => return JsonReportResultJs::err("io", err),
    };
    if this.is_disposed() {
        return JsonReportResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.plugin_run_importer_paths(&plugin_id, &importer_id, &picked))
        .await
        .unwrap_or_else(|e| JsonReportResultJs::err("task", format!("run importer failed: {e}")))
}

pub(crate) async fn plugin_run_exporter(
    this: Instance<Preview>,
    plugin_id: String,
    exporter_id: String,
    kind: String,
    id: String,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.plugin_run_exporter(&plugin_id, &exporter_id, &kind, &id))
        .await
        .unwrap_or_else(|e| JsonReportResultJs::err("task", format!("run exporter failed: {e}")))
}
