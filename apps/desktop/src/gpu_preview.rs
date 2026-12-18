//! Single-viewport `nsh-gpu` (`GpuRenderer`) backed by classic `vello 0.12.1`.
//!
//! Renders only the 1–3 pages intersecting the visible viewport directly into
//! `GpuFrame::target` on NSH's dedicated render thread. Stays completely idle
//! (`animating() == false`) unless props change or a background Typst compile
//! triggers `GpuWaker::wake()`.

use std::sync::Arc;
use std::time::Instant;

use nsh_core::JsonValue;
use nsh_gpu::{GpuContext, GpuFrame, GpuRenderer};
use peniko::color::AlphaColor;
use xcpc_app::gpu_docs::{
    self, PreviewRendererMode, get_document, mark_gpu_available, reclaim_epoch, register_waker,
    renderer_mode, unregister_waker,
};
use xcpc_engine::vello::VelloViewportRenderer;

/// Single-viewport Typst document GPU renderer registered as `"xcpc/preview"`.
pub struct PreviewGpuRenderer {
    renderer: Option<VelloViewportRenderer>,
    waker_id: Option<u64>,
    last_reclaim_epoch: u64,
    emitted_ready: bool,
    // Camera & document props pushed from `<PreviewCanvas>`
    doc_key: String,
    zoom: f64,
    scroll_y: f64,
    pan_x: f64,
    top_pad: f64,
    gap: f64,
    dark: bool,
    revision: u64,
}

impl PreviewGpuRenderer {
    pub fn new() -> Self {
        Self {
            renderer: None,
            waker_id: None,
            last_reclaim_epoch: reclaim_epoch(),
            emitted_ready: false,
            doc_key: String::new(),
            zoom: 0.0,
            scroll_y: 0.0,
            pan_x: 0.0,
            top_pad: 28.0,
            gap: 16.0,
            dark: false,
            revision: 0,
        }
    }
}

impl Drop for PreviewGpuRenderer {
    fn drop(&mut self) {
        if let Some(id) = self.waker_id.take() {
            unregister_waker(id);
        }
    }
}

impl GpuRenderer for PreviewGpuRenderer {
    fn prepare(&mut self, cx: &GpuContext<'_>) {
        if renderer_mode() == PreviewRendererMode::Cpu {
            return;
        }
        match VelloViewportRenderer::new(cx.device()) {
            Ok(renderer) => {
                self.renderer = Some(renderer);
                let waker = cx.waker();
                let id = register_waker(Arc::new(move || waker.wake()));
                self.waker_id = Some(id);
                mark_gpu_available();
            }
            Err(err) => {
                xcpc_trace::log_warn(
                    "vello",
                    format!("GPU preview init failed, falling back to CPU: {err:?}"),
                    None,
                );
            }
        }
    }

    fn set_prop(&mut self, name: &str, value: Option<&JsonValue>) {
        match name {
            "docKey" => {
                self.doc_key = value
                    .and_then(JsonValue::as_str)
                    .unwrap_or_default()
                    .to_owned();
            }
            "zoom" => {
                if let Some(v) = value.and_then(JsonValue::as_f64) {
                    self.zoom = v;
                }
            }
            "scrollY" => {
                if let Some(v) = value.and_then(JsonValue::as_f64) {
                    self.scroll_y = v;
                }
            }
            "panX" => {
                if let Some(v) = value.and_then(JsonValue::as_f64) {
                    self.pan_x = v;
                }
            }
            "topPad" => {
                if let Some(v) = value.and_then(JsonValue::as_f64) {
                    self.top_pad = v;
                }
            }
            "gap" => {
                if let Some(v) = value.and_then(JsonValue::as_f64) {
                    self.gap = v;
                }
            }
            "dark" => {
                if let Some(v) = value.and_then(JsonValue::as_bool) {
                    self.dark = v;
                }
            }
            "revision" => {
                if let Some(v) = value.and_then(JsonValue::as_u64) {
                    self.revision = v;
                }
            }
            _ => {}
        }
    }

    fn set_animated_number(&mut self, name: &str, value: f64) {
        match name {
            "zoom" => self.zoom = value,
            "scrollY" => self.scroll_y = value,
            "panX" => self.pan_x = value,
            "topPad" => self.top_pad = value,
            "gap" => self.gap = value,
            _ => {}
        }
    }

    fn animating(&self) -> bool {
        false
    }

    fn render(&mut self, frame: &mut GpuFrame<'_>) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };

        let cur_epoch = reclaim_epoch();
        if cur_epoch != self.last_reclaim_epoch {
            self.last_reclaim_epoch = cur_epoch;
            renderer.release_intermediate();
        }

        let width = frame.width();
        let height = frame.height();
        if width == 0 || height == 0 {
            return;
        }

        let t0 = Instant::now();
        let dpi = f64::from(frame.scale().max(0.5));
        let vp_h_pt = f64::from(height) / dpi;

        renderer.reset_frame();

        let mut drawn_pages = 0usize;
        if self.zoom > 0.0
            && !self.doc_key.is_empty()
            && let Some(doc) = get_document(&self.doc_key)
        {
            let first_w_pt = doc.pages.first().map_or(0.0, |p| p.width_pt);
            let mut y_pt = self.top_pad;
            for page in &doc.pages {
                let page_h_vis = page.height_pt * self.zoom;
                let screen_y_pt = y_pt - self.scroll_y;
                // Cull pages outside the visible viewport (with 24pt shadow margin).
                if screen_y_pt + page_h_vis >= -24.0 && screen_y_pt <= vp_h_pt + 24.0 {
                    if let Some(content) = &page.content {
                        let screen_x_pt =
                            self.pan_x + (first_w_pt - page.width_pt) * self.zoom * 0.5;
                        renderer.draw_paper_page(
                            content,
                            screen_x_pt * dpi,
                            screen_y_pt * dpi,
                            page.width_pt,
                            page.height_pt,
                            self.zoom * dpi,
                            dpi,
                            self.dark,
                            f64::from(width),
                            f64::from(height),
                        );
                        drawn_pages += 1;
                    }
                }
                y_pt += page_h_vis + self.gap;
            }
        }

        let device = frame.device();
        let queue = frame.queue();
        let target = frame.target();
        let format = frame.format();
        // Split borrows via helper: copy handles before taking `&mut CommandEncoder`.
        let device_clone = device.clone();
        let queue_clone = queue.clone();
        let target_clone = target.clone();
        let res = renderer.render_into_target(
            &device_clone,
            &queue_clone,
            frame.encoder(),
            &target_clone,
            format,
            width,
            height,
            AlphaColor::<peniko::color::Srgb>::TRANSPARENT,
        );

        match res {
            Ok(()) => {
                if !self.emitted_ready {
                    self.emitted_ready = true;
                    frame.emit(
                        "ready",
                        serde_json::json!({
                            "backend": "vello",
                            "mode": gpu_docs::renderer_mode_str(),
                        }),
                    );
                }
                if drawn_pages > 0 {
                    let frame_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    xcpc_trace::instant("vello", "frame", || {
                        serde_json::json!({
                            "drawn_pages": drawn_pages,
                            "frame_ms": (frame_ms * 100.0).round() / 100.0,
                            "zoom": (self.zoom * 100.0).round() / 100.0,
                            "width": width,
                            "height": height,
                        })
                    });
                }
            }
            Err(err) => {
                xcpc_trace::log_warn(
                    "vello",
                    format!("GPU preview frame render error: {err:?}"),
                    None,
                );
            }
        }
    }
}
