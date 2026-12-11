//! Shared `wgpu` DX12 (`Dx12SwapchainKind::DxgiFromVisual` DirectComposition) + `al1h3n/liquid-rust`
//! + zero-CPU-during-spring dual-texture 2D UI renderer.

pub mod lucide;
pub mod overlay_2d;

use std::path::Path;

use bytemuck::{Pod, Zeroable};
use liquid_rust::{
    Color as LiquidColor, ContainerId, Frame, Glass, GlassId, Material, Rect,
    Renderer as LiquidRenderer, Scene, Shape, Spring, Vec2,
};
use notchly_core::{
    GlassMaterialConfig, GlassPreset, NotchMetrics, NotchPosition, NotchShape, RectF,
};
use notchly_platform::{BackdropSample, OverlayWindow};
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
};
use tracing::info;

use crate::overlay_2d::{CollapsedUiModel, ExpandedUiModel, Overlay2d};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaskUniforms {
    center_half: [f32; 4],
    shape_params: [f32; 4],
    shadow_fade: [f32; 4],
    bubble_center_half: [f32; 4],
    bubble_params: [f32; 4],
    corner_flags: [f32; 4],
}

/// Complete GPU rendering engine for Notchly's Dynamic Island overlay.
/// Uses DirectComposition (`DxgiFromVisual`) for zero-copy 60/120/144 Hz VSync presentation,
/// `al1h3n/liquid-rust` `Container` Smooth-Union Side Bubble, and dual pre-cached UI textures.
pub struct NotchRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    scale: f32,
    liquid: LiquidRenderer,
    scene: Scene,
    container_id: ContainerId,
    pill_id: GlassId,
    bubble_id: Option<GlassId>,
    notch_bar_id: Option<GlassId>,
    bubble_active: bool,
    shape: NotchShape,
    position: NotchPosition,
    preset: GlassPreset,
    glass_cfg: GlassMaterialConfig,
    album_tint: Option<[u8; 3]>,
    adapter_name: String,
    backdrop_tex: wgpu::Texture,
    backdrop_view: wgpu::TextureView,
    backdrop_dirty: bool,
    liquid_out_view: wgpu::TextureView,
    collapsed_ui_tex: wgpu::Texture,
    expanded_ui_tex: wgpu::Texture,
    ui_2d: Overlay2d,
    last_collapsed: Option<CollapsedUiModel>,
    last_expanded: Option<ExpandedUiModel>,
    mask_uniforms: wgpu::Buffer,
    composite_pipeline: wgpu::RenderPipeline,
    composite_bind_group: wgpu::BindGroup,
    frames_rendered: u64,
}

impl NotchRenderer {
    pub fn new(
        window: &OverlayWindow,
        backdrop: &BackdropSample,
        initial_pill: RectF,
        preset: GlassPreset,
        dark_backdrop: bool,
    ) -> Result<Self, String> {
        let mut instance_desc = wgpu::InstanceDescriptor::new_without_display_handle();
        instance_desc.backends = wgpu::Backends::DX12;
        instance_desc.backend_options.dx12.presentation_system =
            wgpu::Dx12SwapchainKind::DxgiFromVisual;
        let instance = wgpu::Instance::new(instance_desc);

        let mut win_handle = Win32WindowHandle::new(window.raw_hwnd());
        win_handle.hinstance = window.raw_hinstance();
        let surface = unsafe {
            instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(
                        RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
                    ),
                    raw_window_handle: RawWindowHandle::Win32(win_handle),
                })
                .map_err(|e| format!("create_surface_unsafe(DxgiFromVisual) failed: {e}"))?
        };

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .map_err(|e| format!("request_adapter failed: {e:?}"))?;

        let info = adapter.get_info();
        let adapter_name = info.name.clone();
        info!(
            adapter = %info.name,
            backend = ?info.backend,
            device_type = ?info.device_type,
            "Selected wgpu adapter (LowPower iGPU preference)"
        );

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Notchly Shared Device"),
            ..Default::default()
        }))
        .map_err(|e| format!("request_device failed: {e}"))?;

        let (phys_w, phys_h) = window.physical_size();
        let width = phys_w.max(1);
        let height = phys_h.max(1);
        let scale = window.scale_factor();

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| *f == wgpu::TextureFormat::Bgra8UnormSrgb)
            .or_else(|| caps.formats.iter().copied().find(|f| f.is_srgb()))
            .unwrap_or(caps.formats[0]);

        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            caps.alpha_modes[0]
        };

        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| "Surface unsupported by adapter".to_string())?;
        config.format = format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 2;
        config.alpha_mode = alpha_mode;
        surface.configure(&device, &config);

        info!(
            ?format,
            ?alpha_mode,
            width,
            height,
            scale,
            "Configured zero-copy DirectComposition swapchain"
        );

        let backdrop_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Notchly Backdrop"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        write_rgba_texture(
            &queue,
            &backdrop_tex,
            backdrop.width,
            backdrop.height,
            &backdrop.rgba,
        );
        let backdrop_view = backdrop_tex.create_view(&Default::default());

        let liquid_out_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Notchly Liquid Output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let liquid_out_view = liquid_out_tex.create_view(&Default::default());

        let make_ui_tex = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let collapsed_ui_tex = make_ui_tex("Notchly Collapsed UI");
        let expanded_ui_tex = make_ui_tex("Notchly Expanded UI");
        let collapsed_ui_view = collapsed_ui_tex.create_view(&Default::default());
        let expanded_ui_view = expanded_ui_tex.create_view(&Default::default());

        let mask_uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Notchly Mask Uniforms"),
            size: size_of::<MaskUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Notchly Linear Clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Notchly Composite Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/composite.wgsl").into()),
        });

        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Notchly Composite Pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_composite"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let composite_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Notchly Composite BindGroup"),
            layout: &composite_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: mask_uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&liquid_out_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&collapsed_ui_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&expanded_ui_view),
                },
            ],
        });

        let liquid = LiquidRenderer::new(&device, format);
        let mut scene = Scene::new();
        scene.appearance.dark = dark_backdrop;
        scene.appearance.transparency = 0.5;
        let container_id = scene.add_container(12.0, 0);
        // Intentionally do NOT enable `.interactive()` on the main panel glass:
        // liquid-rust's `.interactive()` triggers a full-surface white touch bloom + jelly squash
        // on every click inside the expanded panel. Interactions use crisp per-control feedback instead.
        let glass_cfg = match preset {
            GlassPreset::Frosted => GlassMaterialConfig::frosted_defaults(),
            GlassPreset::Clear => GlassMaterialConfig::clear_defaults(),
        };
        let pill_id = scene.add(
            Glass::new(to_liquid_rect(initial_pill))
                .shape(Shape::Capsule)
                .material(material_for_config(preset, glass_cfg, None))
                .container(container_id),
        );
        scene.place(pill_id, to_liquid_rect(initial_pill));

        Ok(Self {
            device,
            queue,
            surface,
            config,
            scale,
            liquid,
            scene,
            container_id,
            pill_id,
            bubble_id: None,
            notch_bar_id: None,
            bubble_active: false,
            shape: NotchShape::Capsule,
            position: NotchPosition::TopCenter,
            preset,
            glass_cfg,
            album_tint: None,
            adapter_name,
            backdrop_tex,
            backdrop_view,
            backdrop_dirty: true,
            liquid_out_view,
            collapsed_ui_tex,
            expanded_ui_tex,
            ui_2d: Overlay2d::new(width, height, scale),
            last_collapsed: None,
            last_expanded: None,
            mask_uniforms,
            composite_pipeline,
            composite_bind_group,
            frames_rendered: 0,
        })
    }

    pub fn update_backdrop_rgba(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
        dark_backdrop: bool,
    ) {
        if width == self.config.width && height == self.config.height {
            write_rgba_texture(&self.queue, &self.backdrop_tex, width, height, rgba);
            self.scene.appearance.dark = dark_backdrop;
            self.backdrop_dirty = true;
        }
    }

    pub fn set_pill_target(&mut self, rect: RectF, expanded: bool, expanded_radius: f32) {
        let shape = if expanded {
            Shape::Rounded(expanded_radius)
        } else {
            Shape::Capsule
        };
        self.scene.set_shape(self.pill_id, shape);
        let spring = if expanded {
            Spring::new(0.36, 0.14)
        } else {
            Spring::new(0.28, 0.0)
        };
        self.scene.set_frame_launched(
            self.pill_id,
            to_liquid_pill_rect(rect, self.shape, self.position),
            spring,
        );
    }

    pub fn set_collapsed_target(&mut self, rect: RectF) {
        self.scene.set_shape(self.pill_id, Shape::Capsule);
        self.scene.set_frame_with(
            self.pill_id,
            to_liquid_pill_rect(rect, self.shape, self.position),
            Spring::new(0.24, 0.08),
        );
    }

    pub fn set_position(&mut self, position: NotchPosition, target_rect: RectF) {
        if self.position != position {
            self.position = position;
            self.scene.place(
                self.pill_id,
                to_liquid_pill_rect(target_rect, self.shape, self.position),
            );
            if let Some(bar_id) = self.notch_bar_id {
                self.scene
                    .place(bar_id, notch_top_bar_rect(target_rect, self.position));
            }
        }
    }

    pub fn set_shape(&mut self, shape: NotchShape) {
        if self.shape != shape {
            let cur = self.current_pill_rect();
            self.shape = shape;
            self.scene.place(
                self.pill_id,
                to_liquid_pill_rect(cur, self.shape, self.position),
            );
            match shape {
                NotchShape::Notch => {
                    self.scene.set_container_spacing(self.container_id, 14.0);
                    let bar_rect = notch_top_bar_rect(cur, self.position);
                    let mat = material_for_config(self.preset, self.glass_cfg, self.album_tint);
                    let bar_id = match self.notch_bar_id {
                        Some(id) => {
                            self.scene.place(id, bar_rect);
                            id
                        }
                        None => {
                            let id = self.scene.add(
                                Glass::new(bar_rect)
                                    .shape(Shape::Rounded(0.0))
                                    .material(mat)
                                    .container(self.container_id),
                            );
                            self.scene.place(id, bar_rect);
                            id
                        }
                    };
                    self.notch_bar_id = Some(bar_id);
                }
                NotchShape::Capsule => {
                    self.scene.set_container_spacing(self.container_id, 12.0);
                    if let Some(bar_id) = self.notch_bar_id.take() {
                        self.scene.remove(bar_id);
                    }
                }
            }
        }
    }

    pub fn set_side_bubble(&mut self, target: Option<RectF>, _pill_rect: RectF) {
        match target {
            Some(r) => {
                self.bubble_active = true;
                if let Some(id) = self.bubble_id {
                    self.scene
                        .set_frame_with(id, to_liquid_rect(r), Spring::new(0.38, 0.16));
                } else {
                    let mat = material_for_config(self.preset, self.glass_cfg, self.album_tint);
                    let id = self.scene.expand_from(
                        self.pill_id,
                        Glass::new(to_liquid_rect(r))
                            .shape(Shape::Capsule)
                            .material(mat)
                            .container(self.container_id),
                        Spring::new(0.38, 0.16),
                    );
                    self.bubble_id = Some(id);
                }
            }
            None => {
                self.bubble_active = false;
                if let Some(id) = self.bubble_id {
                    self.scene
                        .collapse_into(id, self.pill_id, Spring::new(0.28, 0.0));
                }
            }
        }
    }

    pub fn current_bubble_rect(&self) -> RectF {
        self.bubble_id
            .and_then(|id| self.scene.current_frame(id))
            .map(from_liquid_rect)
            .unwrap_or_default()
    }

    pub fn set_preset(&mut self, preset: GlassPreset) {
        self.preset = preset;
        self.apply_current_material(0.30);
    }

    pub fn set_glass_material(&mut self, cfg: GlassMaterialConfig) {
        self.glass_cfg = cfg;
        self.apply_current_material(0.18);
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    fn apply_current_material(&mut self, response: f32) {
        let mat = material_for_config(self.preset, self.glass_cfg, self.album_tint);
        self.scene
            .set_material_with(self.pill_id, mat, Spring::new(response, 0.0));
        if let Some(id) = self.bubble_id {
            self.scene
                .set_material_with(id, mat, Spring::new(response, 0.0));
        }
        if let Some(bar_id) = self.notch_bar_id {
            self.scene
                .set_material_with(bar_id, mat, Spring::new(response, 0.0));
        }
    }

    pub fn set_album_tint(&mut self, rgb: Option<[u8; 3]>) {
        if self.album_tint == rgb {
            return;
        }
        self.album_tint = rgb;
        self.apply_current_material(0.45);
    }

    pub fn pointer_down(&mut self, x: f32, y: f32) {
        let _ = self.scene.pointer_down(Vec2::new(x, y));
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.scene.pointer_move(Vec2::new(x, y));
    }

    pub fn pointer_up(&mut self) {
        self.scene.pointer_up();
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let animating = self.scene.update(dt);
        if let Some(id) = self.bubble_id
            && self.scene.current_frame(id).is_none()
        {
            self.bubble_id = None;
        }
        animating
    }

    pub fn current_pill_rect(&self) -> RectF {
        let raw = self
            .scene
            .current_frame(self.pill_id)
            .map(from_liquid_rect)
            .unwrap_or(RectF::new(0.0, 0.0, 200.0, 32.0));
        from_liquid_pill_rect(raw, self.shape, self.position)
    }

    pub fn current_corner(&self) -> (f32, f32) {
        self.scene
            .current_corner(self.pill_id)
            .unwrap_or((15.0, 2.0))
    }

    pub fn frames_rendered(&self) -> u64 {
        self.frames_rendered
    }

    /// Ensures the cached collapsed and/or expanded UI textures are up to date (ONLY re-rasterizes
    /// on actual data/tab/hover changes — NEVER during spring frame interpolation!).
    pub fn sync_ui_caches(
        &mut self,
        collapsed: Option<&CollapsedUiModel>,
        expanded: Option<&ExpandedUiModel>,
        metrics: &NotchMetrics,
    ) {
        if let Some(col) = collapsed
            && self.last_collapsed.as_ref() != Some(col)
        {
            self.ui_2d.render_collapsed(col);
            write_rgba_texture(
                &self.queue,
                &self.collapsed_ui_tex,
                self.config.width,
                self.config.height,
                self.ui_2d.pixels(),
            );
            self.last_collapsed = Some(col.clone());
        }
        if let Some(exp) = expanded
            && self.last_expanded.as_ref() != Some(exp)
        {
            self.ui_2d.render_expanded(exp, metrics);
            write_rgba_texture(
                &self.queue,
                &self.expanded_ui_tex,
                self.config.width,
                self.config.height,
                self.ui_2d.pixels(),
            );
            self.last_expanded = Some(exp.clone());
        }
    }

    /// Zero-copy GPU presentation to the DirectComposition swapchain.
    pub fn render_frame(&mut self, expand_t: f32) {
        let t0 = std::time::Instant::now();
        let surface_tex = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            _ => return,
        };
        let t_acq = t0.elapsed();
        let target_view = surface_tex.texture.create_view(&Default::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Notchly Frame Encoder"),
            });
        self.encode_frame(&mut encoder, &target_view, expand_t);
        let t_enc = t0.elapsed();
        self.queue.submit([encoder.finish()]);
        self.queue.present(surface_tex);
        let t_tot = t0.elapsed();
        self.frames_rendered += 1;
        if std::env::var_os("NOTCHLY_PROFILE").is_some() && self.frames_rendered <= 40 {
            info!(
                frame = self.frames_rendered,
                acq_ms = format_args!("{:.2}", t_acq.as_secs_f64() * 1000.0),
                enc_ms = format_args!("{:.2}", (t_enc - t_acq).as_secs_f64() * 1000.0),
                pres_ms = format_args!("{:.2}", (t_tot - t_enc).as_secs_f64() * 1000.0),
                tot_ms = format_args!("{:.2}", t_tot.as_secs_f64() * 1000.0),
                "Frame timing"
            );
        }
    }

    /// Offscreen diagnostic PNG dump for automated visual inspection of every Notch tab/state.
    pub fn dump_frame_png(&mut self, expand_t: f32, out_path: &Path) -> Result<(), String> {
        let w = self.config.width;
        let h = self.config.height;
        let readback_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Notchly Readback Tex"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let readback_view = readback_tex.create_view(&Default::default());

        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Notchly Readback Buffer"),
            size: (padded_bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Notchly Dump Encoder"),
            });
        self.encode_frame(&mut encoder, &readback_view, expand_t);
        encoder.copy_texture_to_buffer(
            readback_tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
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
        rx.recv()
            .map_err(|e| format!("map recv failed: {e}"))?
            .map_err(|e| format!("map_async failed: {e:?}"))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|e| format!("get_mapped_range failed: {e:?}"))?;
        let is_bgra = matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let row = &mapped[(y * padded_bpr) as usize..(y * padded_bpr + unpadded_bpr) as usize];
            for px in row.as_chunks::<4>().0 {
                if is_bgra {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                } else {
                    rgba.extend_from_slice(px);
                }
            }
        }
        drop(mapped);
        staging.unmap();

        let img = image::RgbaImage::from_raw(w, h, rgba)
            .ok_or_else(|| "Failed to build RgbaImage".to_string())?;
        img.save(out_path)
            .map_err(|e| format!("Failed to save dump PNG: {e}"))?;
        info!(path = %out_path.display(), "Saved GPU diagnostic frame PNG");
        Ok(())
    }

    fn encode_frame(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        expand_t: f32,
    ) {
        let cur = self.current_pill_rect();
        let (corner_r, corner_n) = self.current_corner();
        let s = self.scale;

        if let Some(bar_id) = self.notch_bar_id {
            self.scene
                .place(bar_id, notch_top_bar_rect(cur, self.position));
        }

        // Remove any lingering bubble if the panel expanded so it never distorts the panel rim.
        if expand_t >= 0.2
            && !self.bubble_active
            && let Some(id) = self.bubble_id.take()
        {
            self.scene.remove(id);
        }

        let (bubble, b_r, b_n, bubble_alpha) = if let Some(id) = self.bubble_id {
            if let Some(frame) = self.scene.current_frame(id) {
                let b = from_liquid_rect(frame);
                let (br, bn) = self.scene.current_corner(id).unwrap_or((14.0, 2.0));
                let vis = self.bubble_active || b.right() > cur.right() + 1.5;
                let alpha = if vis && expand_t < 0.2 { 1.0 } else { 0.0 };
                (b, br, bn, alpha)
            } else {
                (RectF::default(), 14.0, 2.0, 0.0)
            }
        } else {
            (RectF::default(), 14.0, 2.0, 0.0)
        };
        let ear_k = if self.shape == NotchShape::Notch {
            14.0 * s
        } else {
            0.0
        };

        // Crisp Apple cross-fade: collapsed fades out early, expanded fades in cleanly once open.
        let col_alpha = (1.0 - expand_t * 2.4).clamp(0.0, 1.0);
        let exp_alpha = ((expand_t - 0.32) / 0.68).clamp(0.0, 1.0);

        let pos_mode = match self.position {
            NotchPosition::TopLeft => -1.0,
            NotchPosition::TopCenter => 0.0,
            NotchPosition::TopRight => 1.0,
        };

        let uniforms = MaskUniforms {
            center_half: [
                cur.center_x() * s,
                cur.center_y() * s,
                cur.width * 0.5 * s,
                cur.height * 0.5 * s,
            ],
            shape_params: [
                corner_r * s,
                corner_n,
                ear_k,
                if self.glass_cfg.use_custom {
                    self.glass_cfg.shadow_opacity.clamp(0.0, 0.5)
                } else {
                    0.24
                },
            ],
            shadow_fade: [6.0 * s, 9.0 * s, col_alpha, exp_alpha],
            bubble_center_half: [
                bubble.center_x() * s,
                bubble.center_y() * s,
                bubble.width * 0.5 * s,
                bubble.height * 0.5 * s,
            ],
            bubble_params: [b_r * s, b_n, 12.0 * s, bubble_alpha],
            corner_flags: [pos_mode, self.config.width as f32, 0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.mask_uniforms, 0, bytemuck::bytes_of(&uniforms));

        let frame = Frame {
            content: &self.backdrop_view,
            target: &self.liquid_out_view,
            size: (self.config.width, self.config.height),
            scale: self.scale,
            content_changed: self.backdrop_dirty,
        };
        self.liquid
            .render(&self.device, &self.queue, encoder, &frame, &self.scene);
        self.backdrop_dirty = false;

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Notchly Transparent Composite Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &self.composite_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn material_for_config(
    preset: GlassPreset,
    cfg: GlassMaterialConfig,
    album_tint: Option<[u8; 3]>,
) -> Material {
    let tint_alpha = if cfg.use_custom {
        cfg.tint_strength.clamp(0.0, 0.45)
    } else {
        0.18
    };
    let tint = album_tint.map(|[r, g, b]| LiquidColor {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: tint_alpha,
    });
    if cfg.use_custom {
        let mut m = match preset {
            GlassPreset::Frosted => Material::regular(),
            GlassPreset::Clear => Material::clear(),
        };
        m.refraction = cfg.refraction.clamp(0.0, 1.2);
        m.depth = cfg.depth.clamp(4.0, 44.0);
        m.dispersion = cfg.dispersion.clamp(0.0, 1.0);
        m.frost = cfg.frost.clamp(0.0, 28.0);
        m.specular = cfg.specular.clamp(0.0, 1.0);
        m.rim = cfg.rim.clamp(0.0, 0.8);
        m.hairline = cfg.hairline.clamp(0.0, 0.6);
        m.dark_tone.lift = 0.05;
        m.tint = tint;
        return m;
    }
    match preset {
        GlassPreset::Frosted => {
            let mut m = Material::regular();
            m.refraction = 0.78;
            m.depth = 22.0;
            m.dispersion = 0.28;
            m.frost = 11.0;
            m.specular = 0.48;
            m.rim = 0.24;
            m.hairline = 0.18;
            m.dark_tone.lift = 0.05;
            m.tint = tint;
            m
        }
        GlassPreset::Clear => {
            let mut m = Material::clear();
            m.refraction = 0.86;
            m.depth = 26.0;
            m.dispersion = 0.36;
            m.frost = 3.5;
            m.specular = 0.56;
            m.rim = 0.28;
            m.hairline = 0.20;
            m.dark_tone.lift = 0.06;
            m.tint = tint;
            m
        }
    }
}

const NOTCH_TOP_BLEED: f32 = 18.0;

fn to_liquid_rect(r: RectF) -> Rect {
    Rect::new(r.x, r.y, r.width, r.height)
}

fn from_liquid_rect(r: Rect) -> RectF {
    RectF::new(r.x, r.y, r.width, r.height)
}

fn notch_top_bar_rect(cur: RectF, position: NotchPosition) -> Rect {
    // Hidden top bezel bar above y = 0 that smooth-unions with the hanging notch body
    // inside liquid-rust's Container to produce genuine concave flared MacBook Notch ears!
    match position {
        NotchPosition::TopLeft => Rect::new(cur.x - 24.0, -24.0, cur.width + 52.0, 24.0),
        NotchPosition::TopCenter => Rect::new(cur.x - 28.0, -24.0, cur.width + 56.0, 24.0),
        NotchPosition::TopRight => Rect::new(cur.x - 28.0, -24.0, cur.width + 52.0, 24.0),
    }
}

fn to_liquid_pill_rect(r: RectF, shape: NotchShape, position: NotchPosition) -> Rect {
    match shape {
        NotchShape::Capsule => to_liquid_rect(r),
        NotchShape::Notch => match position {
            NotchPosition::TopLeft => Rect::new(
                r.x - NOTCH_TOP_BLEED,
                r.y - NOTCH_TOP_BLEED,
                r.width + NOTCH_TOP_BLEED,
                r.height + NOTCH_TOP_BLEED,
            ),
            NotchPosition::TopCenter => Rect::new(
                r.x,
                r.y - NOTCH_TOP_BLEED,
                r.width,
                r.height + NOTCH_TOP_BLEED,
            ),
            NotchPosition::TopRight => Rect::new(
                r.x,
                r.y - NOTCH_TOP_BLEED,
                r.width + NOTCH_TOP_BLEED,
                r.height + NOTCH_TOP_BLEED,
            ),
        },
    }
}

fn from_liquid_pill_rect(r: RectF, shape: NotchShape, position: NotchPosition) -> RectF {
    match shape {
        NotchShape::Capsule => r,
        NotchShape::Notch => match position {
            NotchPosition::TopLeft => RectF::new(
                r.x + NOTCH_TOP_BLEED,
                r.y + NOTCH_TOP_BLEED,
                (r.width - NOTCH_TOP_BLEED).max(16.0),
                (r.height - NOTCH_TOP_BLEED).max(16.0),
            ),
            NotchPosition::TopCenter => RectF::new(
                r.x,
                r.y + NOTCH_TOP_BLEED,
                r.width,
                (r.height - NOTCH_TOP_BLEED).max(16.0),
            ),
            NotchPosition::TopRight => RectF::new(
                r.x,
                r.y + NOTCH_TOP_BLEED,
                (r.width - NOTCH_TOP_BLEED).max(16.0),
                (r.height - NOTCH_TOP_BLEED).max(16.0),
            ),
        },
    }
}

fn write_rgba_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    rgba: &[u8],
) {
    queue.write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
