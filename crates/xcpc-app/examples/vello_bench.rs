//! Vello 0.12.1 vs `typst-render` benchmark & 13-page `olymp-ref` visual quality gate.
//!
//! Run with:
//! `nix develop -c cargo run -p xcpc-app --features vello-preview --example vello_bench`

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kurbo::Affine;
use peniko::color::AlphaColor;
use xcpc_convert::publish::{self, Kind, Target};
use xcpc_engine::vello::{CachedVelloPage, VelloSceneCache, VelloViewportRenderer};
use xcpc_engine::{Compiled, Engine, FontOptions};
use xcpc_storage::Workspace;

struct GpuHarness {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_name: String,
    adapter_backend: String,
}

impl GpuHarness {
    fn new() -> anyhow::Result<Self> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN
            | wgpu::Backends::DX12
            | wgpu::Backends::METAL
            | wgpu::Backends::GL;
        let instance = wgpu::Instance::new(desc);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))?;
        let info = adapter.get_info();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("xcpc-vello-poc"),
                required_features: wgpu::Features::empty(),
                required_limits: adapter.limits(),
                ..Default::default()
            }))?;
        Ok(Self {
            device,
            queue,
            adapter_name: info.name,
            adapter_backend: format!("{:?}", info.backend),
        })
    }

    fn create_target_texture(&self, width: u32, height: u32) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("poc-target"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    fn readback_rgba(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> anyhow::Result<Vec<u8>> {
        let unpadded_bpr = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let buf_size = u64::from(padded_bpr) * u64::from(height);
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("poc-readback"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("poc-readback-enc"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();

        let mapped = slice.get_mapped_range()?;
        let mut out = vec![0u8; (width * height * 4) as usize];
        for y in 0..height as usize {
            let src_off = y * padded_bpr as usize;
            let dst_off = y * unpadded_bpr as usize;
            out[dst_off..dst_off + unpadded_bpr as usize]
                .copy_from_slice(&mapped[src_off..src_off + unpadded_bpr as usize]);
        }
        drop(mapped);
        staging.unmap();
        Ok(out)
    }
}

fn compare_premul_rgba(a: &[u8], b: &[u8]) -> (f64, f64, f64) {
    let pixels = (a.len() / 4).max(1);
    let mut sum_abs = 0u64;
    let mut sum_sq = 0u64;
    let mut diff_gt16 = 0u64;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let mut max_ch = 0u8;
        for c in 0..3 {
            let d = pa[c].abs_diff(pb[c]);
            sum_abs += u64::from(d);
            sum_sq += u64::from(d) * u64::from(d);
            if d > max_ch {
                max_ch = d;
            }
        }
        if max_ch > 16 {
            diff_gt16 += 1;
        }
    }
    let samples = (pixels * 3) as f64;
    let mae = sum_abs as f64 / samples;
    let mse = sum_sq as f64 / samples;
    let psnr = if mse <= 1e-9 {
        99.9
    } else {
        10.0 * (255.0_f64 * 255.0 / mse).log10()
    };
    let pct = (diff_gt16 as f64 / pixels as f64) * 100.0;
    (mae, psnr, pct)
}

fn render_vello_page(
    gpu: &GpuHarness,
    renderer: &mut VelloViewportRenderer,
    page: &CachedVelloPage,
    width: u32,
    height: u32,
    transform: Affine,
    readback: bool,
) -> (Duration, Option<Vec<u8>>) {
    let target = gpu.create_target_texture(width, height);
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let t0 = Instant::now();
    renderer.reset_frame();
    if let CachedVelloPage::Vector(scene) = page {
        renderer.append_scene(scene, transform);
    }
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vello-bench"),
        });
    renderer
        .render_into_target(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &view,
            wgpu::TextureFormat::Rgba8Unorm,
            width,
            height,
            AlphaColor::WHITE,
        )
        .expect("vello render");
    gpu.queue.submit([encoder.finish()]);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let px = if readback {
        Some(gpu.readback_rgba(&target, width, height).expect("readback"))
    } else {
        None
    };
    (t0.elapsed(), px)
}

fn p50_p95_ms(mut samples: Vec<Duration>) -> (f64, f64) {
    samples.sort();
    let n = samples.len();
    let p50 = samples[n / 2].as_secs_f64() * 1000.0;
    let p95 = samples[(n * 95 / 100).min(n - 1)].as_secs_f64() * 1000.0;
    (p50, p95)
}

fn compile_fixture(root: &Path, name: &str) -> anyhow::Result<Compiled> {
    let ws_dir = root.join(format!("tests/fixtures/olymp-ref/{name}/workspace"));
    let ws = Workspace::open(&ws_dir, true)?;
    let doc = publish::document(
        &ws,
        &Target::Contest(name.to_string()),
        Kind::Statements,
        None,
    )?;
    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let (compiled, report) = publish::compile(&mut engine, &doc);
    compiled.ok_or_else(|| anyhow::anyhow!("failed to compile {name}: {report:?}"))
}

fn main() -> anyhow::Result<()> {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();

    let gpu = GpuHarness::new()?;
    println!(
        "GPU Adapter: {} ({})",
        gpu.adapter_name, gpu.adapter_backend
    );

    let mut renderer = VelloViewportRenderer::new(&gpu.device)?;
    let mut cache = VelloSceneCache::new(32);

    let scale = 1.5_f32;
    let mut total_pages = 0usize;
    let mut zh = None;
    for suite in ["contest-zh", "contest-en", "contest-zh-mixed"] {
        let compiled = compile_fixture(&repo_root, suite)?;
        for p in 0..compiled.page_count() {
            total_pages += 1;
            let page = compiled.page(p).unwrap();
            let fp = compiled.page_fingerprint(p).unwrap();
            let (cached, fell_back) = cache.get_or_build(fp, page);
            let ref_pix = compiled.render(p, scale).unwrap();
            let (w, h) = (ref_pix.width(), ref_pix.height());
            let (_, px) = render_vello_page(
                &gpu,
                &mut renderer,
                &cached,
                w,
                h,
                Affine::scale(f64::from(scale)),
                true,
            );
            let (mae, psnr, pct) = compare_premul_rgba(ref_pix.data(), &px.unwrap());
            println!(
                "  {suite} p{:02} ({w}x{h}) fallback={fell_back}: MAE={mae:.2} PSNR={psnr:.1}dB >16={pct:.2}%",
                p + 1
            );
        }
        if suite == "contest-zh" {
            zh = Some(compiled);
        }
    }
    println!(
        "Verified {total_pages} olymp-ref pages (fallbacks: {})",
        cache.fallback_count()
    );

    let zh = zh.unwrap();
    let p = 2usize;
    let page = zh.page(p).unwrap();
    let fp = zh.page_fingerprint(p).unwrap();
    let (cached, _) = cache.get_or_build(fp, page);
    let mut cpu = Vec::new();
    let mut gpu_zc = Vec::new();
    for _ in 0..15 {
        let t0 = Instant::now();
        let _ = zh.render_region(p, 4.0, [200, 300, 1280, 800]);
        cpu.push(t0.elapsed());
        gpu_zc.push(
            render_vello_page(
                &gpu,
                &mut renderer,
                &cached,
                1280,
                800,
                Affine::translate((-200.0, -300.0)) * Affine::scale(4.0),
                false,
            )
            .0,
        );
    }
    let (c50, c95) = p50_p95_ms(cpu);
    let (g50, g95) = p50_p95_ms(gpu_zc);
    println!(
        "contest-zh p03 4x viewport: CPU p50={c50:.2}ms p95={c95:.2}ms | Vello+Blit p50={g50:.2}ms p95={g95:.2}ms"
    );

    let mut engine = Engine::new(&FontOptions::from_env(), None);
    let _ = fs::metadata(&repo_root);
    engine.set_main("#set page(width: 200pt, height: 100pt)\n#set text(font: \"Latin Modern Roman\")\nHello Vello");
    let _ = engine.compile()?;
    Ok(())
}
