//! Built-in AI assistant settings, credentials, sessions, streaming turns, and image picker bridge.

use std::path::PathBuf;
use std::sync::Arc;

use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use xcpc_agent::DesktopAgentHandle;
use xcpc_agent::desktop_runtime::DesktopAgentRuntime;
use xcpc_app::{
    ActionResult, AiCompactSessionRequestJs, AiCompactSessionResultJs, AiConfigJs,
    AiConnectionTestResultJs, AiDeleteSessionResultJs, AiDesktopEventJs, AiFetchModelsResultJs,
    AiFileListResultJs, AiLoadedSessionResultJs, AiPickImageResultJs, AiProbeRequestJs,
    AiSessionListResultJs, AiSessionSummaryResultJs, AiSetApiKeyResultJs, AiSettingsResultJs,
    AiSkillListResultJs, AiStartTurnRequestJs, AiStartTurnResultJs, DialogLabelsJs,
};

use crate::Preview;
use crate::bridge::label_or;

fn ai_session_ctx(
    this: &Instance<Preview>,
) -> (Arc<DesktopAgentRuntime>, Option<PathBuf>, Option<PathBuf>) {
    this.with(|p| {
        (
            p.ai.runtime(),
            p.app.state.data_dir.clone(),
            p.app.state.workspace_root(),
        )
    })
}

pub(crate) async fn ai_get_settings_async(this: Instance<Preview>) -> AiSettingsResultJs {
    if this.is_disposed() {
        return AiSettingsResultJs::err("disposed", "preview disposed");
    }
    let data_dir = this.with(|p| p.app.state.data_dir.clone());
    blocking(move || DesktopAgentHandle::get_settings(data_dir.as_deref()))
        .await
        .unwrap_or_else(|e| AiSettingsResultJs::err("io", format!("ai settings task failed: {e}")))
}

pub(crate) async fn ai_save_config_async(
    this: Instance<Preview>,
    config: AiConfigJs,
) -> AiSettingsResultJs {
    if this.is_disposed() {
        return AiSettingsResultJs::err("disposed", "preview disposed");
    }
    let data_dir = this.with(|p| p.app.state.data_dir.clone());
    blocking(move || DesktopAgentHandle::save_settings(data_dir.as_deref(), config))
        .await
        .unwrap_or_else(|e| AiSettingsResultJs::err("io", format!("ai save task failed: {e}")))
}

pub(crate) async fn ai_set_api_key_async(
    this: Instance<Preview>,
    provider_id: String,
    api_key: String,
) -> AiSetApiKeyResultJs {
    if this.is_disposed() {
        return AiSetApiKeyResultJs::err("disposed", "preview disposed");
    }
    let data_dir = this.with(|p| p.app.state.data_dir.clone());
    blocking(move || {
        DesktopAgentHandle::set_provider_api_key(data_dir.as_deref(), &provider_id, &api_key)
    })
    .await
    .unwrap_or_else(|e| AiSetApiKeyResultJs::err("io", format!("ai credential task failed: {e}")))
}

pub(crate) async fn ai_test_connection_async(
    this: Instance<Preview>,
    req: AiProbeRequestJs,
) -> AiConnectionTestResultJs {
    if this.is_disposed() {
        return AiConnectionTestResultJs::err("disposed", "preview disposed");
    }
    let data_dir = this.with(|p| p.app.state.data_dir.clone());
    DesktopAgentHandle::test_provider_connection(data_dir, req).await
}

pub(crate) async fn ai_fetch_models_async(
    this: Instance<Preview>,
    req: AiProbeRequestJs,
) -> AiFetchModelsResultJs {
    if this.is_disposed() {
        return AiFetchModelsResultJs::err("disposed", "preview disposed");
    }
    let data_dir = this.with(|p| p.app.state.data_dir.clone());
    DesktopAgentHandle::fetch_provider_models(data_dir, req).await
}

pub(crate) async fn open_ai_config_file(this: Instance<Preview>) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "preview disposed");
    }
    let ensured =
        this.with(|p| DesktopAgentHandle::ensure_config_file(p.app.state.data_dir.as_deref()));
    let path = match ensured {
        Ok(p) => p,
        Err(e) => return ActionResult::err("io", e),
    };
    match reveal_path(path).await {
        Ok(()) => ActionResult::ok(),
        Err(e) => ActionResult::err("io", e),
    }
}

pub(crate) async fn ai_list_sessions_async(this: Instance<Preview>) -> AiSessionListResultJs {
    if this.is_disposed() {
        return AiSessionListResultJs::err("disposed", "preview disposed");
    }
    let (rt, data_dir, ws_root) = ai_session_ctx(&this);
    blocking(move || rt.list_sessions(data_dir.as_deref(), ws_root.as_deref()))
        .await
        .unwrap_or_else(|e| AiSessionListResultJs::err("io", format!("list sessions failed: {e}")))
}

pub(crate) async fn ai_create_session_async(
    this: Instance<Preview>,
    provider_id: Option<String>,
    model_id: Option<String>,
) -> AiSessionSummaryResultJs {
    if this.is_disposed() {
        return AiSessionSummaryResultJs::err("disposed", "preview disposed");
    }
    let (rt, data_dir, ws_root) = ai_session_ctx(&this);
    blocking(move || {
        rt.create_session(
            data_dir.as_deref(),
            ws_root.as_deref(),
            provider_id.as_deref(),
            model_id.as_deref(),
        )
    })
    .await
    .unwrap_or_else(|e| AiSessionSummaryResultJs::err("io", format!("create session failed: {e}")))
}

pub(crate) async fn ai_load_session_async(
    this: Instance<Preview>,
    session_id: String,
) -> AiLoadedSessionResultJs {
    if this.is_disposed() {
        return AiLoadedSessionResultJs::err("disposed", "preview disposed");
    }
    let (rt, data_dir, ws_root) = ai_session_ctx(&this);
    blocking(move || rt.load_session(data_dir.as_deref(), ws_root.as_deref(), &session_id))
        .await
        .unwrap_or_else(|e| AiLoadedSessionResultJs::err("io", format!("load session failed: {e}")))
}

pub(crate) async fn ai_delete_session_async(
    this: Instance<Preview>,
    session_id: String,
) -> AiDeleteSessionResultJs {
    if this.is_disposed() {
        return AiDeleteSessionResultJs::err("disposed", "preview disposed");
    }
    let (rt, data_dir, ws_root) = ai_session_ctx(&this);
    blocking(move || rt.delete_session(data_dir.as_deref(), ws_root.as_deref(), &session_id))
        .await
        .unwrap_or_else(|e| {
            AiDeleteSessionResultJs::err("io", format!("delete session failed: {e}"))
        })
}

pub(crate) async fn ai_list_skills_async(this: Instance<Preview>) -> AiSkillListResultJs {
    if this.is_disposed() {
        return AiSkillListResultJs::err("disposed", "preview disposed");
    }
    let (rt, data_dir, ws_root) = ai_session_ctx(&this);
    blocking(move || rt.list_skills(data_dir.as_deref(), ws_root.as_deref()))
        .await
        .unwrap_or_else(|e| AiSkillListResultJs::err("io", format!("list skills failed: {e}")))
}

pub(crate) async fn ai_list_files_async(
    this: Instance<Preview>,
    query: String,
) -> AiFileListResultJs {
    if this.is_disposed() {
        return AiFileListResultJs::err("disposed", "preview disposed");
    }
    let (rt, ws_root, practice_root) = this.with(|p| {
        (
            p.ai.runtime(),
            p.app.state.workspace_root(),
            p.app.state.practice_root(),
        )
    });
    blocking(move || {
        rt.list_workspace_files(ws_root.as_deref(), practice_root.as_deref(), &query, 24)
    })
    .await
    .unwrap_or_else(|e| AiFileListResultJs::err("io", e.to_string()))
}

pub(crate) async fn ai_start_turn_async(
    this: Instance<Preview>,
    req: AiStartTurnRequestJs,
) -> AiStartTurnResultJs {
    if this.is_disposed() {
        return AiStartTurnResultJs::err("disposed", "preview disposed");
    }
    let (rt, data_dir, ws_root, practice_root) = this.with(|p| {
        (
            p.ai.runtime(),
            p.app.state.data_dir.clone(),
            p.app.state.workspace_root(),
            p.app.state.practice_root(),
        )
    });
    rt.start_turn(data_dir, ws_root, practice_root, Default::default(), req)
        .await
}

pub(crate) async fn ai_next_event_async(this: Instance<Preview>) -> Option<AiDesktopEventJs> {
    if this.is_disposed() {
        return None;
    }
    let rt = this.with(|p| p.ai.initialized_runtime())?;
    rt.next_event().await
}

pub(crate) async fn ai_compact_session_async(
    this: Instance<Preview>,
    req: AiCompactSessionRequestJs,
) -> AiCompactSessionResultJs {
    if this.is_disposed() {
        return AiCompactSessionResultJs::err("disposed", "preview disposed");
    }
    let (rt, data_dir, ws_root) = ai_session_ctx(&this);
    rt.compact_session(data_dir, ws_root, req).await
}

pub(crate) async fn ai_pick_image_async(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> AiPickImageResultJs {
    if this.is_disposed() {
        return AiPickImageResultJs::err("disposed", "preview disposed");
    }
    let title = label_or(labels.as_ref().and_then(|l| l.title.as_deref()), "添加图片");
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "选择",
    );
    let filter_label = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "Images",
    );
    let dialog = OpenDialog::files()
        .title(title)
        .button_label(button)
        .filter(FileFilter::new(
            filter_label,
            ["png", "jpg", "jpeg", "webp"],
        ));
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => match paths.into_iter().next() {
            Some(p) => p,
            None => return AiPickImageResultJs::cancelled(),
        },
        Ok(None) => return AiPickImageResultJs::cancelled(),
        Err(e) => return AiPickImageResultJs::err("io", format!("选择图片失败：{e}")),
    };
    blocking(move || xcpc_app::file_transfer::read_image_attachment(&picked))
        .await
        .unwrap_or_else(|e| AiPickImageResultJs::err("io", format!("读取图片任务失败：{e}")))
}
