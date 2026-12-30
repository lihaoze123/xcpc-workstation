//! Practice workbench and Competitive Companion receiver async bridge handlers.

use std::sync::Arc;

use nsh_core::prelude::*;
use xcpc_app::{
    CompanionEventJs, PracticeBundleResultJs, PracticeRunResultJs, PracticeStressOptionsJs,
    PracticeStressResultJs,
};

use crate::Preview;

pub(crate) async fn next_companion_event(this: Instance<Preview>) -> Option<CompanionEventJs> {
    if this.is_disposed() {
        return None;
    }
    let weak = this.with(|p| Arc::downgrade(&p.app.state));
    blocking(move || {
        let state = weak.upgrade()?;
        state.companion_next_event(std::time::Duration::from_secs(25))
    })
    .await
    .ok()
    .flatten()
}

pub(crate) async fn practice_stress_async(
    this: Instance<Preview>,
    dir: String,
    opts: Option<PracticeStressOptionsJs>,
) -> PracticeStressResultJs {
    if this.is_disposed() {
        return PracticeStressResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.practice_stress(&dir, opts))
        .await
        .unwrap_or_else(|e| PracticeStressResultJs::err("io", format!("stress task failed: {e}")))
}

pub(crate) async fn practice_bundle_async(
    this: Instance<Preview>,
    dir: String,
) -> PracticeBundleResultJs {
    if this.is_disposed() {
        return PracticeBundleResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.practice_bundle(&dir))
        .await
        .unwrap_or_else(|e| PracticeBundleResultJs::err("io", format!("bundle task failed: {e}")))
}

pub(crate) async fn practice_run_async(
    this: Instance<Preview>,
    dir: String,
    sanitize: bool,
) -> PracticeRunResultJs {
    if this.is_disposed() {
        return PracticeRunResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.practice_run(&dir, sanitize))
        .await
        .unwrap_or_else(|e| PracticeRunResultJs::err("io", format!("run task failed: {e}")))
}

pub(crate) async fn practice_wait_source_change(
    this: Instance<Preview>,
    dir: String,
    stamp: String,
    timeout_ms: u32,
) -> String {
    if this.is_disposed() {
        return stamp;
    }
    let weak = this.with(|p| Arc::downgrade(&p.app.state));
    blocking(move || {
        let deadline =
            std::time::Instant::now() + std::time::Duration::from_millis(u64::from(timeout_ms));
        loop {
            let Some(state) = weak.upgrade() else {
                return stamp;
            };
            let now = state.practice_source_stamp(&dir);
            drop(state);
            if now != stamp || std::time::Instant::now() >= deadline {
                return now;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    })
    .await
    .unwrap_or_default()
}
