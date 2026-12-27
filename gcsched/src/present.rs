//! Bildausgabe: zeichnet das Spielbild (640x480) in echter Pixelauflösung des Fensters, wahlweise mit Filter,
//! und legt die Menüebene darüber. Eigenes wgpu-Gerät, damit der GX-Thread nie auf das Fenster wartet.

use minifb::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;

pub const FILTERS: [&str; 4] = ["Aus (weich)", "Scharfe Pixel", "Röhre, fein", "Röhre, kräftig"];
const FMT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

const SHADER: &str = r#"
struct U { rect: vec4<f32>, mode: u32, a: u32, b: u32, c: u32 };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var img: texture_2d<f32>;
@group(0) @binding(2) var ovl: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;
const SRC = vec2<f32>(640.0, 480.0);

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}
fn tap(uv: vec2<f32>) -> vec3<f32> { return textureSampleLevel(img, smp, uv, 0.0).rgb; }
fn lin(c: vec3<f32>) -> vec3<f32> { return pow(c, vec3<f32>(2.2)); }

// Pixelkanten bleiben scharf, werden aber über genau einen Bildschirmpixel geglättet
fn sharp(uv: vec2<f32>) -> vec3<f32> {
    let t = uv * SRC; let k = max(u.rect.zw / SRC, vec2<f32>(1.0));
    return tap((floor(t) + clamp((fract(t) - 0.5) * k + 0.5, vec2<f32>(0.0), vec2<f32>(1.0))) / SRC);
}

// Bildröhre: gewölbtes Glas, Zeilen mit helligkeitsabhängiger Strahlbreite, Streifenmaske, leichtes Überstrahlen
fn crt(uv0: vec2<f32>, px: vec2<f32>, strong: bool) -> vec3<f32> {
    let lines = select(480.0, 240.0, strong);
    let bend = select(vec2<f32>(0.012, 0.018), vec2<f32>(0.028, 0.040), strong);
    var c = uv0 * 2.0 - 1.0;
    c = c * (1.0 + c.yx * c.yx * bend);
    let uv = c * 0.5 + 0.5;
    let y = uv.y * lines; let first = floor(y - 0.5);
    let ppl = u.rect.w / lines;                          // Bildschirmpixel pro Zeile
    let depth = smoothstep(1.4, 3.0, ppl);               // zu kleine Fenster: Zeilen ausblenden statt Moiré
    let dx = vec2<f32>(0.55 / SRC.x, 0.0);
    var col = vec3<f32>(0.0);
    for (var i = 0; i < 2; i++) {
        let l = first + f32(i);
        let p = vec2<f32>(uv.x, (l + 0.5) / lines);
        let s = lin(tap(p)) * 0.5 + lin(tap(p - dx)) * 0.25 + lin(tap(p + dx)) * 0.25;
        let w = 0.30 + 0.16 * sqrt(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));   // helle Stellen: breiterer Strahl
        let d = vec3<f32>((y - 0.5 - l) / w);
        col += s * exp(-0.5 * d * d) / (w * 2.5066);   // Fläche 1: Helligkeit bleibt im Mittel erhalten
    }
    let flat_ = lin(tap(uv));
    col = mix(flat_, col, depth);
    // Überstrahlen
    var glow = vec3<f32>(0.0);
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 0.7854;
        glow += lin(tap(uv + vec2<f32>(cos(a), sin(a)) * 4.5 / SRC));
    }
    col += glow / 8.0 * select(0.05, 0.09, strong);
    // Streifenmaske (Rot/Grün/Blau), Helligkeit im Mittel ausgeglichen
    let tri = max(3.0, round(u.rect.z / 800.0));
    let m = floor(fract(px.x / tri) * 3.0);
    let lo = mix(1.0, select(0.80, 0.62, strong), smoothstep(700.0, 1200.0, u.rect.z));
    let mask = vec3<f32>(select(lo, 1.0, m == 0.0), select(lo, 1.0, m == 1.0), select(lo, 1.0, m == 2.0)) * 3.0 / (1.0 + 2.0 * lo);
    col *= mask;
    col *= 1.0 - dot(c, c) * select(0.05, 0.10, strong);
    // Rand der Röhre weich ausblenden
    let e = (1.0 - abs(c)) * u.rect.zw * 0.5;
    col *= clamp(e.x, 0.0, 1.0) * clamp(e.y, 0.0, 1.0);
    col = select(col, 0.8 + 0.2 * tanh((col - 0.8) / 0.2), col > vec3<f32>(0.8));   // Spitzlichter weich begrenzen
    return pow(max(col, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
}

@fragment fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (pos.xy - u.rect.xy) / u.rect.zw;
    var c = vec3<f32>(0.0);
    if (all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0))) {
        switch u.mode {
            case 1u: { c = sharp(uv); }
            case 2u: { c = crt(uv, pos.xy, false); }
            case 3u: { c = crt(uv, pos.xy, true); }
            default: { c = tap(uv); }
        }
    }
    let o = textureLoad(ovl, vec2<i32>(pos.xy), 0);
    return vec4<f32>(o.rgb + c * (1.0 - o.a), 1.0);
}
"#;

#[link(name = "objc")]
extern "C" { fn sel_registerName(n: *const u8) -> *mut c_void; fn objc_msgSend(); }
#[repr(C)] struct Rect { x: f64, y: f64, w: f64, h: f64 }

/// Größe des Fensterinhalts in Bildschirmpixeln (Retina berücksichtigt)
fn pixel_size(view: *mut c_void) -> (u32, u32) {
    unsafe {
        let send = objc_msgSend as *const ();
        let ptr: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(send);
        let dbl: extern "C" fn(*mut c_void, *mut c_void) -> f64 = std::mem::transmute(send);
        let rect: extern "C" fn(*mut c_void, *mut c_void) -> Rect = std::mem::transmute(send);
        let win = ptr(view, sel_registerName(c"window".as_ptr() as *const u8));
        let k = if win.is_null() { 1.0 } else { dbl(win, sel_registerName(c"backingScaleFactor".as_ptr() as *const u8)) };
        let r = rect(view, sel_registerName(c"bounds".as_ptr() as *const u8));
        (((r.w * k).round() as u32).clamp(16, 8192), ((r.h * k).round() as u32).clamp(16, 8192))
    }
}

pub struct Presenter {
    view: *mut c_void, surface: wgpu::Surface<'static>, device: wgpu::Device, queue: wgpu::Queue, cfg: wgpu::SurfaceConfiguration,
    pipe: wgpu::RenderPipeline, bgl: wgpu::BindGroupLayout, ubuf: wgpu::Buffer, samp: wgpu::Sampler, img: wgpu::Texture, ovl: wgpu::Texture, bind: wgpu::BindGroup,
}

impl Presenter {
    /// `win` muss länger leben als der Presenter.
    pub fn new(win: &Window) -> Result<Presenter, String> {
        let view = match win.window_handle().map_err(|e| e.to_string())?.as_raw() { RawWindowHandle::AppKit(h) => h.ns_view.as_ptr(), _ => return Err("kein AppKit-Fenster".into()) };
        let inst = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::METAL, ..Default::default() });
        let target = unsafe { wgpu::SurfaceTargetUnsafe::from_window(win) }.map_err(|e| e.to_string())?;
        let surface = unsafe { inst.create_surface_unsafe(target) }.map_err(|e| e.to_string())?;
        let ad = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() })).ok_or("keine GPU")?;
        let (device, queue) = pollster::block_on(ad.request_device(&wgpu::DeviceDescriptor::default(), None)).map_err(|e| e.to_string())?;
        let (w, h) = pixel_size(view);
        let cfg = wgpu::SurfaceConfiguration { usage: wgpu::TextureUsages::RENDER_ATTACHMENT, format: FMT, width: w, height: h, present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2, alpha_mode: wgpu::CompositeAlphaMode::Auto, view_formats: vec![] };
        surface.configure(&device, &cfg);
        let m = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let tex = |b| wgpu::BindGroupLayoutEntry { binding: b, visibility: wgpu::ShaderStages::FRAGMENT, count: None,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false } };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[
            wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, count: None, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None } },
            tex(1), tex(2),
            wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, count: None, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering) }] });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[&bgl], push_constant_ranges: &[] });
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor { label: None, layout: Some(&pl),
            vertex: wgpu::VertexState { module: &m, entry_point: "vs", compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &m, entry_point: "fs", compilation_options: Default::default(), targets: &[Some(FMT.into())] }), multiview: None, cache: None });
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 32, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let samp = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let img = texture(&device, 640, 480, wgpu::TextureFormat::Bgra8Unorm); let ovl = texture(&device, w, h, wgpu::TextureFormat::Rgba8Unorm);
        let bind = bind(&device, &bgl, &ubuf, &img, &ovl, &samp);
        Ok(Presenter { view, surface, device, queue, cfg, pipe, bgl, ubuf, samp, img, ovl, bind })
    }

    /// Aktuelle Größe in Pixeln; `true`, wenn sie sich seit dem letzten Aufruf geändert hat (Menüebene ist dann leer).
    pub fn resize(&mut self) -> (usize, usize, bool) {
        let (w, h) = pixel_size(self.view);
        let ch = (w, h) != (self.cfg.width, self.cfg.height);
        if ch {
            self.cfg.width = w; self.cfg.height = h; self.surface.configure(&self.device, &self.cfg);
            self.ovl = texture(&self.device, w, h, wgpu::TextureFormat::Rgba8Unorm);
            self.bind = bind(&self.device, &self.bgl, &self.ubuf, &self.img, &self.ovl, &self.samp);
        }
        (w as usize, h as usize, ch)
    }

    /// Spielbild, 640x480, 0x00RRGGBB
    pub fn set_frame(&self, px: &[u32]) { upload(&self.queue, &self.img, 640, 480, unsafe { std::slice::from_raw_parts(px.as_ptr() as *const u8, 640 * 480 * 4) }); }
    /// Menüebene in Fenstergröße, RGBA mit eingerechneter Deckkraft
    pub fn set_overlay(&self, px: &[u8]) { upload(&self.queue, &self.ovl, self.cfg.width, self.cfg.height, px); }

    pub fn draw(&mut self, aspect: u8, filter: u8) {
        self.uniforms(aspect, filter);
        let t = match self.surface.get_current_texture() {
            Ok(t) => t,
            Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => { self.surface.configure(&self.device, &self.cfg); return; }
            Err(_) => return,   // verdecktes Fenster o. Ä.: dieses Bild auslassen
        };
        let mut e = self.device.create_command_encoder(&Default::default());
        self.pass(&mut e, &t.texture);
        self.queue.submit([e.finish()]);
        t.present();
    }

    fn uniforms(&self, aspect: u8, filter: u8) {
        let (w, h) = (self.cfg.width as f32, self.cfg.height as f32);
        let a = match aspect { 0 => 4.0 / 3.0, 1 => 16.0 / 9.0, _ => w / h };
        let (rw, rh) = if w / h > a { ((h * a).round(), h) } else { (w, (w / a).round()) };
        let r = [((w - rw) / 2.0).floor(), ((h - rh) / 2.0).floor(), rw, rh];
        let mut b = [0u8; 32];
        for (i, v) in r.iter().enumerate() { b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes()); }
        b[16..20].copy_from_slice(&(filter as u32).to_le_bytes());
        self.queue.write_buffer(&self.ubuf, 0, &b);
    }

    fn pass(&self, e: &mut wgpu::CommandEncoder, t: &wgpu::Texture) {
        let v = t.create_view(&Default::default());
        let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &v, resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], ..Default::default() });
        p.set_pipeline(&self.pipe); p.set_bind_group(0, &self.bind, &[]); p.draw(0..3, 0..1);
    }

    /// Das Fensterbild als PPM speichern (Testhilfe)
    pub fn screenshot(&self, aspect: u8, filter: u8, path: &str) {
        self.uniforms(aspect, filter);
        let (w, h) = (self.cfg.width, self.cfg.height); let bpr = (w * 4 + 255) & !255;
        let t = texture(&self.device, w, h, FMT);
        let b = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bpr * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut e = self.device.create_command_encoder(&Default::default());
        self.pass(&mut e, &t);
        e.copy_texture_to_buffer(t.as_image_copy(), wgpu::ImageCopyBuffer { buffer: &b, layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: None } }, t.size());
        self.queue.submit([e.finish()]);
        b.slice(..).map_async(wgpu::MapMode::Read, |_| {}); self.device.poll(wgpu::Maintain::Wait);
        let d = b.slice(..).get_mapped_range();
        let mut o = format!("P6\n{w} {h}\n255\n").into_bytes();
        for y in 0..h as usize { for x in 0..w as usize { let i = y * bpr as usize + 4 * x; o.extend_from_slice(&[d[i + 2], d[i + 1], d[i]]); } }
        let _ = std::fs::write(path, o);
    }
}

fn texture(d: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[] })
}
fn upload(q: &wgpu::Queue, t: &wgpu::Texture, w: u32, h: u32, px: &[u8]) {
    assert_eq!(px.len(), (w * h * 4) as usize);
    q.write_texture(t.as_image_copy(), px, wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None }, t.size());
}
fn bind(d: &wgpu::Device, l: &wgpu::BindGroupLayout, u: &wgpu::Buffer, img: &wgpu::Texture, ovl: &wgpu::Texture, s: &wgpu::Sampler) -> wgpu::BindGroup {
    let (a, b) = (img.create_view(&Default::default()), ovl.create_view(&Default::default()));
    d.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: l, entries: &[
        wgpu::BindGroupEntry { binding: 0, resource: u.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&a) },
        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&b) }, wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(s) }] })
}
