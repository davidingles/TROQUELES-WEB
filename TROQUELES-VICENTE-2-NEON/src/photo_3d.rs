use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Cursor;

use eframe::egui_wgpu;
use eframe::wgpu;
use image::codecs::jpeg::JpegEncoder;
use image::{ColorType, ImageEncoder};

use crate::fold_3d::{
    BoardMaterial, FoldedMesh3D, Vec3, BOARD_EDGE_PHOTO_BYTES, CORRUGADO_DOUBLE_BYTES,
};
use crate::viewport_3d::Camera3D;

const SHADOW_MAP_SIZE: u32 = 2048;
const MSAA_SAMPLES: u32 = 4;

/// GPU vertex format for photorealistic 3D cardboard rendering (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct PhotoVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    board_uv: [f32; 2],
    ao: f32,
    flags: u32,
}

/// GPU scene uniform buffer (272 bytes, strictly 16-byte aligned for WGSL).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct SceneUniforms {
    view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    cam_pos: [f32; 4],      // xyz = eye, w = model_radius
    model_center: [f32; 4], // xyz = center, w = floor_z
    key_dir: [f32; 4],      // xyz = unit dir to key light, w = intensity
    fill_dir: [f32; 4],     // xyz = unit dir to fill light, w = intensity
    rim_dir: [f32; 4],      // xyz = unit dir to rim light, w = intensity
    params0: [f32; 4],      // x = material_mode, y = has_artwork, z = art_multiply, w = art_opacity
    params1: [f32; 4],      // x = is_double_wall, y = light_studio, z = light_sharpness (0..1), w = exposure
    params2: [f32; 4],      // x = shadow_softness (0=hard/small light, 1=soft/large light)
    highlight: [i32; 4],    // x = hovered_face_id, y = active_face_id, z = is_export, w = 0
}

#[inline]
#[allow(unsafe_code)]
fn as_u8_slice<T: Copy>(data: &[T]) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(data.as_ptr() as *const u8, std::mem::size_of_val(data))
    }
}

/// Snapshot of user exterior artwork passed to the photorealistic GPU renderer.
pub struct PhotoArtworkRef<'a> {
    pub pixels: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub multiply: bool,
    pub opacity: f32,
    pub signature: u64,
}

/// Parameters controlling a photorealistic 3D render pass.
pub struct PhotoRenderParams<'a> {
    pub cam: &'a Camera3D,
    pub mesh: &'a FoldedMesh3D,
    pub mesh_key: u64,
    pub material: BoardMaterial,
    pub thickness_mm: f64,
    pub light_studio: bool,
    pub light_intensity: f32,
    pub light_sharpness: f32,
    pub shadow_softness: f32,
    pub artwork: Option<PhotoArtworkRef<'a>>,
    pub hovered_face_id: Option<usize>,
    pub active_face_id: Option<usize>,
    pub is_export: bool,
    /// Optional normalized sub-region crop `[u0, v0, u1, v1]` in `[0..1]` (top-left origin)
    /// relative to `crop_viewport_size` `[vp_w, vp_h]` for exact screen-snip high-res JPG renders.
    pub crop_uv: Option<[f32; 4]>,
    pub crop_viewport_size: Option<[f32; 2]>,
}

struct RenderTargetPair {
    width: u32,
    height: u32,
    _msaa_color: wgpu::Texture,
    msaa_color_view: wgpu::TextureView,
    resolved_color: wgpu::Texture,
    resolved_color_view: wgpu::TextureView,
    _msaa_depth: wgpu::Texture,
    msaa_depth_view: wgpu::TextureView,
}

impl RenderTargetPair {
    fn new(device: &wgpu::Device, width: u32, height: u32, for_export: bool) -> Self {
        let w = width.clamp(16, 4096);
        let h = height.clamp(16, 4096);
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let msaa_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("photo3d_msaa_color"),
            size,
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_color_view = msaa_color.create_view(&wgpu::TextureViewDescriptor::default());

        let mut resolved_usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        if for_export {
            resolved_usage |= wgpu::TextureUsages::COPY_SRC;
        }
        let resolved_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("photo3d_resolved_color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: resolved_usage,
            view_formats: &[],
        });
        let resolved_color_view = resolved_color.create_view(&wgpu::TextureViewDescriptor::default());

        let msaa_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("photo3d_msaa_depth"),
            size,
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_depth_view = msaa_depth.create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            width: w,
            height: h,
            _msaa_color: msaa_color,
            msaa_color_view,
            resolved_color,
            resolved_color_view,
            _msaa_depth: msaa_depth,
            msaa_depth_view,
        }
    }
}

/// Hardware-accelerated WGPU PBR Photorealistic Renderer for 3D packaging & studio JPG export.
pub struct PhotoRenderer3D {
    device: wgpu::Device,
    queue: wgpu::Queue,
    render_state: Option<egui_wgpu::RenderState>,

    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,

    tex_bgl: wgpu::BindGroupLayout,
    tex_bg: wgpu::BindGroup,

    _tex_kraft_ext: wgpu::Texture,
    tex_kraft_ext_view: wgpu::TextureView,
    _tex_kraft_int: wgpu::Texture,
    tex_kraft_int_view: wgpu::TextureView,
    _tex_white: wgpu::Texture,
    tex_white_view: wgpu::TextureView,
    _tex_edge_single: wgpu::Texture,
    tex_edge_single_view: wgpu::TextureView,
    _tex_edge_double: wgpu::Texture,
    tex_edge_double_view: wgpu::TextureView,

    _tex_artwork: wgpu::Texture,
    tex_artwork_view: wgpu::TextureView,
    artwork_sig: u64,

    samp_repeat: wgpu::Sampler,
    samp_edge: wgpu::Sampler,
    samp_clamp: wgpu::Sampler,

    _shadow_tex: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    samp_shadow: wgpu::Sampler,

    shadow_pipeline: wgpu::RenderPipeline,
    backdrop_pipeline: wgpu::RenderPipeline,
    box_pipeline: wgpu::RenderPipeline,
    floor_pipeline: wgpu::RenderPipeline,

    mesh_vbuf: Option<wgpu::Buffer>,
    mesh_vcount: u32,
    uploaded_mesh_key: u64,

    floor_vbuf: wgpu::Buffer,

    live_target: Option<RenderTargetPair>,
    live_egui_tex_id: Option<egui::TextureId>,
    last_live_render_hash: u64,
}

impl PhotoRenderer3D {
    pub fn new(render_state: egui_wgpu::RenderState) -> Self {
        let device = render_state.device.clone();
        let queue = render_state.queue.clone();
        Self::new_inner(device, queue, Some(render_state))
    }

    #[cfg(test)]
    pub(crate) fn new_headless(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self::new_inner(device, queue, None)
    }

    fn new_inner(
        device: wgpu::Device,
        queue: wgpu::Queue,
        render_state: Option<egui_wgpu::RenderState>,
    ) -> Self {
        let dev = &device;
        let q = &queue;

        let shader = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("photo3d_pbr_shader"),
            source: wgpu::ShaderSource::Wgsl(PHOTO_3D_WGSL.into()),
        });

        let uniform_buf = dev.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photo3d_uniforms"),
            size: std::mem::size_of::<SceneUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let uniform_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photo3d_uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let uniform_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("photo3d_uniform_bg"),
            layout: &uniform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        let tex_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photo3d_tex_bgl"),
            entries: &[
                // 0..5: cardboard, edge, and artwork color textures
                tex_entry(0),
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                tex_entry(4),
                tex_entry(5),
                // 6..8: filtering samplers
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // 9: shadow depth map
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // 10: shadow comparison sampler
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        // Synthesize seamless 512x512 pure Kraft & White paper fiber textures (zero flute stripes!)
        // + real photographic corrugated cut-edge textures with full CPU mipmaps
        let kraft_ext_px = generate_kraft_paper_rgba(512, 0x51A7_9E31, false);
        let kraft_int_px = generate_kraft_paper_rgba(512, 0x9B42_C17D, true);
        let white_px = generate_white_paper_rgba(512, 0x73D1_4A29);

        let (tex_kraft_ext, tex_kraft_ext_view) =
            upload_rgba_texture(dev, q, "kraft_paper_ext", &kraft_ext_px, 512, 512, true);
        let (tex_kraft_int, tex_kraft_int_view) =
            upload_rgba_texture(dev, q, "kraft_paper_int", &kraft_int_px, 512, 512, true);
        let (tex_white, tex_white_view) =
            upload_rgba_texture(dev, q, "white_paper", &white_px, 512, 512, true);
        let (tex_edge_single, tex_edge_single_view) =
            upload_encoded_texture_mipmapped(dev, q, "edge_single", BOARD_EDGE_PHOTO_BYTES, [140, 102, 64, 255]);
        let (tex_edge_double, tex_edge_double_view) =
            upload_encoded_texture_mipmapped(dev, q, "edge_double", CORRUGADO_DOUBLE_BYTES, [140, 102, 64, 255]);
        let (tex_artwork, tex_artwork_view) =
            upload_rgba_texture(dev, q, "artwork_empty", &[0, 0, 0, 0], 1, 1, false);

        let samp_repeat = dev.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("photo3d_samp_repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let samp_edge = dev.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("photo3d_samp_edge"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let samp_clamp = dev.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("photo3d_samp_clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });

        let shadow_tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("photo3d_shadow_map"),
            size: wgpu::Extent3d {
                width: SHADOW_MAP_SIZE,
                height: SHADOW_MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let samp_shadow = dev.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("photo3d_samp_shadow"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let tex_bg = create_tex_bind_group(
            dev,
            &tex_bgl,
            &tex_kraft_ext_view,
            &tex_kraft_int_view,
            &tex_white_view,
            &tex_edge_single_view,
            &tex_edge_double_view,
            &tex_artwork_view,
            &samp_repeat,
            &samp_edge,
            &samp_clamp,
            &shadow_view,
            &samp_shadow,
        );

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<PhotoVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 32,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 40,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: 44,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        };

        let shadow_pl_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("photo3d_shadow_pl_layout"),
            bind_group_layouts: &[&uniform_bgl],
            push_constant_ranges: &[],
        });
        let main_pl_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("photo3d_main_pl_layout"),
            bind_group_layouts: &[&uniform_bgl, &tex_bgl],
            push_constant_ranges: &[],
        });

        let shadow_pipeline = dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("photo3d_shadow_pipeline"),
            layout: Some(&shadow_pl_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[vertex_layout.clone()],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.75,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let backdrop_pipeline = dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("photo3d_backdrop_pipeline"),
            layout: Some(&main_pl_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_backdrop"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_backdrop"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let box_pipeline = dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("photo3d_box_pipeline"),
            layout: Some(&main_pl_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[vertex_layout.clone()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_box"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let floor_pipeline = dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("photo3d_floor_pipeline"),
            layout: Some(&main_pl_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[vertex_layout],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_floor"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        // Dynamic 6-vertex buffer for the studio shadow-catcher floor quad
        let floor_vbuf = dev.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photo3d_floor_vbuf"),
            size: (6 * std::mem::size_of::<PhotoVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            device,
            queue,
            render_state,
            uniform_buf,
            uniform_bg,
            tex_bgl,
            tex_bg,
            _tex_kraft_ext: tex_kraft_ext,
            tex_kraft_ext_view,
            _tex_kraft_int: tex_kraft_int,
            tex_kraft_int_view,
            _tex_white: tex_white,
            tex_white_view,
            _tex_edge_single: tex_edge_single,
            tex_edge_single_view,
            _tex_edge_double: tex_edge_double,
            tex_edge_double_view,
            _tex_artwork: tex_artwork,
            tex_artwork_view,
            artwork_sig: 0,
            samp_repeat,
            samp_edge,
            samp_clamp,
            _shadow_tex: shadow_tex,
            shadow_view,
            samp_shadow,
            shadow_pipeline,
            backdrop_pipeline,
            box_pipeline,
            floor_pipeline,
            mesh_vbuf: None,
            mesh_vcount: 0,
            uploaded_mesh_key: u64::MAX,
            floor_vbuf,
            live_target: None,
            live_egui_tex_id: None,
            last_live_render_hash: u64::MAX,
        }
    }

    pub fn invalidate_project(&mut self) {
        self.uploaded_mesh_key = u64::MAX;
        self.artwork_sig = u64::MAX;
        self.last_live_render_hash = u64::MAX;
    }

    fn sync_mesh(&mut self, mesh: &FoldedMesh3D, mesh_key: u64) {
        if self.uploaded_mesh_key == mesh_key && self.mesh_vbuf.is_some() {
            return;
        }
        self.uploaded_mesh_key = mesh_key;
        if mesh.tris.is_empty() {
            self.mesh_vcount = 0;
            return;
        }
        let mut verts = Vec::with_capacity(mesh.tris.len() * 3);
        for tri in &mesh.tris {
            let kind: u32 = if tri.is_edge {
                // Edges parallel to the vertical flute axis (+Y in 2D) have constant U -> solid fibrous kraft side,
                // while cross-flute edges vary in U -> open photographic corrugated flute tunnels!
                let du = (tri.uv_a[0] - tri.uv_b[0])
                    .abs()
                    .max((tri.uv_b[0] - tri.uv_c[0]).abs())
                    .max((tri.uv_c[0] - tri.uv_a[0]).abs());
                if du < 0.015 {
                    3
                } else {
                    2
                }
            } else if tri.is_exterior {
                1
            } else {
                0
            };
            let flags = kind | ((tri.face_id as u32) << 3);
            verts.push(PhotoVertex {
                pos: [tri.a.x as f32, tri.a.y as f32, tri.a.z as f32],
                normal: [tri.na.x as f32, tri.na.y as f32, tri.na.z as f32],
                uv: tri.uv_a,
                board_uv: tri.board_uv_a,
                ao: tri.ao_a,
                flags,
            });
            verts.push(PhotoVertex {
                pos: [tri.b.x as f32, tri.b.y as f32, tri.b.z as f32],
                normal: [tri.nb.x as f32, tri.nb.y as f32, tri.nb.z as f32],
                uv: tri.uv_b,
                board_uv: tri.board_uv_b,
                ao: tri.ao_b,
                flags,
            });
            verts.push(PhotoVertex {
                pos: [tri.c.x as f32, tri.c.y as f32, tri.c.z as f32],
                normal: [tri.nc.x as f32, tri.nc.y as f32, tri.nc.z as f32],
                uv: tri.uv_c,
                board_uv: tri.board_uv_c,
                ao: tri.ao_c,
                flags,
            });
        }
        self.mesh_vcount = verts.len() as u32;
        let bytes = as_u8_slice(&verts);
        let needed = bytes.len() as u64;
        let recreate = self
            .mesh_vbuf
            .as_ref()
            .map_or(true, |b| b.size() < needed);
        if recreate {
            self.mesh_vbuf = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("photo3d_mesh_vbuf"),
                size: needed.next_power_of_two().max(4096),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buf) = &self.mesh_vbuf {
            self.queue.write_buffer(buf, 0, bytes);
        }
    }

    fn sync_artwork(&mut self, artwork: Option<&PhotoArtworkRef<'_>>) {
        let sig = artwork.map_or(0, |a| a.signature);
        if sig == self.artwork_sig {
            return;
        }
        self.artwork_sig = sig;
        let device = &self.device;
        let queue = &self.queue;
        let (tex, view) = if let Some(art) = artwork {
            if art.width > 0
                && art.height > 0
                && art.pixels.len() >= (art.width as usize) * (art.height as usize) * 4
            {
                let max_dim = device.limits().max_texture_dimension_2d.max(2048);
                if art.width > max_dim || art.height > max_dim {
                    if let Some(rgba) = image::RgbaImage::from_raw(
                        art.width,
                        art.height,
                        art.pixels[..(art.width as usize) * (art.height as usize) * 4].to_vec(),
                    ) {
                        let resized = image::DynamicImage::ImageRgba8(rgba)
                            .resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
                            .into_rgba8();
                        let (rw, rh) = (resized.width(), resized.height());
                        upload_rgba_texture(device, queue, "artwork_live", resized.as_raw(), rw, rh, true)
                    } else {
                        upload_rgba_texture(device, queue, "artwork_empty", &[0, 0, 0, 0], 1, 1, false)
                    }
                } else {
                    upload_rgba_texture(
                        device,
                        queue,
                        "artwork_live",
                        art.pixels,
                        art.width,
                        art.height,
                        true,
                    )
                }
            } else {
                upload_rgba_texture(device, queue, "artwork_empty", &[0, 0, 0, 0], 1, 1, false)
            }
        } else {
            upload_rgba_texture(device, queue, "artwork_empty", &[0, 0, 0, 0], 1, 1, false)
        };
        self._tex_artwork = tex;
        self.tex_artwork_view = view;
        self.tex_bg = create_tex_bind_group(
            device,
            &self.tex_bgl,
            &self.tex_kraft_ext_view,
            &self.tex_kraft_int_view,
            &self.tex_white_view,
            &self.tex_edge_single_view,
            &self.tex_edge_double_view,
            &self.tex_artwork_view,
            &self.samp_repeat,
            &self.samp_edge,
            &self.samp_clamp,
            &self.shadow_view,
            &self.samp_shadow,
        );
    }

    fn write_scene_state(&self, params: &PhotoRenderParams<'_>, width: u32, height: u32) {
        let (vp_w, vp_h) = match (params.crop_uv, params.crop_viewport_size) {
            (Some(_), Some([vw, vh])) if vw > 1.0 && vh > 1.0 => (vw as f64, vh as f64),
            _ => (width.max(1) as f64, height.max(1) as f64),
        };
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(vp_w as f32, vp_h as f32));
        let (eye, right, up, forward) = params.cam.basis();
        let focal = Camera3D::focal_px(rect);

        let radius = params.mesh.radius.max(30.0);
        let center = params.mesh.center;
        let floor_z = if params.mesh.tris.is_empty() {
            0.0
        } else {
            params.mesh.min_z.min(0.0) - 0.06
        };

        let view_proj = build_camera_view_proj(
            params.cam,
            eye,
            right,
            up,
            forward,
            focal,
            vp_w,
            vp_h,
            radius,
            params.crop_uv,
        );

        // 3-point commercial studio lighting rig (Z-up) angled off-camera for rich 3-plane sculptural contrast
        // and natural visible soft shadows on the studio sweep!
        let key_dir = Vec3::new(-0.26, -0.72, 0.64).normalized();
        let fill_dir = Vec3::new(0.78, -0.22, 0.58).normalized();
        let rim_dir = Vec3::new(0.18, 0.80, 0.57).normalized();

        let shadow_center = Vec3::new(center.x, center.y, center.z.max(floor_z));
        let shadow_extent = (radius * 2.35).max(80.0);
        let light_view_proj = build_shadow_view_proj(shadow_center, key_dir, shadow_extent);

        let mat_mode = match params.material {
            BoardMaterial::WhiteWhite => 0.0_f32,
            BoardMaterial::WhiteKraft => 1.0_f32,
            BoardMaterial::KraftKraft => 2.0_f32,
        };
        let (has_art, art_mul, art_op) = match &params.artwork {
            Some(a) => (1.0_f32, if a.multiply { 1.0_f32 } else { 0.0_f32 }, a.opacity.clamp(0.0, 1.0)),
            None => (0.0_f32, 0.0_f32, 0.0_f32),
        };
        let is_double = if params.thickness_mm >= 5.5 { 1.0_f32 } else { 0.0_f32 };
        let intensity = params.light_intensity.clamp(0.35, 2.2);
        let sharpness = params.light_sharpness.clamp(0.0, 1.0);
        // Sharpness shifts studio lighting smoothly from soft diffuse softbox (0.0) to crisp directional spotlight (1.0)
        let key_w = (1.65 + 1.25 * sharpness) * intensity;
        let fill_w = (0.95 - 0.55 * sharpness) * intensity;
        let rim_w = (0.60 + 0.58 * sharpness) * intensity;

        let uniforms = SceneUniforms {
            view_proj,
            light_view_proj,
            cam_pos: [eye.x as f32, eye.y as f32, eye.z as f32, radius as f32],
            model_center: [center.x as f32, center.y as f32, center.z as f32, floor_z as f32],
            key_dir: [key_dir.x as f32, key_dir.y as f32, key_dir.z as f32, key_w],
            fill_dir: [fill_dir.x as f32, fill_dir.y as f32, fill_dir.z as f32, fill_w],
            rim_dir: [rim_dir.x as f32, rim_dir.y as f32, rim_dir.z as f32, rim_w],
            params0: [mat_mode, has_art, art_mul, art_op],
            params1: [
                is_double,
                if params.light_studio { 1.0 } else { 0.0 },
                sharpness,
                1.04 * intensity.powf(0.28),
            ],
            params2: [params.shadow_softness.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
            highlight: [
                if params.is_export {
                    -1
                } else {
                    params.hovered_face_id.map_or(-1, |id| id as i32)
                },
                if params.is_export {
                    -1
                } else {
                    params.active_face_id.map_or(-1, |id| id as i32)
                },
                if params.is_export { 1 } else { 0 },
                0,
            ],
        };

        self.queue
            .write_buffer(&self.uniform_buf, 0, as_u8_slice(&[uniforms]));

        // Update seamless studio shadow-catcher floor quad at Z = floor_z
        let extent = (radius * 7.5).max(800.0) as f32;
        let cx = center.x as f32;
        let cy = center.y as f32;
        let fz = floor_z as f32;
        let n = [0.0_f32, 0.0, 1.0];
        let v0 = PhotoVertex { pos: [cx - extent, cy - extent, fz], normal: n, uv: [0.0, 0.0], board_uv: [0.0, 0.0], ao: 1.0, flags: 4 };
        let v1 = PhotoVertex { pos: [cx + extent, cy - extent, fz], normal: n, uv: [1.0, 0.0], board_uv: [1.0, 0.0], ao: 1.0, flags: 4 };
        let v2 = PhotoVertex { pos: [cx + extent, cy + extent, fz], normal: n, uv: [1.0, 1.0], board_uv: [1.0, 1.0], ao: 1.0, flags: 4 };
        let v3 = PhotoVertex { pos: [cx - extent, cy + extent, fz], normal: n, uv: [0.0, 1.0], board_uv: [0.0, 1.0], ao: 1.0, flags: 4 };
        let floor_verts = [v0, v1, v2, v0, v2, v3];
        self.queue
            .write_buffer(&self.floor_vbuf, 0, as_u8_slice(&floor_verts));
    }

    fn encode_passes(&self, encoder: &mut wgpu::CommandEncoder, target: &RenderTargetPair) {
        // Pass 1: 2048x2048 Shadow Map Pass
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("photo3d_shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if self.mesh_vcount > 0 {
                if let Some(vbuf) = &self.mesh_vbuf {
                    rpass.set_pipeline(&self.shadow_pipeline);
                    rpass.set_bind_group(0, &self.uniform_bg, &[]);
                    rpass.set_vertex_buffer(0, vbuf.slice(..));
                    rpass.draw(0..self.mesh_vcount, 0..1);
                }
            }
        }

        // Pass 2: 4x MSAA Studio Cyclorama + Shadow Catcher Floor + PBR Cardboard Box
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("photo3d_main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa_color_view,
                    resolve_target: Some(&target.resolved_color_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.08,
                            g: 0.10,
                            b: 0.14,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.msaa_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // 2a. Full-screen Studio Cyclorama Gradient
            rpass.set_pipeline(&self.backdrop_pipeline);
            rpass.set_bind_group(0, &self.uniform_bg, &[]);
            rpass.set_bind_group(1, &self.tex_bg, &[]);
            rpass.draw(0..3, 0..1);

            // 2b. PBR Cardboard Box (with depth write)
            if self.mesh_vcount > 0 {
                if let Some(vbuf) = &self.mesh_vbuf {
                    rpass.set_pipeline(&self.box_pipeline);
                    rpass.set_bind_group(0, &self.uniform_bg, &[]);
                    rpass.set_bind_group(1, &self.tex_bg, &[]);
                    rpass.set_vertex_buffer(0, vbuf.slice(..));
                    rpass.draw(0..self.mesh_vcount, 0..1);

                    // 2c. Soft Studio Shadow-Catcher Ground Plane (alpha blended, depth tested against box)
                    rpass.set_pipeline(&self.floor_pipeline);
                    rpass.set_bind_group(0, &self.uniform_bg, &[]);
                    rpass.set_bind_group(1, &self.tex_bg, &[]);
                    rpass.set_vertex_buffer(0, self.floor_vbuf.slice(..));
                    rpass.draw(0..6, 0..1);
                }
            }
        }
    }

    /// Renders (or reuses cached) photorealistic live viewport texture and returns its `egui::TextureId`.
    pub fn render_live(
        &mut self,
        params: &PhotoRenderParams<'_>,
        width_px: u32,
        height_px: u32,
    ) -> Option<egui::TextureId> {
        let w = width_px.clamp(32, 3840);
        let h = height_px.clamp(32, 2160);

        self.sync_mesh(params.mesh, params.mesh_key);
        self.sync_artwork(params.artwork.as_ref());

        // Resize target if needed and register/update egui native texture
        let needs_resize = self
            .live_target
            .as_ref()
            .map_or(true, |t| t.width != w || t.height != h);
        if needs_resize {
            let rs = self.render_state.as_ref()?;
            let target = RenderTargetPair::new(&self.device, w, h, false);
            let mut renderer = rs.renderer.write();
            if let Some(id) = self.live_egui_tex_id {
                renderer.update_egui_texture_from_wgpu_texture(
                    &self.device,
                    &target.resolved_color_view,
                    wgpu::FilterMode::Linear,
                    id,
                );
            } else {
                let id = renderer.register_native_texture(
                    &self.device,
                    &target.resolved_color_view,
                    wgpu::FilterMode::Linear,
                );
                self.live_egui_tex_id = Some(id);
            }
            drop(renderer);
            self.live_target = Some(target);
            self.last_live_render_hash = u64::MAX;
        }

        // Skip redundant GPU work when camera, mesh, material, theme, and highlights are unchanged
        let state_hash = hash_live_state(params, w, h);
        if state_hash != self.last_live_render_hash {
            self.write_scene_state(params, w, h);
            let mut encoder =
                self.device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("photo3d_live_encoder"),
                    });
            if let Some(target) = &self.live_target {
                self.encode_passes(&mut encoder, target);
            }
            self.queue.submit(Some(encoder.finish()));
            self.last_live_render_hash = state_hash;
        }

        self.live_egui_tex_id
    }

    /// Renders a high-resolution, studio-quality photorealistic JPEG (no grid, no crease lines, no UI/gizmos).
    pub fn render_jpeg_bytes(
        &mut self,
        params: &PhotoRenderParams<'_>,
        export_width: u32,
        export_height: u32,
        jpeg_quality: u8,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let max_dim = self.device.limits().max_texture_dimension_2d.min(3840);
        let w = (export_width.clamp(256, max_dim) / 2) * 2;
        let h = (export_height.clamp(256, max_dim) / 2) * 2;

        self.sync_mesh(params.mesh, params.mesh_key);
        self.sync_artwork(params.artwork.as_ref());

        let export_params = PhotoRenderParams {
            cam: params.cam,
            mesh: params.mesh,
            mesh_key: params.mesh_key,
            material: params.material,
            thickness_mm: params.thickness_mm,
            light_studio: params.light_studio,
            light_intensity: params.light_intensity,
            light_sharpness: params.light_sharpness,
            shadow_softness: params.shadow_softness,
            artwork: params.artwork.as_ref().map(|a| PhotoArtworkRef {
                pixels: a.pixels,
                width: a.width,
                height: a.height,
                multiply: a.multiply,
                opacity: a.opacity,
                signature: a.signature,
            }),
            hovered_face_id: None,
            active_face_id: None,
            is_export: true,
            crop_uv: params.crop_uv,
            crop_viewport_size: params.crop_viewport_size,
        };

        let target = RenderTargetPair::new(&self.device, w, h, true);
        self.write_scene_state(&export_params, w, h);

        let bytes_per_pixel = 4u32;
        let unpadded_bpr = w * bytes_per_pixel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = ((unpadded_bpr + align - 1) / align) * align;
        let buf_size = (padded_bpr as u64) * (h as u64);

        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("photo3d_jpg_readback"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder =
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("photo3d_export_encoder"),
                });
        self.encode_passes(&mut encoder, &target);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.resolved_color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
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
        self.queue.submit(Some(encoder.finish()));

        // Map staging buffer synchronously
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|_| "Error interno esperando lectura GPU.".to_string())?
            .map_err(|e| format!("Error mapeando buffer GPU: {e:?}"))?;

        let mapped = slice.get_mapped_range();
        let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
        for row in 0..(h as usize) {
            let row_start = row * (padded_bpr as usize);
            let row_bytes = &mapped[row_start..row_start + (unpadded_bpr as usize)];
            for px in row_bytes.chunks_exact(4) {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
        }
        drop(mapped);
        readback.unmap();

        // Force live cache invalidation since uniform/floor buffers were written for export
        self.last_live_render_hash = u64::MAX;

        let mut jpg_bytes = Vec::with_capacity((w as usize) * (h as usize) / 2);
        let mut cursor = Cursor::new(&mut jpg_bytes);
        let enc = JpegEncoder::new_with_quality(&mut cursor, jpeg_quality.clamp(70, 100));
        enc.write_image(&rgb, w, h, ColorType::Rgb8.into())
            .map_err(|e| format!("Error codificando JPEG: {e}"))?;

        Ok((jpg_bytes, w, h))
    }
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn create_tex_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    kraft_ext: &wgpu::TextureView,
    kraft_int: &wgpu::TextureView,
    white: &wgpu::TextureView,
    edge_single: &wgpu::TextureView,
    edge_double: &wgpu::TextureView,
    artwork: &wgpu::TextureView,
    samp_repeat: &wgpu::Sampler,
    samp_edge: &wgpu::Sampler,
    samp_clamp: &wgpu::Sampler,
    shadow_view: &wgpu::TextureView,
    samp_shadow: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("photo3d_tex_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(kraft_ext) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(kraft_int) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(white) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(edge_single) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(edge_double) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(artwork) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(samp_repeat) },
            wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(samp_edge) },
            wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(samp_clamp) },
            wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(shadow_view) },
            wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::Sampler(samp_shadow) },
        ],
    })
}

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
fn tileable_value_noise(u: f32, v: f32, period: u32, seed: u32) -> f32 {
    let x = u * (period as f32);
    let y = v * (period as f32);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);

    let p = period as i32;
    let ix0 = x0.rem_euclid(p) as u32;
    let iy0 = y0.rem_euclid(p) as u32;
    let ix1 = (ix0 + 1) % period;
    let iy1 = (iy0 + 1) % period;

    let sample = |ix: u32, iy: u32| -> f32 {
        let h = hash_u32(ix.wrapping_mul(374_761_393) ^ iy.wrapping_mul(668_265_263) ^ seed);
        (h & 0xFFFF) as f32 / 65535.0
    };
    let n00 = sample(ix0, iy0);
    let n10 = sample(ix1, iy0);
    let n01 = sample(ix0, iy1);
    let n11 = sample(ix1, iy1);
    let nx0 = n00 + (n10 - n00) * sx;
    let nx1 = n01 + (n11 - n01) * sx;
    nx0 + (nx1 - nx0) * sy
}

#[inline]
fn tileable_fbm(u: f32, v: f32, seed: u32) -> f32 {
    let mut sum = 0.0_f32;
    let mut amp = 0.48_f32;
    let mut norm = 0.0_f32;
    let periods = [4u32, 8, 16, 32, 64, 128];
    for (i, &per) in periods.iter().enumerate() {
        sum += tileable_value_noise(u, v, per, seed.wrapping_add((i as u32).wrapping_mul(0x9E37_79B9))) * amp;
        norm += amp;
        amp *= 0.52;
    }
    sum / norm
}

/// Synthesizes a seamless 512x512 pure Kraft paper texture (cellulose fibers, organic recycled
/// pulp mottling, tiny natural flecks — NO corrugated flutes or vertical stripes).
fn generate_kraft_paper_rgba(size: u32, seed: u32, interior: bool) -> Vec<u8> {
    let s = size as usize;
    let mut buf = vec![0.0_f32; s * s * 3];
    let inv = 1.0 / (size as f32);

    // Rich natural unbleached Kraft base (slightly warmer/lighter on interior liner)
    let (base_r, base_g, base_b) = if interior {
        (194.0_f32, 158.0_f32, 118.0_f32)
    } else {
        (182.0_f32, 144.0_f32, 102.0_f32)
    };

    for y in 0..s {
        let v = (y as f32) * inv;
        for x in 0..s {
            let u = (x as f32) * inv;
            let n_macro = tileable_fbm(u, v, seed) - 0.5;
            let n_fine = tileable_value_noise(u, v, 192, seed ^ 0xA5A5_1234) - 0.5;
            let grain = (hash_u32((x as u32) ^ (y as u32).wrapping_mul(73856093) ^ seed) & 0xFF) as f32 / 255.0 - 0.5;
            let delta = n_macro * 24.0 + n_fine * 10.0 + grain * 5.0;
            let warm_shift = n_macro * 5.0;
            let idx = (y * s + x) * 3;
            buf[idx] = base_r + delta + warm_shift;
            buf[idx + 1] = base_g + delta * 0.88 + warm_shift * 0.4;
            buf[idx + 2] = base_b + delta * 0.72 - warm_shift * 0.3;
        }
    }

    // Stamp isotropic interlocking cellulose micro-fibers (toroidally wrapped for 100% seamless tiling)
    let mut rng = seed ^ 0x1357_9BDF;
    let mut next_f32 = || -> f32 {
        rng = hash_u32(rng.wrapping_add(0x9E37_79B9));
        (rng & 0xFFFF) as f32 / 65535.0
    };

    let n_fibers = 2200usize;
    for _ in 0..n_fibers {
        let cx = next_f32() * (size as f32);
        let cy = next_f32() * (size as f32);
        let ang = next_f32() * std::f32::consts::TAU;
        let len = 4.0 + next_f32() * 13.0;
        let dx = ang.cos();
        let dy = ang.sin();
        let is_dark = next_f32() < 0.54;
        let strength = if is_dark {
            -(7.0 + next_f32() * 14.0)
        } else {
            6.0 + next_f32() * 12.0
        };
        let steps = (len.ceil() as usize).max(3);
        for st in 0..=steps {
            let t = (st as f32) / (steps as f32) - 0.5;
            let falloff = 1.0 - (t * 2.0).abs() * 0.65;
            let px = (cx + dx * len * t).rem_euclid(size as f32) as usize % s;
            let py = (cy + dy * len * t).rem_euclid(size as f32) as usize % s;
            let idx = (py * s + px) * 3;
            let w = strength * falloff;
            buf[idx] += w;
            buf[idx + 1] += w * 0.86;
            buf[idx + 2] += w * 0.68;
        }
    }

    // Subtle tiny recycled kraft pulp flecks
    for _ in 0..550 {
        let px = (next_f32() * (size as f32)) as usize % s;
        let py = (next_f32() * (size as f32)) as usize % s;
        let dark = next_f32() < 0.72;
        let d = if dark { -(16.0 + next_f32() * 20.0) } else { 10.0 + next_f32() * 12.0 };
        let idx = (py * s + px) * 3;
        buf[idx] += d;
        buf[idx + 1] += d * 0.85;
        buf[idx + 2] += d * 0.65;
    }

    let mut rgba = Vec::with_capacity(s * s * 4);
    for px in buf.chunks_exact(3) {
        rgba.push(px[0].clamp(0.0, 255.0) as u8);
        rgba.push(px[1].clamp(0.0, 255.0) as u8);
        rgba.push(px[2].clamp(0.0, 255.0) as u8);
        rgba.push(255);
    }
    rgba
}

/// Synthesizes a seamless 512x512 pure matte white paper/cardstock texture
/// (fine uncoated paper tooth & delicate micro-fibers — NO corrugated flutes or stripes).
fn generate_white_paper_rgba(size: u32, seed: u32) -> Vec<u8> {
    let s = size as usize;
    let mut buf = vec![0.0_f32; s * s * 3];
    let inv = 1.0 / (size as f32);

    for y in 0..s {
        let v = (y as f32) * inv;
        for x in 0..s {
            let u = (x as f32) * inv;
            let n_macro = tileable_fbm(u, v, seed) - 0.5;
            let n_fine = tileable_value_noise(u, v, 192, seed ^ 0x5A5A_7711) - 0.5;
            let grain = (hash_u32((x as u32) ^ (y as u32).wrapping_mul(19349663) ^ seed) & 0xFF) as f32 / 255.0 - 0.5;
            let delta = n_macro * 7.5 + n_fine * 5.0 + grain * 3.5;
            let idx = (y * s + x) * 3;
            buf[idx] = 243.0 + delta;
            buf[idx + 1] = 244.0 + delta;
            buf[idx + 2] = 246.0 + delta * 0.96;
        }
    }

    let mut rng = seed ^ 0x2468_ACE1;
    let mut next_f32 = || -> f32 {
        rng = hash_u32(rng.wrapping_add(0x9E37_79B9));
        (rng & 0xFFFF) as f32 / 65535.0
    };

    for _ in 0..1100 {
        let cx = next_f32() * (size as f32);
        let cy = next_f32() * (size as f32);
        let ang = next_f32() * std::f32::consts::TAU;
        let len = 3.0 + next_f32() * 9.0;
        let dx = ang.cos();
        let dy = ang.sin();
        let strength = if next_f32() < 0.5 { -4.5 } else { 3.5 };
        let steps = (len.ceil() as usize).max(3);
        for st in 0..=steps {
            let t = (st as f32) / (steps as f32) - 0.5;
            let px = (cx + dx * len * t).rem_euclid(size as f32) as usize % s;
            let py = (cy + dy * len * t).rem_euclid(size as f32) as usize % s;
            let idx = (py * s + px) * 3;
            buf[idx] += strength;
            buf[idx + 1] += strength;
            buf[idx + 2] += strength * 0.96;
        }
    }

    let mut rgba = Vec::with_capacity(s * s * 4);
    for px in buf.chunks_exact(3) {
        rgba.push(px[0].clamp(0.0, 255.0) as u8);
        rgba.push(px[1].clamp(0.0, 255.0) as u8);
        rgba.push(px[2].clamp(0.0, 255.0) as u8);
        rgba.push(255);
    }
    rgba
}

fn upload_encoded_texture_mipmapped(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    encoded: &[u8],
    fallback_rgba: [u8; 4],
) -> (wgpu::Texture, wgpu::TextureView) {
    if let Ok(img) = image::load_from_memory(encoded) {
        let rgba = img.to_rgba8();
        upload_rgba_texture(device, queue, label, rgba.as_raw(), rgba.width(), rgba.height(), true)
    } else {
        upload_rgba_texture(device, queue, label, &fallback_rgba, 1, 1, false)
    }
}

fn upload_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    pixels: &[u8],
    width: u32,
    height: u32,
    generate_mips: bool,
) -> (wgpu::Texture, wgpu::TextureView) {
    let w = width.max(1);
    let h = height.max(1);
    let max_dim = w.max(h);
    let mip_count = if generate_mips && max_dim > 1 {
        (32 - max_dim.leading_zeros()).min(14)
    } else {
        1
    };

    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    let mut cur_w = w;
    let mut cur_h = h;
    let mut cur_data: Vec<u8> = pixels[..(w as usize * h as usize * 4)].to_vec();

    for mip in 0..mip_count {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: mip,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &cur_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(cur_w * 4),
                rows_per_image: Some(cur_h),
            },
            wgpu::Extent3d {
                width: cur_w,
                height: cur_h,
                depth_or_array_layers: 1,
            },
        );
        if mip + 1 < mip_count {
            let next_w = (cur_w / 2).max(1);
            let next_h = (cur_h / 2).max(1);
            cur_data = downsample_rgba_2x(&cur_data, cur_w, cur_h, next_w, next_h);
            cur_w = next_w;
            cur_h = next_h;
        }
    }

    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn downsample_rgba_2x(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut dst = vec![0u8; (dw as usize) * (dh as usize) * 4];
    for y in 0..dh {
        let sy0 = (y * 2).min(sh - 1);
        let sy1 = (sy0 + 1).min(sh - 1);
        for x in 0..dw {
            let sx0 = (x * 2).min(sw - 1);
            let sx1 = (sx0 + 1).min(sw - 1);
            let i00 = ((sy0 * sw + sx0) * 4) as usize;
            let i10 = ((sy0 * sw + sx1) * 4) as usize;
            let i01 = ((sy1 * sw + sx0) * 4) as usize;
            let i11 = ((sy1 * sw + sx1) * 4) as usize;
            let o = ((y * dw + x) * 4) as usize;
            for c in 0..4 {
                let sum = src[i00 + c] as u32
                    + src[i10 + c] as u32
                    + src[i01 + c] as u32
                    + src[i11 + c] as u32;
                dst[o + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    dst
}

fn hash_live_state(params: &PhotoRenderParams<'_>, w: u32, h: u32) -> u64 {
    let mut hasher = DefaultHasher::new();
    w.hash(&mut hasher);
    h.hash(&mut hasher);
    params.mesh_key.hash(&mut hasher);
    params.cam.yaw.to_bits().hash(&mut hasher);
    params.cam.pitch.to_bits().hash(&mut hasher);
    params.cam.distance.to_bits().hash(&mut hasher);
    params.cam.target.x.to_bits().hash(&mut hasher);
    params.cam.target.y.to_bits().hash(&mut hasher);
    params.cam.target.z.to_bits().hash(&mut hasher);
    params.cam.orthographic.hash(&mut hasher);
    params.material.hash(&mut hasher);
    params.thickness_mm.to_bits().hash(&mut hasher);
    params.light_studio.hash(&mut hasher);
    params.light_intensity.to_bits().hash(&mut hasher);
    params.light_sharpness.to_bits().hash(&mut hasher);
    params.shadow_softness.to_bits().hash(&mut hasher);
    params.hovered_face_id.hash(&mut hasher);
    params.active_face_id.hash(&mut hasher);
    if let Some(a) = &params.artwork {
        a.signature.hash(&mut hasher);
        a.multiply.hash(&mut hasher);
        a.opacity.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

/// Builds a column-major 4x4 View-Projection matrix matching `Camera3D::project` to the sub-pixel,
/// optionally remapped via off-axis sub-frustum crop `[u0, v0, u1, v1]` in `[0..1]`.
#[allow(clippy::too_many_arguments)]
fn build_camera_view_proj(
    cam: &Camera3D,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    focal: f64,
    width: f64,
    height: f64,
    model_radius: f64,
    crop_uv: Option<[f32; 4]>,
) -> [[f32; 4]; 4] {
    // View matrix maps world P -> camera space (x=right, y=up, z=forward)
    let tx = -right.dot(eye);
    let ty = -up.dot(eye);
    let tz = -forward.dot(eye);

    let view = [
        [right.x, up.x, forward.x, 0.0],
        [right.y, up.y, forward.y, 0.0],
        [right.z, up.z, forward.z, 0.0],
        [tx, ty, tz, 1.0],
    ];

    let far = (cam.distance + model_radius * 10.0).max(16000.0);
    let mut proj = if cam.orthographic {
        let scale = focal / cam.distance.max(20.0);
        let sx = 2.0 * scale / width.max(1.0);
        let sy = 2.0 * scale / height.max(1.0);
        let near_o = -far * 0.5;
        let sz = 1.0 / (far - near_o);
        let oz = -near_o * sz;
        [
            [sx, 0.0, 0.0, 0.0],
            [0.0, sy, 0.0, 0.0],
            [0.0, 0.0, sz, 0.0],
            [0.0, 0.0, oz, 1.0],
        ]
    } else {
        let near = (cam.distance * 0.008).clamp(0.5, 4.0);
        let sx = 2.0 * focal / width.max(1.0);
        let sy = 2.0 * focal / height.max(1.0);
        let a = far / (far - near);
        let b = -(near * far) / (far - near);
        [
            [sx, 0.0, 0.0, 0.0],
            [0.0, sy, 0.0, 0.0],
            [0.0, 0.0, a, 1.0],
            [0.0, 0.0, b, 0.0],
        ]
    };

    if let Some([u0, v0, u1, v1]) = crop_uv {
        let u_min = (u0.min(u1) as f64).clamp(0.0, 0.999);
        let u_max = (u0.max(u1) as f64).clamp(u_min + 0.001, 1.0);
        let v_min = (v0.min(v1) as f64).clamp(0.0, 0.999);
        let v_max = (v0.max(v1) as f64).clamp(v_min + 0.001, 1.0);
        // NDC: x in [-1, 1] left->right, y in [-1, 1] bottom->top (v=0 is top -> y=+1)
        let x0 = 2.0 * u_min - 1.0;
        let x1 = 2.0 * u_max - 1.0;
        let y1 = 1.0 - 2.0 * v_min;
        let y0 = 1.0 - 2.0 * v_max;
        let csx = 2.0 / (x1 - x0);
        let ctx = -(x0 + x1) / (x1 - x0);
        let csy = 2.0 / (y1 - y0);
        let cty = -(y0 + y1) / (y1 - y0);
        let crop_m = [
            [csx, 0.0, 0.0, 0.0],
            [0.0, csy, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [ctx, cty, 0.0, 1.0],
        ];
        proj = mat4_mul_f64(crop_m, proj);
    }

    mat4_mul_f32(proj, view)
}

fn mat4_mul_f64(a: [[f64; 4]; 4], b: [[f64; 4]; 4]) -> [[f64; 4]; 4] {
    let mut out = [[0.0_f64; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k][row] * b[col][k];
            }
            out[col][row] = sum;
        }
    }
    out
}

/// Orthographic light-space View-Projection matrix for 2048x2048 shadow mapping.
fn build_shadow_view_proj(center: Vec3, dir_to_light: Vec3, half_extent: f64) -> [[f32; 4]; 4] {
    let forward = (dir_to_light * -1.0).normalized(); // light looks FROM light TOWARD center
    let eye = center + dir_to_light * (half_extent * 2.4);
    let world_up = if forward.z.abs() > 0.96 {
        Vec3::new(0.0, 1.0, 0.0)
    } else {
        Vec3::new(0.0, 0.0, 1.0)
    };
    let right = forward.cross(world_up).normalized();
    let up = right.cross(forward).normalized();

    let view = [
        [right.x, up.x, forward.x, 0.0],
        [right.y, up.y, forward.y, 0.0],
        [right.z, up.z, forward.z, 0.0],
        [-right.dot(eye), -up.dot(eye), -forward.dot(eye), 1.0],
    ];

    let inv_e = 1.0 / half_extent.max(10.0);
    let near = 1.0_f64;
    let far = half_extent * 5.2;
    let sz = 1.0 / (far - near);
    let oz = -near * sz;
    let proj = [
        [inv_e, 0.0, 0.0, 0.0],
        [0.0, inv_e, 0.0, 0.0],
        [0.0, 0.0, sz, 0.0],
        [0.0, 0.0, oz, 1.0],
    ];

    mat4_mul_f32(proj, view)
}

/// Column-major 4x4 matrix multiplication `a * b`, returning f32 column-major array for WGSL.
fn mat4_mul_f32(a: [[f64; 4]; 4], b: [[f64; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0_f32; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k][row] * b[col][k];
            }
            out[col][row] = sum as f32;
        }
    }
    out
}

const PHOTO_3D_WGSL: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,      // xyz = eye, w = model_radius
    model_center: vec4<f32>, // xyz = center, w = floor_z
    key_dir: vec4<f32>,      // xyz = dir to key light, w = intensity
    fill_dir: vec4<f32>,     // xyz = dir to fill light, w = intensity
    rim_dir: vec4<f32>,      // xyz = dir to rim light, w = intensity
    params0: vec4<f32>,      // x = mat_mode, y = has_artwork, z = art_multiply, w = art_opacity
    params1: vec4<f32>,      // x = is_double_wall, y = light_studio, z = light_sharpness, w = exposure
    params2: vec4<f32>,      // x = shadow_softness (0 = hard small light, 1 = soft huge softbox)
    highlight: vec4<i32>,    // x = hovered_face, y = active_face, z = is_export, w = 0
};

@group(0) @binding(0) var<uniform> u: Uniforms;

@group(1) @binding(0) var tex_kraft_ext: texture_2d<f32>;
@group(1) @binding(1) var tex_kraft_int: texture_2d<f32>;
@group(1) @binding(2) var tex_white: texture_2d<f32>;
@group(1) @binding(3) var tex_edge_single: texture_2d<f32>;
@group(1) @binding(4) var tex_edge_double: texture_2d<f32>;
@group(1) @binding(5) var tex_artwork: texture_2d<f32>;
@group(1) @binding(6) var samp_repeat: sampler;
@group(1) @binding(7) var samp_edge: sampler;
@group(1) @binding(8) var samp_clamp: sampler;
@group(1) @binding(9) var tex_shadow: texture_depth_2d;
@group(1) @binding(10) var samp_shadow: sampler_comparison;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) board_uv: vec2<f32>,
    @location(4) ao: f32,
    @location(5) flags: u32,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) board_uv: vec2<f32>,
    @location(4) ao: f32,
    @location(5) @interpolate(flat) flags: u32,
    @location(6) light_clip: vec4<f32>,
};

struct BackdropOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

const PI: f32 = 3.14159265359;
const TAU: f32 = 6.28318530718;

// ============================================================================
// PASS 1: SHADOW MAP VERTEX SHADER
// ============================================================================
@vertex
fn vs_shadow(in: VertexIn) -> @builtin(position) vec4<f32> {
    return u.light_view_proj * vec4<f32>(in.pos, 1.0);
}

// ============================================================================
// PASS 2A: SEAMLESS STUDIO CYCLORAMA BACKDROP
// ============================================================================
@vertex
fn vs_backdrop(@builtin(vertex_index) vid: u32) -> BackdropOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    var out: BackdropOut;
    let p = pos[vid];
    out.clip_pos = vec4<f32>(p, 0.9999, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn interleaved_gradient_noise(px: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715))));
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_backdrop(in: BackdropOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let d_center = length((uv - vec2<f32>(0.5, 0.46)) * vec2<f32>(1.15, 1.0));
    let radial = smoothstep(0.0, 0.95, d_center);
    let vert = smoothstep(0.0, 1.0, uv.y);

    var col: vec3<f32>;
    if (u.params1.y > 0.5) {
        // Bright commercial product-photography cyclorama (ArtiosCAD / KeyShot light studio)
        let center_col = vec3<f32>(0.93, 0.945, 0.965);
        let top_col    = vec3<f32>(0.76, 0.80, 0.86);
        let edge_col   = vec3<f32>(0.68, 0.725, 0.79);
        let base_grad = mix(top_col, center_col, smoothstep(0.0, 0.62, vert));
        col = mix(base_grad, edge_col, radial * 0.68);
    } else {
        // Sleek dark commercial studio cyclorama with soft overhead key glow
        let spot_col = vec3<f32>(0.052, 0.068, 0.095);
        let mid_col  = vec3<f32>(0.020, 0.027, 0.040);
        let edge_col = vec3<f32>(0.007, 0.010, 0.016);
        let base_grad = mix(mid_col, spot_col, 1.0 - smoothstep(0.0, 0.72, d_center));
        col = mix(base_grad, edge_col, smoothstep(0.35, 1.08, d_center));
    }

    // Subtle filmic dither to eliminate 8-bit gradient banding on studio sweep
    let dither = (interleaved_gradient_noise(in.clip_pos.xy) - 0.5) * (1.2 / 255.0);
    return vec4<f32>(max(col + vec3<f32>(dither), vec3<f32>(0.0)), 1.0);
}

// ============================================================================
// MAIN VERTEX SHADER (BOX + FLOOR)
// ============================================================================
@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.world_normal = in.normal;
    out.uv = in.uv;
    out.board_uv = in.board_uv;
    out.ao = in.ao;
    out.flags = in.flags;
    out.light_clip = u.light_view_proj * vec4<f32>(in.pos, 1.0);
    return out;
}

// ============================================================================
// 16-TAP ROTATED VOGEL-DISK PCF SOFT SHADOWS
// ============================================================================
fn sample_shadow_pcf(light_clip: vec4<f32>, world_n: vec3<f32>, screen_px: vec2<f32>, radius_texels: f32) -> f32 {
    let proj = light_clip.xyz / light_clip.w;
    let suv = vec2<f32>(proj.x * 0.5 + 0.5, 0.5 - proj.y * 0.5);
    let depth = proj.z;
    let in_frustum = suv.x > 0.002 && suv.x < 0.998 && suv.y > 0.002 && suv.y < 0.998 && depth > 0.0 && depth < 1.0;

    let ndotl = max(dot(world_n, normalize(u.key_dir.xyz)), 0.0);
    let bias = max(0.00055 * (1.0 - ndotl), 0.00022);
    let ref_d = clamp(depth - bias, 0.0, 1.0);
    let suv_safe = clamp(suv, vec2<f32>(0.001), vec2<f32>(0.999));

    let texel = 1.0 / 2048.0;
    let rot = interleaved_gradient_noise(screen_px) * TAU;
    let cs = cos(rot);
    let sn = sin(rot);

    var acc = 0.0;
    for (var i = 0; i < 16; i = i + 1) {
        let fi = f32(i);
        let r = sqrt((fi + 0.5) / 16.0) * radius_texels * texel;
        let theta = fi * 2.39996323; // golden angle
        let lx = cos(theta) * r;
        let ly = sin(theta) * r;
        let off = vec2<f32>(lx * cs - ly * sn, lx * sn + ly * cs);
        acc += textureSampleCompare(tex_shadow, samp_shadow, clamp(suv_safe + off, vec2<f32>(0.0), vec2<f32>(1.0)), ref_d);
    }
    return select(1.0, acc / 16.0, in_frustum);
}

// ============================================================================
// COOK-TORRANCE GGX + STUDIO SOFTBOX IBL + PAPER MICRO-BUMP PBR
// ============================================================================
fn distribution_ggx(ndoth: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-5);
}

fn geometry_schlick(ndotx: f32, k: f32) -> f32 {
    return ndotx / max(ndotx * (1.0 - k) + k, 1e-5);
}

fn geometry_smith(ndotv: f32, ndotl: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return geometry_schlick(ndotv, k) * geometry_schlick(ndotl, k);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn eval_dir_light(
    n: vec3<f32>,
    v: vec3<f32>,
    l: vec3<f32>,
    radiance: vec3<f32>,
    albedo: vec3<f32>,
    roughness: f32,
    f0: vec3<f32>,
    sheen: f32,
) -> vec3<f32> {
    let ndotl = max(dot(n, l), 0.0);
    if (ndotl <= 0.0) {
        return vec3<f32>(0.0);
    }
    let ndotv = max(dot(n, v), 0.001);
    let h = normalize(v + l);
    let ndoth = max(dot(n, h), 0.0);
    let hdotv = max(dot(h, v), 0.0);

    let d = distribution_ggx(ndoth, roughness);
    let g = geometry_smith(ndotv, ndotl, roughness);
    let f = fresnel_schlick(hdotv, f0);

    let spec = (d * g * f) / max(4.0 * ndotv * ndotl, 0.001);
    let kd = vec3<f32>(1.0) - f;
    // Slight Disney diffuse wrap for fibrous matte paper scattering
    let fd90 = 0.5 + 2.0 * roughness * hdotv * hdotv;
    let light_scatter = 1.0 + (fd90 - 1.0) * pow(1.0 - ndotl, 5.0);
    let view_scatter  = 1.0 + (fd90 - 1.0) * pow(1.0 - ndotv, 5.0);
    let diff = (albedo / PI) * kd * (light_scatter * view_scatter);

    // Subtle grazing velvet sheen typical of uncoated cardboard cellulose fibers
    let rim_sheen = sheen * pow(1.0 - ndotv, 3.2) * ndotl * 0.14 * (albedo + vec3<f32>(0.18));

    return (diff + spec + rim_sheen) * radiance * ndotl;
}

// Analytic Studio Softbox Environment Reflection (overhead softbox + side strip + studio floor)
fn sample_studio_ibl(r_dir: vec3<f32>, roughness: f32, light_studio: f32) -> vec3<f32> {
    let z = clamp(r_dir.z, -1.0, 1.0);
    let sky = mix(vec3<f32>(0.18, 0.21, 0.27), vec3<f32>(0.78, 0.82, 0.88), light_studio);
    let floor_c = mix(vec3<f32>(0.06, 0.065, 0.08), vec3<f32>(0.42, 0.43, 0.46), light_studio);
    var env = mix(floor_c, sky, smoothstep(-0.25, 0.55, z));

    // Main overhead softbox panel
    let sb1_dir = normalize(vec3<f32>(0.38, -0.42, 0.82));
    let sb1 = pow(max(dot(r_dir, sb1_dir), 0.0), mix(26.0, 3.5, roughness));
    env += vec3<f32>(1.0, 0.985, 0.95) * sb1 * mix(0.85, 0.22, roughness);

    // Secondary cool side strip softbox
    let sb2_dir = normalize(vec3<f32>(-0.72, 0.35, 0.60));
    let sb2 = pow(max(dot(r_dir, sb2_dir), 0.0), mix(18.0, 2.8, roughness));
    env += vec3<f32>(0.84, 0.91, 1.0) * sb2 * mix(0.42, 0.14, roughness);

    return env;
}

fn perturb_normal_from_height(n: vec3<f32>, world_pos: vec3<f32>, height: f32, strength: f32) -> vec3<f32> {
    let dpdx = dpdx(world_pos);
    let dpdy = dpdy(world_pos);
    let dhdx = clamp(dpdx(height), -0.35, 0.35);
    let dhdy = clamp(dpdy(height), -0.35, 0.35);
    let r1 = cross(dpdy, n);
    let r2 = cross(n, dpdx);
    let det = dot(dpdx, r1);
    if (abs(det) < 1e-6) {
        return n;
    }
    let surf_grad = sign(det) * (dhdx * r1 + dhdy * r2) / max(abs(det), 1e-5);
    let grad_len = length(surf_grad);
    let clamped_grad = surf_grad * (min(grad_len, 2.2) / max(grad_len, 1e-5));
    return normalize(n - strength * clamped_grad);
}

@fragment
fn fs_box(in: VertexOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let kind = in.flags & 7u;
    let face_id = i32(in.flags >> 3u);

    var n = normalize(in.world_normal);
    let v = normalize(u.cam_pos.xyz - in.world_pos);
    if (!is_front || dot(n, v) < 0.0) {
        n = -n;
    }

    let mat_mode = u.params0.x; // 0 = White/White, 1 = White/Kraft, 2 = Kraft/Kraft
    let has_artwork = u.params0.y > 0.5;
    let art_multiply = u.params0.z > 0.5;
    let art_opacity = u.params0.w;
    let is_double_wall = u.params1.x > 0.5;
    let light_studio = u.params1.y;
    let light_sharpness = clamp(u.params1.z, 0.0, 1.0);
    let exposure = u.params1.w;

    // Seamless physical-scale pure paper fiber tile UVs (NO flute stripes on flat surfaces!)
    let tile_uv = in.board_uv / 92.0;
    let fine_uv = in.board_uv / 31.0;
    let e_uv = vec2<f32>(in.uv.x, clamp(in.uv.y, 0.02, 0.98));

    let s_kraft_ext_m = textureSample(tex_kraft_ext, samp_repeat, tile_uv).rgb;
    let s_kraft_ext_f = textureSample(tex_kraft_ext, samp_repeat, fine_uv * 1.43 + vec2<f32>(0.19, 0.41)).rgb;
    let s_kraft_int_m = textureSample(tex_kraft_int, samp_repeat, tile_uv).rgb;
    let s_kraft_int_f = textureSample(tex_kraft_int, samp_repeat, fine_uv * 1.31 + vec2<f32>(0.53, 0.29)).rgb;
    let s_white_m     = textureSample(tex_white, samp_repeat, tile_uv).rgb;
    let s_white_f     = textureSample(tex_white, samp_repeat, fine_uv * 1.37 + vec2<f32>(0.31, 0.17)).rgb;
    let s_edge_s      = textureSample(tex_edge_single, samp_edge, e_uv);
    let s_edge_d      = textureSample(tex_edge_double, samp_edge, e_uv);
    let s_art         = textureSample(tex_artwork, samp_clamp, in.uv);

    var albedo = vec3<f32>(0.5);
    var roughness = 0.84;
    var f0 = vec3<f32>(0.036);
    var sheen = 0.55;
    var micro_height = 0.0;
    var bump_strength = 0.0;
    var local_ao = pow(clamp(in.ao, 0.62, 1.0), 1.38);

    if (kind == 2u) {
        // OPEN CORRUGATED CUT EDGE (Authentic photographic flute cross-section!)
        let edge_sample = select(s_edge_s, s_edge_d, is_double_wall);
        // Subtle tint adjustment so White/White edges have clean slightly brighter kraft flute core
        let edge_tint = select(vec3<f32>(1.04, 0.99, 0.93), vec3<f32>(1.14, 1.08, 1.02), mat_mode < 0.5);
        albedo = edge_sample.rgb * edge_tint;
        let lum = dot(edge_sample.rgb, vec3<f32>(0.299, 0.587, 0.114));
        // Dark flute cavities get strong recessed cavity AO while arches catch rim light
        local_ao *= mix(0.48, 1.06, smoothstep(0.04, 0.45, lum));
        roughness = 0.92;
        f0 = vec3<f32>(0.025);
        sheen = 0.35;
        micro_height = lum;
        bump_strength = 0.32;
    } else if (kind == 3u) {
        // CLOSED PARALLEL-TO-FLUTE CUT EDGE (Solid layered fibrous kraft edge without hollow tunnels)
        let fiber = mix(s_kraft_ext_m, s_kraft_int_f, 0.45);
        // Subtle 3-layer sandwich shading (outer liner / fluted core / inner liner across v in 0..1)
        let v_band = abs(in.uv.y - 0.5) * 2.0;
        let liner_boost = smoothstep(0.68, 0.94, v_band);
        let core_col = fiber * vec3<f32>(0.76, 0.70, 0.63);
        let liner_col = select(fiber * vec3<f32>(0.96, 0.92, 0.87), vec3<f32>(0.88, 0.89, 0.91), mat_mode < 0.5);
        albedo = mix(core_col, liner_col, liner_boost * 0.72);
        roughness = 0.90;
        f0 = vec3<f32>(0.028);
        sheen = 0.42;
        micro_height = dot(fiber, vec3<f32>(0.333)) + liner_boost * 0.25;
        bump_strength = 0.20;
    } else {
        // INTERIOR (kind == 0) OR EXTERIOR (kind == 1) LINERBOARD
        let is_ext = (kind == 1u);
        let is_white_side = (mat_mode < 0.5) || (mat_mode < 1.5 && is_ext);

        if (is_white_side) {
            // Pure matte white paper cardstock (fine organic paper grain, zero flute stripes!)
            let w_tex = mix(s_white_m, s_white_f, 0.36);
            albedo = w_tex * vec3<f32>(0.90, 0.905, 0.915);
            roughness = 0.74;
            f0 = vec3<f32>(0.042);
            sheen = 0.24;
            micro_height = dot(w_tex, vec3<f32>(0.333));
            bump_strength = 0.095;
        } else if (is_ext) {
            // Pure natural Kraft paper exterior (interlocking cellulose fibers & pulp grain, zero flute stripes!)
            let k_tex = mix(s_kraft_ext_m, s_kraft_ext_f, 0.36);
            albedo = k_tex * vec3<f32>(0.88, 0.85, 0.81);
            roughness = 0.86;
            f0 = vec3<f32>(0.032);
            sheen = 0.65;
            micro_height = dot(k_tex, vec3<f32>(0.333));
            bump_strength = 0.16;
        } else {
            // Pure natural Kraft paper interior liner (zero flute stripes!)
            let k_tex = mix(s_kraft_int_m, s_kraft_int_f, 0.36);
            albedo = k_tex * vec3<f32>(0.90, 0.87, 0.83);
            roughness = 0.88;
            f0 = vec3<f32>(0.030);
            sheen = 0.58;
            micro_height = dot(k_tex, vec3<f32>(0.333));
            bump_strength = 0.14;
        }

        // Apply Exterior Printed Artwork (respecting multiply vs opaque satin print!)
        if (is_ext && has_artwork) {
            let in_bounds = in.uv.x >= 0.0 && in.uv.x <= 1.0 && in.uv.y >= 0.0 && in.uv.y <= 1.0;
            if (in_bounds) {
                let a = clamp(s_art.a * art_opacity, 0.0, 1.0);
                if (a > 0.002) {
                    if (art_multiply) {
                        // Ink absorbs into cardboard fibers (flexo / digital print on kraft/white!)
                        let printed = albedo * s_art.rgb * 1.08;
                        albedo = mix(albedo, printed, a);
                        roughness = mix(roughness, 0.62, a * 0.75);
                        sheen = mix(sheen, 0.25, a);
                    } else {
                        // Opaque coated/laminated graphic with subtle realistic satin sheen
                        albedo = mix(albedo, s_art.rgb, a);
                        roughness = mix(roughness, 0.44, a);
                        f0 = mix(f0, vec3<f32>(0.048), a);
                        sheen = mix(sheen, 0.12, a);
                        bump_strength *= mix(1.0, 0.42, a);
                    }
                }
            }
        }
    }

    // Apply per-pixel micro-fiber & flute washboarding bump normal!
    let n_bumped = perturb_normal_from_height(n, in.world_pos, micro_height, bump_strength);

    // 16-tap PCF Soft Shadow from Key Softbox (penumbra width controlled by shadow_softness / light size!)
    let shadow_softness = clamp(u.params2.x, 0.0, 1.0);
    let box_shadow_r = mix(0.45, 10.5, shadow_softness * shadow_softness * 0.65 + shadow_softness * 0.35);
    let shadow = sample_shadow_pcf(in.light_clip, n, in.clip_pos.xy, box_shadow_r);
    // Diffuse light has softer shadow depth; crisp spotlight has deeper shadow contrast
    let shadow_floor_vis = mix(0.32, 0.08, light_sharpness);
    let key_vis = mix(shadow_floor_vis, 1.0, shadow);

    let key_l = normalize(u.key_dir.xyz);
    let fill_l = normalize(u.fill_dir.xyz);
    let rim_l = normalize(u.rim_dir.xyz);

    let key_rad  = vec3<f32>(1.00, 0.985, 0.955) * u.key_dir.w * key_vis;
    let fill_rad = vec3<f32>(0.84, 0.91, 1.00) * u.fill_dir.w;
    let rim_rad  = vec3<f32>(1.00, 0.91, 0.78) * u.rim_dir.w;

    var color = vec3<f32>(0.0);
    color += eval_dir_light(n_bumped, v, key_l, key_rad, albedo, roughness, f0, sheen);
    color += eval_dir_light(n_bumped, v, fill_l, fill_rad, albedo, roughness, f0, sheen);
    color += eval_dir_light(n_bumped, v, rim_l, rim_rad, albedo, roughness, f0, sheen);

    // Hemisphere Studio Environment Bounce + Softbox IBL Specular (scaled by diffuse vs sharp mode)
    let amb_scale = mix(1.32, 0.72, light_sharpness);
    let hemi_t = clamp(n_bumped.z * 0.5 + 0.5, 0.0, 1.0);
    let sky_amb = mix(vec3<f32>(0.28, 0.31, 0.38), vec3<f32>(0.40, 0.43, 0.48), light_studio) * amb_scale;
    let grd_amb = mix(vec3<f32>(0.09, 0.085, 0.085), vec3<f32>(0.19, 0.185, 0.18), light_studio) * amb_scale;
    let hemi_irrad = mix(grd_amb, sky_amb, hemi_t);

    // Ground contact occlusion near floor_z
    let h_above_floor = max(in.world_pos.z - u.model_center.w, 0.0);
    let floor_contact_ao = mix(0.76, 1.0, smoothstep(0.0, max(u.cam_pos.w * 0.16, 14.0), h_above_floor));
    let total_ao = local_ao * floor_contact_ao;

    // Diffuse IBL + Specular Studio Softbox IBL
    let ndotv = max(dot(n_bumped, v), 0.001);
    let f_env = fresnel_schlick(ndotv, f0) * (1.0 - roughness * 0.68);
    let r_dir = reflect(-v, n_bumped);
    let spec_ibl = sample_studio_ibl(r_dir, roughness, light_studio) * f_env * 0.52;
    let diff_ibl = albedo * hemi_irrad * (1.0 - f_env);

    color += (diff_ibl + spec_ibl) * total_ao;

    // Live interactive hover / active fold face highlight (NEVER shown during JPG export)
    if (u.highlight.z == 0) {
        if (u.highlight.x >= 0 && face_id == u.highlight.x) {
            color = mix(color, vec3<f32>(0.28, 0.36, 0.95), 0.26);
        } else if (u.highlight.y >= 0 && face_id == u.highlight.y) {
            color = mix(color, vec3<f32>(0.08, 0.58, 0.88), 0.12);
        }
    }

    // ACES Filmic Tone Mapping (linear HDR -> linear [0,1], then hardware sRGB encode)
    let mapped = aces_filmic(color * exposure);
    return vec4<f32>(mapped, 1.0);
}

// ============================================================================
// PASS 2C: SEAMLESS STUDIO SHADOW-CATCHER GROUND PLANE
// ============================================================================
@fragment
fn fs_floor(in: VertexOut) -> @location(0) vec4<f32> {
    let n = vec3<f32>(0.0, 0.0, 1.0);
    let light_sharpness = clamp(u.params1.z, 0.0, 1.0);
    let shadow_softness = clamp(u.params2.x, 0.0, 1.0);
    let soft_curve = shadow_softness * shadow_softness * 0.6 + shadow_softness * 0.4;
    // Dual-penumbra studio floor shadow: light source size (0 = hard point shadow, 1 = huge softbox penumbra)
    let r_wide  = mix(0.65, 19.0, soft_curve);
    let r_mid   = mix(0.35, 9.0, soft_curve);
    let r_tight = mix(0.15, 3.2, soft_curve);
    let shadow_wide  = sample_shadow_pcf(in.light_clip, n, in.clip_pos.xy, r_wide);
    let shadow_mid   = sample_shadow_pcf(in.light_clip, n, in.clip_pos.xy, r_mid);
    let shadow_tight = sample_shadow_pcf(in.light_clip, n, in.clip_pos.xy, r_tight);
    let shadow_factor = 1.0 - (shadow_wide * 0.45 + shadow_mid * 0.35 + shadow_tight * 0.20);

    // Smooth radial fade so the floor plane blends invisibly into the studio cyclorama
    let d_xy = length(in.world_pos.xy - u.model_center.xy);
    let rad = max(u.cam_pos.w, 30.0);
    let radial_fade = 1.0 - smoothstep(rad * 1.6, rad * 5.0, d_xy);

    // Soft ambient studio occlusion pool right under the object's footprint
    let under_pool = (1.0 - smoothstep(rad * 0.25, rad * 1.25, d_xy)) * mix(0.10, 0.30, shadow_softness);

    let light_studio = u.params1.y;
    let max_opacity = mix(0.76, 0.50, light_studio) * mix(0.84, 1.16, light_sharpness) * mix(1.12, 0.78, shadow_softness);
    // Fade studio floor out cleanly when orbiting below the table to inspect the box underside
    let cam_above = smoothstep(0.0, 10.0, u.cam_pos.z - u.model_center.w);
    let alpha = clamp((shadow_factor * max_opacity + under_pool * max_opacity * 0.55) * radial_fade * cam_above, 0.0, 0.86);

    // Cool-neutral studio shadow tint (slate-blue in light studio, deep obsidian in dark studio)
    let shadow_col = mix(vec3<f32>(0.002, 0.004, 0.008), vec3<f32>(0.035, 0.048, 0.072), light_studio);
    return vec4<f32>(shadow_col, alpha);
}
"#;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

    #[allow(unsafe_code)]
    fn block_on<F: Future>(mut fut: F) -> F::Output {
        fn noop(_: *const ()) {}
        fn clone(p: *const ()) -> RawWaker {
            RawWaker::new(p, &VTABLE)
        }
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
        let mut cx = Context::from_waker(&waker);
        let mut fut = unsafe { Pin::new_unchecked(&mut fut) };
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    pub(crate) fn test_renderer() -> Option<PhotoRenderer3D> {
        let instance = wgpu::Instance::default();
        let Some(adapter) = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })) else {
            return None; // Headless CI without GPU adapter
        };
        let (device, queue) = block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("photo3d_test_dev"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: Default::default(),
            },
            None,
        ))
        .expect("wgpu device");

        Some(PhotoRenderer3D::new_headless(device, queue))
    }

    #[test]
    fn gpu_photorealistic_jpeg_render_succeeds() {
        let Some(mut renderer) = test_renderer() else { return };

        let doc = crate::io_cad::import_svg(include_str!("../ejemplos/Bandeja-ASTRA.svg")).unwrap();
        let mut planar = crate::planar::PlanarGraph::default();
        planar.ensure_updated_with_auto_base(&doc, None, true);
        let mesh = crate::fold_3d::build_folded_mesh(
            &planar,
            1.0,
            3.0,
            BoardMaterial::KraftKraft,
        );
        assert!(!mesh.tris.is_empty());

        let mut cam = Camera3D::default();
        cam.fit(&mesh);
        cam.distance *= 0.85;

        let dump_dir = std::env::var_os("PHOTO3D_DUMP_DIR").map(std::path::PathBuf::from);

        for (tag, mat, light_studio) in [
            ("kraft_dark", BoardMaterial::KraftKraft, false),
            ("white_kraft_light", BoardMaterial::WhiteKraft, true),
        ] {
            let params = PhotoRenderParams {
                cam: &cam,
                mesh: &mesh,
                mesh_key: if light_studio { 2 } else { 1 },
                material: mat,
                thickness_mm: 3.0,
                light_studio,
                light_intensity: 1.0,
                light_sharpness: 0.5,
                shadow_softness: 0.45,
                artwork: None,
                hovered_face_id: None,
                active_face_id: None,
                is_export: true,
                crop_uv: None,
                crop_viewport_size: None,
            };
            let (jpg, w, h) = renderer
                .render_jpeg_bytes(&params, 1600, 1000, 95)
                .expect("JPEG render");
            assert_eq!((w, h), (1600, 1000));
            assert!(jpg.len() > 12_000, "JPEG too small: {}", jpg.len());
            assert_eq!(&jpg[0..2], &[0xFF, 0xD8], "Invalid JPEG SOI header");
            if let Some(dir) = &dump_dir {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(dir.join(format!("preview_{tag}.jpg")), &jpg);
            }
        }
    }
}

