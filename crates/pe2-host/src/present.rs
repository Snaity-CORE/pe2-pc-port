//! Shows the game's picture in the window through the graphics card,
//! letterboxed at 4:3: the hardware layer's latched picture, already on the
//! card, or else the CPU's (sent as a texture). Optionally as a CRT
//! television would ([video] crt): scanlines and an aperture grille; and
//! at whole multiples of its height ([video] integer_scaling).

use std::sync::Arc;

use winit::window::Window;

use crate::gfx::Gfx;

const SHADER: &str = r#"
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// One triangle covering the viewport.
@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let xy = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Out;
    o.pos = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(xy.x, 1.0 - xy.y);
    return o;
}

@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
// x: the console's lines in the picture (240, or 480 interlaced); y: 1 to
// take whole texels (the picture shown at whole multiples of its size);
// z, w: the picture's size in texels.
@group(0) @binding(2) var<uniform> params: vec4<f32>;
// The 16:9 view ([video] widescreen): x, the 4:3 frame's part of the width shown
// (1: the window is the picture's), which is also the part of the
// picture's height the enlarged scene shows; y, where that part starts; z,
// 1 when wide: the scene enlarged to fill the width, the interface (`ui`)
// in the 4:3 frame over it. Otherwise the picture is in the 4:3 frame.
@group(0) @binding(3) var<uniform> crop: vec4<f32>;
// The interface drawn apart from the scene, premultiplied (runtime/gpu/
// layers.rs): the scene shows through by 1 - alpha.
@group(0) @binding(4) var ui: texture_2d<f32>;

// The hardware layer keeps channels in the console's scale (5 bits times
// 8, up to 248): `gain` brings them to the full range.
override gain: f32 = 1.0;
// A CRT television's look.
override crt: bool = false;

// How much of a scanline's light reaches `d` lines from its centre: a
// gaussian beam, wider where the line is brighter, as a tube's spot is.
fn beam(d: f32, c: vec3<f32>) -> f32 {
    let luma = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let sigma = mix(0.26, 0.42, luma);
    return exp(-(d * d) / (2.0 * sigma * sigma));
}

@fragment
fn fs(input: Out) -> @location(0) vec4<f32> {
    var o = input;
    let wide = crop.z > 0.5;
    // Where this point is in the 4:3 frame.
    let framed = vec2<f32>((o.uv.x - (1.0 - crop.x) * 0.5) / crop.x, o.uv.y);
    let in_frame = framed.x >= 0.0 && framed.x <= 1.0;
    if (wide) {
        o.uv.y = crop.y + o.uv.y * crop.x;
    } else {
        o.uv.x = clamp(framed.x, 0.0, 1.0);
    }
    var c: vec3<f32>;
    if (crt) {
        // The two scanlines around this point, each sampled at its centre
        // and weighted by its beam.
        let n = params.x;
        let y = o.uv.y * n - 0.5;
        let i = floor(y);
        let f = y - i;
        let c0 = textureSample(frame, smp, vec2<f32>(o.uv.x, (i + 0.5) / n)).rgb * gain;
        let c1 = textureSample(frame, smp, vec2<f32>(o.uv.x, (i + 1.5) / n)).rgb * gain;
        c = (c0 * beam(f, c0) + c1 * beam(1.0 - f, c1)) * 1.45;
        // Aperture grille: alternate red, green and blue stripes, column by
        // column of the window.
        let col = u32(o.pos.x) % 3u;
        let mask = select(select(vec3<f32>(0.82, 0.82, 1.08), vec3<f32>(0.82, 1.08, 0.82), col == 1u),
                          vec3<f32>(1.08, 0.82, 0.82), col == 0u);
        c = c * mask;
    } else if (params.y > 0.5) {
        let size = params.zw;
        c = textureLoad(frame, vec2<i32>(min(floor(o.uv * size), size - 1.0)), 0).rgb * gain;
    } else {
        c = textureSample(frame, smp, o.uv).rgb * gain;
    }
    if (wide && in_frame) {
        let l = textureSampleLevel(ui, smp, framed, 0.0);
        c = l.rgb * gain + (1.0 - l.a) * c;
    }
    if (!wide && !in_frame) {
        c = vec3<f32>(0.0);
    }
    return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

/// Looking up or down in the 16:9 view, to see what it crops: PgUp and
/// PgDn held (unless bound to buttons), and the right stick's vertical
/// axis, up positive (gamepad.rs, as f32 bits).
pub static LOOK_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static LOOK_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static LOOK_STICK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Where looking is wanted, -1 (all the way down) to 1 (up): the keys,
/// else the stick past a dead zone; 0 when let go.
fn look_wanted() -> f32 {
    use std::sync::atomic::Ordering::Relaxed;
    const DEAD: f32 = 0.25;
    match (LOOK_UP.load(Relaxed), LOOK_DOWN.load(Relaxed)) {
        (true, false) => return 1.0,
        (false, true) => return -1.0,
        _ => {}
    }
    let y = f32::from_bits(LOOK_STICK.load(Relaxed));
    if y.abs() <= DEAD { 0.0 } else { y.signum() * ((y.abs() - DEAD) / (1.0 - DEAD)).min(1.0) }
}

/// A bind group of the hardware layer's picture: its size, the interface's
/// (when drawn apart), and the group.
type CardBind = ((u32, u32), Option<(u32, u32)>, wgpu::BindGroup);

pub struct Presenter {
    gfx: &'static Gfx,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// For CPU pictures, and for the hardware layer's (with the gain); each
    /// without and with the CRT look (a setting that may change at any
    /// time).
    pipeline: [wgpu::RenderPipeline; 2],
    card_pipeline: [wgpu::RenderPipeline; 2],
    /// The shader's parameters (see `params` there), and what they hold.
    params: wgpu::Buffer,
    params_now: [f32; 4],
    /// The shader's crop (see `crop` there), and what it holds.
    crop: wgpu::Buffer,
    crop_now: [f32; 4],
    /// Where the 16:9 view looks, -1 down to 1 up, easing toward
    /// `look_wanted` (back to the middle when let go).
    look: f32,
    /// The bind group of the hardware layer's picture, by its size and
    /// the interface's (when drawn apart).
    card: Option<CardBind>,
    /// Bound as the interface when there is none: transparent.
    no_ui: wgpu::TextureView,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The picture's texture, its size and its bind group.
    frame: Option<(wgpu::Texture, (u32, u32), wgpu::BindGroup)>,
    pixels: Vec<u32>,
    /// The surface wants configuring again (it said it was suboptimal):
    /// done before the next frame, never while one of its frames is held.
    stale: bool,
}

impl Presenter {
    pub fn new(gfx: &'static Gfx, window: Arc<Window>) -> Option<Presenter> {
        let size = window.inner_size();
        let surface = match gfx.instance.create_surface(window) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("pe2: window surface: {err}");
                return None;
            }
        };
        let caps = surface.get_capabilities(&gfx.adapter);
        // The picture's values are already gamma-encoded: an sRGB target
        // would encode them again.
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).or(caps.formats.first().copied())?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&gfx.device, &config);

        let device = &gfx.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("present"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("present"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let crop = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("present crop"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gfx.queue.write_buffer(&crop, 0, &[1.0f32, 0.0, 0.0, 0.0].map(f32::to_le_bytes).concat());
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("present params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("present"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let make_pipeline = |constants: &[(&str, f64)]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("present"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions { constants, ..Default::default() },
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = [0.0, 1.0].map(|crt| make_pipeline(&[("crt", crt)]));
        let card_pipeline = [0.0, 1.0].map(|crt| make_pipeline(&[("gain", 255.0 / 248.0), ("crt", crt)]));
        // Nearest texels when the window is an integer multiple of the
        // picture; linear smooths other sizes.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("present"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // Created zeroed: nothing drawn.
        let no_ui = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("no interface"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        Some(Presenter {
            gfx,
            surface,
            config,
            pipeline,
            card_pipeline,
            params,
            params_now: [0.0; 4],
            crop,
            crop_now: [1.0, 0.0, 0.0, 0.0],
            look: 0.0,
            card: None,
            no_ui,
            layout,
            sampler,
            frame: None,
            pixels: Vec::new(),
            stale: false,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.gfx.device, &self.config);
    }

    /// Draws the latched picture, letterboxed; false while there is none.
    pub fn present(&mut self) -> bool {
        // The PE2PC screen before the game starts (splash.rs).
        if let Some(level) = crate::splash::level()
            && let Some((picture, w, h)) = crate::splash::picture()
        {
            let scale = |c: u32| ((c as f32 * level) as u32).min(255);
            self.pixels.clear();
            self.pixels.extend(
                picture.iter().map(|&p| (scale(p >> 16 & 0xFF) << 16) | (scale(p >> 8 & 0xFF) << 8) | scale(p & 0xFF)),
            );
            self.show_pixels(*w, *h);
            return true;
        }
        if crate::runtime::gpu::front_on_card() {
            let front = crate::runtime::gpu::HW_FRONT.lock().unwrap();
            let Some(f) = front.as_ref() else { return false };
            let size = (f.width, f.height);
            let ui = crate::runtime::gpu::HW_UI_FRONT.lock().unwrap();
            let ui_size = ui.as_ref().map(|u| (u.width, u.height));
            if self.card.as_ref().is_none_or(|c| (c.0, c.1) != (size, ui_size)) {
                let view = f.texture.create_view(&Default::default());
                let ui_view = ui.as_ref().map(|u| u.texture.create_view(&Default::default()));
                let bind = self.bind(&view, ui_view.as_ref());
                self.card = Some((size, ui_size, bind));
            }
            drop(ui);
            drop(front);
            let bind = self.card.as_ref().unwrap().2.clone();
            self.draw(&bind, true, size);
            return true;
        }
        let Some((fw, fh)) = crate::runtime::gpu::snapshot(&mut self.pixels) else { return false };
        self.show_pixels(fw as u32, fh as u32);
        true
    }

    /// Draws `self.pixels` (`fw` x `fh` 0x00RRGGBB words), letterboxed.
    fn show_pixels(&mut self, fw: u32, fh: u32) {
        let gfx = self.gfx;
        if self.frame.as_ref().is_none_or(|f| f.1 != (fw, fh)) {
            let texture = gfx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("picture"),
                size: wgpu::Extent3d { width: fw, height: fh, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                // 0x00RRGGBB words are B, G, R, 0 bytes.
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind = self.bind(&view, None);
            self.frame = Some((texture, (fw, fh), bind));
        }
        let (texture, _, bind) = self.frame.as_ref().unwrap();
        gfx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck_u32(&self.pixels),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(fw * 4), rows_per_image: Some(fh) },
            wgpu::Extent3d { width: fw, height: fh, depth_or_array_layers: 1 },
        );
        let bind = bind.clone();
        self.draw(&bind, false, (fw, fh));
    }

    fn bind(&self, view: &wgpu::TextureView, ui: Option<&wgpu::TextureView>) -> wgpu::BindGroup {
        self.gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("picture"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: self.params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: self.crop.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(ui.unwrap_or(&self.no_ui)),
                },
            ],
        })
    }

    /// Draws the picture bound by `bind`, `size` texels, letterboxed, and
    /// presents it.
    fn draw(&mut self, bind: &wgpu::BindGroup, card: bool, size: (u32, u32)) {
        let gfx = self.gfx;
        // A mod's movie takes the place of the game's picture: whole
        // multiples of the game's lines, not of the movie's own (a 960-line
        // movie would be shown once, smaller than the game's 240 lines five
        // times), and it is scaled smoothly.
        let movie = crate::runtime::gpu::front_is_movie();
        let lines = crate::runtime::gpu::picture_lines().max(1) as u32;
        let (tw, th) = if movie { (lines * 4 / 3, lines) } else { size };
        let cropped = crop();
        let (x, y, pw, ph, whole) = match cropped {
            Some(c) => {
                let (pw, ph) = fit(self.config.width, self.config.height, c.width, c.height);
                ((self.config.width - pw) / 2, (self.config.height - ph) / 2, pw, ph, false)
            }
            None => viewport(self.config.width, self.config.height, tw, th, integer_scaling()),
        };
        let whole = whole && !movie;
        // Wide when the frame was drawn so (the game in the field): else the
        // picture stays 4:3, in the middle.
        let wide = card && !movie && crate::runtime::gpu::front_wide();
        // A sixth of the way each frame: about a quarter of a second.
        let wanted = if wide { look_wanted() } else { 0.0 };
        self.look += (wanted - self.look) / 6.0;
        if (wanted - self.look).abs() < 0.002 {
            self.look = wanted;
        }
        let look = self.look;
        let crop = cropped.map_or([1.0, 0.0, 0.0, 0.0], |c| {
            let part = (4.0 * c.height as f32) / (3.0 * c.width as f32);
            let y = (c.y - look * 0.5).clamp(0.0, 1.0);
            [part, (1.0 - part) * y, if wide { 1.0 } else { 0.0 }, 0.0]
        });
        if crop != self.crop_now {
            gfx.queue.write_buffer(&self.crop, 0, &crop.map(f32::to_le_bytes).concat());
            self.crop_now = crop;
        }
        let params = [lines as f32, if whole { 1.0 } else { 0.0 }, size.0 as f32, size.1 as f32];
        if params != self.params_now {
            gfx.queue.write_buffer(&self.params, 0, &params.map(f32::to_le_bytes).concat());
            self.params_now = params;
        }
        if std::mem::take(&mut self.stale) {
            self.surface.configure(&gfx.device, &self.config);
        }
        let target = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                self.stale = true;
                t
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&gfx.device, &self.config);
                return;
            }
            _ => return,
        };
        let view = target.texture.create_view(&Default::default());
        let mut encoder = gfx.device.create_command_encoder(&Default::default());
        let place = (x, y, pw, ph);
        self.encode(&mut encoder, &view, place, card, bind);
        gfx.queue.submit([encoder.finish()]);
        gfx.queue.present(target);
        if SHOT_REQUEST.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.save_shot(place, card, bind, crate::video::screenshot_path(), 1.0);
        }
        if let Some((path, scale)) = shot_due() {
            self.save_shot(place, card, bind, path, scale);
        }
        static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !SHOWN.swap(true, std::sync::atomic::Ordering::Relaxed) {
            crate::gfx::started();
        }
    }
}

impl Presenter {
    /// Draws the picture bound by `bind` at `place` (x, y, width, height)
    /// of `view`, black around it.
    fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        (x, y, pw, ph): (u32, u32, u32, u32),
        card: bool,
        bind: &wgpu::BindGroup,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("present"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_viewport(x as f32, y as f32, pw as f32, ph as f32, 0.0, 1.0);
        let look = usize::from(crt());
        pass.set_pipeline(if card { &self.card_pipeline[look] } else { &self.pipeline[look] });
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Saves the window's picture as drawn, to `path`: drawn again into a
    /// texture of the window's size times `scale`, read back here and
    /// written as PNG by another thread (so saving every frame keeps up).
    fn save_shot(
        &self,
        (x, y, pw, ph): (u32, u32, u32, u32),
        card: bool,
        bind: &wgpu::BindGroup,
        path: std::path::PathBuf,
        scale: f32,
    ) {
        let px = |v: u32| ((v as f32 * scale).round() as u32).max(1);
        let place = (px(x), px(y), px(pw), px(ph));
        let gfx = self.gfx;
        let (w, h) = (px(self.config.width), px(self.config.height));
        let texture = gfx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("present shot"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row = (w * 4).next_multiple_of(256);
        let buffer = gfx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("present shot"),
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gfx.device.create_command_encoder(&Default::default());
        self.encode(&mut encoder, &texture.create_view(&Default::default()), place, card, bind);
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
            },
            texture.size(),
        );
        gfx.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        if gfx.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).is_err() {
            return;
        }
        let Ok(data) = buffer.get_mapped_range(..) else { return };
        let bgr = matches!(self.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for line in data.chunks(row as usize).take(h as usize) {
            for p in line[..w as usize * 4].as_chunks::<4>().0 {
                rgb.extend(if bgr { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] });
            }
        }
        drop(data);
        let _ = shot_writer().send((path, w, h, rgb));
    }
}

/// F9 in the 16:9 view: save the window's picture at the next frame.
pub static SHOT_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A picture to save: its path, width, height and RGB pixels.
type Shot = (std::path::PathBuf, u32, u32, Vec<u8>);

/// Writes the saved pictures as PNG, in order,
/// on a thread of its own.
fn shot_writer() -> &'static std::sync::mpsc::Sender<Shot> {
    static WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<Shot>> = std::sync::OnceLock::new();
    WRITER.get_or_init(|| {
        let (send, receive) = std::sync::mpsc::channel::<Shot>();
        std::thread::spawn(move || {
            for (path, w, h, rgb) in receive {
                let Ok(file) = std::fs::File::create(&path) else { continue };
                let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
                enc.set_color(png::ColorType::Rgb);
                enc.set_depth(png::BitDepth::Eight);
                // Fast: PE2_PRESENT_SHOT_EVERY=0 writes one a frame.
                enc.set_compression(png::Compression::Fast);
                let written = enc.write_header().and_then(|mut writer| writer.write_image_data(&rgb));
                if written.is_ok() {
                    eprintln!("pe2: screenshot {}", path.display());
                }
            }
        });
        send
    })
}

/// With PE2_PRESENT_SHOT=<dir>, where to save the window's picture now, and
/// at what scale (PE2_PRESENT_SHOT_SCALE, default 1): every
/// PE2_PRESENT_SHOT_EVERY milliseconds (default 2000; 0, every frame), from
/// PE2_PRESENT_SHOT_AFTER seconds on, for PE2_PRESENT_SHOT_FOR seconds
/// (default: to the end). A debugging aid; PE2_SCREENSHOT saves the game's
/// picture, before the window's shaping.
fn shot_due() -> Option<(std::path::PathBuf, f32)> {
    use std::time::{Duration, Instant};
    struct Plan {
        dir: std::path::PathBuf,
        next: Instant,
        end: Option<Instant>,
        every: Duration,
        scale: f32,
        n: u32,
    }
    static PLAN: std::sync::Mutex<Option<Plan>> = std::sync::Mutex::new(None);
    let dir = std::env::var_os("PE2_PRESENT_SHOT")?;
    let mut plan = PLAN.lock().unwrap();
    let now = Instant::now();
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.trim().parse::<f64>().ok());
    let plan = plan.get_or_insert_with(|| {
        let dir = std::path::PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        let start = now + Duration::from_secs_f64(number("PE2_PRESENT_SHOT_AFTER").unwrap_or(0.0));
        Plan {
            dir,
            next: start,
            end: number("PE2_PRESENT_SHOT_FOR").map(|s| start + Duration::from_secs_f64(s)),
            every: Duration::from_secs_f64(number("PE2_PRESENT_SHOT_EVERY").map_or(2.0, |ms| ms / 1000.0)),
            scale: number("PE2_PRESENT_SHOT_SCALE").map_or(1.0, |s| s.clamp(0.1, 1.0) as f32),
            n: 0,
        }
    });
    if now < plan.next || plan.end.is_some_and(|end| now > end) {
        return None;
    }
    plan.next = now + plan.every;
    let path = plan.dir.join(format!("present_{:04}.png", plan.n));
    plan.n += 1;
    Some((path, plan.scale))
}

/// Where the picture goes in a `ww` x `wh` window: x, y, width, height,
/// and whether it is a whole multiple of the picture's `tw` x `th` texels
/// (shown with whole texels). The picture fills the window at 4:3, or,
/// with `integer`, takes the largest whole multiple of its height that
/// fits, at 4:3 (as wide as that height wants), unless not even one does.
fn viewport(ww: u32, wh: u32, tw: u32, th: u32, integer: bool) -> (u32, u32, u32, u32, bool) {
    let fit = || if ww * 3 > wh * 4 { (wh * 4 / 3, wh) } else { (ww, ww * 3 / 4) };
    let (pw, ph) = if integer && th > 0 {
        let mut k = wh / th;
        while k > 0 && th * k * 4 / 3 > ww {
            k -= 1;
        }
        if k == 0 { fit() } else { (th * k * 4 / 3, th * k) }
    } else {
        fit()
    };
    let whole = integer && tw > 0 && th > 0 && pw % tw == 0 && ph % th == 0;
    ((ww - pw) / 2, (wh - ph) / 2, pw, ph, whole)
}

/// The largest `w`:`h` rectangle that fits a `ww` x `wh` window.
fn fit(ww: u32, wh: u32, w: u32, h: u32) -> (u32, u32) {
    if u64::from(ww) * u64::from(h) > u64::from(wh) * u64::from(w) {
        ((u64::from(wh) * u64::from(w) / u64::from(h)) as u32, wh)
    } else {
        (ww, (u64::from(ww) * u64::from(h) / u64::from(w)) as u32)
    }
}

/// The picture cut to a wider shape, without stretching (the 16:9 view).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Crop {
    width: u32,
    height: u32,
    /// Where the part shown sits in the picture's height: 0 top, 0.5 the
    /// middle, 1 the bottom.
    y: f32,
}

/// The 16:9 view (experimental): PE2_WIDESCREEN, else the setting ([video]
/// widescreen; the pause menu's Options). In the field the scene is
/// enlarged to fill 16:9 (cut above and below, never stretched) and the
/// interface stays whole in a 4:3 frame in the middle; the title, menus,
/// loading screens and movies stay 4:3.
pub fn widescreen() -> bool {
    static FORCED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    FORCED
        .get_or_init(|| std::env::var("PE2_WIDESCREEN").ok().map(|v| v.trim() != "0"))
        .unwrap_or_else(|| crate::settings::flag(crate::settings::Id::Widescreen))
}

/// The shape shown in the 16:9 view, the part of the picture's height in
/// the middle (moved by the look up and down).
fn crop() -> Option<Crop> {
    widescreen().then_some(Crop { width: 16, height: 9, y: 0.5 })
}

/// Whole multiples of the picture: PE2_INTEGER_SCALING, else the setting
/// ([video] integer_scaling; the pause menu's Options).
fn integer_scaling() -> bool {
    static FORCED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    FORCED
        .get_or_init(|| std::env::var("PE2_INTEGER_SCALING").ok().map(|v| v.trim() != "0"))
        .unwrap_or_else(|| crate::settings::flag(crate::settings::Id::IntegerScaling))
}

/// The CRT look: PE2_CRT, else the setting ([video] crt; the pause menu's
/// Options).
fn crt() -> bool {
    static FORCED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    FORCED
        .get_or_init(|| std::env::var("PE2_CRT").ok().map(|v| v.trim() != "0"))
        .unwrap_or_else(|| crate::settings::flag(crate::settings::Id::Crt))
}

fn bytemuck_u32(words: &[u32]) -> &[u8] {
    // SAFETY: u32 has no padding and u8 has alignment 1.
    unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), std::mem::size_of_val(words)) }
}

#[cfg(test)]
mod tests {
    use super::viewport;

    /// The shader parses and validates (the card only reports otherwise
    /// when the game starts).
    #[test]
    fn shader_is_valid() {
        use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};
        let module = wgpu::naga::front::wgsl::parse_str(super::SHADER).unwrap_or_else(|e| panic!("{e}"));
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{e:?}"));
    }

    /// Filling keeps 4:3 and centres the picture.
    #[test]
    fn fills_at_four_thirds() {
        assert_eq!(viewport(1920, 1080, 1280, 960, false), (240, 0, 1440, 1080, false));
        assert_eq!(viewport(800, 800, 320, 240, false), (0, 100, 800, 600, false));
    }

    /// Whole multiples of the picture's height, at 4:3; whole texels when
    /// the width is a multiple too; filling when not even one fits.
    #[test]
    fn integer_multiples() {
        assert_eq!(viewport(1920, 1080, 320, 240, true), (320, 60, 1280, 960, true));
        assert_eq!(viewport(1440, 1080, 1280, 960, true), (80, 60, 1280, 960, true));
        // 368 wide modes: 4:3 by height, not a multiple of the width.
        assert_eq!(viewport(1920, 1080, 368, 240, true), (320, 60, 1280, 960, false));
        // Too narrow for 4x at 1080 lines: 3x.
        assert_eq!(viewport(1200, 1080, 320, 240, true), (120, 180, 960, 720, true));
        // 960 lines do not fit 700: filling instead.
        assert_eq!(viewport(1000, 700, 1280, 960, true), (33, 0, 933, 700, false));
    }
}
