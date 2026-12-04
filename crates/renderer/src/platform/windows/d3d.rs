use crate::{
  Color, Rect, Size,
  gpu::atlas::{self, PageKind, PageList, PageStore, Tile},
  gpu::frame::{Command, FrameHistory, Mask, Pool, RenderFrame, Target},
  gpu::scene::Scene,
  gpu::{ATTRIBUTES, Blur, Composite, Globals, Instance, Plain, bytes},
};
use anyhow::{Context as _, Result, ensure};
use std::{
  cell::RefCell,
  mem,
  rc::{Rc, Weak},
  slice,
  time::Duration,
};
use windows::{
  Win32::{
    Foundation::{HMODULE, HWND, RECT, S_OK},
    Graphics::{
      Direct3D::*,
      Direct3D11::*,
      DirectComposition::*,
      Dxgi::{Common::*, *},
    },
  },
  core::{Interface, PCSTR},
};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const SWAP_BUFFERS: u32 = 2;
const MAX_INSTANCE_BYTES: usize = 256 << 20;
// DirectWrite gives linear coverage, and the targets blend in sRGB, which makes dark text heavy and light
// text thin. This moves coverage back toward the ink.
const TEXT_CONTRAST: f32 = 0.3;

pub(crate) type Atlas = atlas::Atlas<Pages>;

type Stage = (ID3D11VertexShader, ID3D11PixelShader);

struct Gpu {
  device: ID3D11Device,
  context: ID3D11DeviceContext,
  factory: IDXGIFactory2,
  composition: IDCompositionDevice,
  layout: ID3D11InputLayout,
  draw: Stage,
  composite: Stage,
  blur: Stage,
  over: ID3D11BlendState,
  replace: ID3D11BlendState,
  sampler: ID3D11SamplerState,
  rasterizer: ID3D11RasterizerState,
  scissor: ID3D11RasterizerState,
  clear_rect: Option<ID3D11DeviceContext1>,
  // Globals, the composite and the blur, in registers b0 to b2.
  uniforms: [Option<ID3D11Buffer>; 3],
  instances: RefCell<Option<(ID3D11Buffer, usize)>>,
  max_side: i32,
}

thread_local! {
    static GPU: RefCell<Weak<Gpu>> = const { RefCell::new(Weak::new()) };
}

// Made again after the device was lost.
fn gpu() -> Result<Rc<Gpu>> {
  GPU.with(|slot| {
    let mut slot = slot.borrow_mut();
    if let Some(gpu) = slot.upgrade()
            // SAFETY: a plain device query.
            && unsafe { gpu.device.GetDeviceRemovedReason() }.is_ok()
    {
      return Ok(gpu);
    }
    let gpu = Rc::new(Gpu::new()?);
    *slot = Rc::downgrade(&gpu);
    Ok(gpu)
  })
}

#[cfg(renderer_shaders)]
macro_rules! bytecode {
  ($entry:literal) => {
    include_bytes!(concat!(env!("OUT_DIR"), "/", $entry, ".cso")).as_slice()
  };
}

#[cfg(not(renderer_shaders))]
macro_rules! bytecode {
  ($entry:literal) => {{
    static CODE: std::sync::LazyLock<Result<Vec<u8>, String>> =
      std::sync::LazyLock::new(|| compile($entry).map_err(|error| error.to_string()));
    CODE
      .as_deref()
      .map_err(|error| anyhow::anyhow!("{error}"))?
  }};
}

#[cfg(not(renderer_shaders))]
fn compile(entry: &str) -> Result<Vec<u8>> {
  use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
  let source = include_str!("shaders.hlsl");
  let name = format!("{entry}\0");
  let target: &[u8] = match entry.ends_with("_vertex") {
    true => b"vs_4_0\0",
    false => b"ps_4_0\0",
  };
  let (mut code, mut errors) = (None, None);
  // SAFETY: the source and the terminated names outlive the call, which writes the two blobs.
  let compiled = unsafe {
    D3DCompile(
      source.as_ptr().cast(),
      source.len(),
      PCSTR::null(),
      None,
      None::<&ID3DInclude>,
      PCSTR(name.as_ptr()),
      PCSTR(target.as_ptr()),
      D3DCOMPILE_OPTIMIZATION_LEVEL3,
      0,
      &mut code,
      Some(&mut errors),
    )
  };
  // SAFETY: a blob holds as many bytes as it reports.
  let read = |blob: &ID3DBlob| unsafe {
    slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
  };
  if let Err(error) = compiled {
    let log = errors.map(|log| String::from_utf8_lossy(read(&log)).into_owned());
    anyhow::bail!(
      "shader {entry}: {}",
      log.unwrap_or_else(|| error.to_string())
    );
  }
  Ok(read(&code.context("no shader code")?).to_vec())
}

fn made<T>(value: Option<T>, what: &str) -> Result<T> {
  value.with_context(|| format!("no {what}"))
}

impl Gpu {
  fn new() -> Result<Self> {
    let open = |driver| -> Result<_> {
      let (mut device, mut context, mut level) = (None, None, D3D_FEATURE_LEVEL::default());
      // SAFETY: the out pointers are locals.
      unsafe {
        D3D11CreateDevice(
          None::<&IDXGIAdapter>,
          driver,
          HMODULE::default(),
          D3D11_CREATE_DEVICE_BGRA_SUPPORT,
          Some(&[
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
          ]),
          D3D11_SDK_VERSION,
          Some(&mut device),
          Some(&mut level),
          Some(&mut context),
        )?;
      }
      Ok((
        made(device, "Direct3D device")?,
        made(context, "device context")?,
        level,
      ))
    };
    let (device, context, level) =
      open(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| open(D3D_DRIVER_TYPE_WARP))?;
    // SAFETY: COM calls on the new device. Descriptions are locals that outlive the calls.
    unsafe {
      let dxgi: IDXGIDevice = device.cast()?;
      let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
      let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
      let stage = |vertex: &[u8], fragment: &[u8]| -> Result<Stage> {
        let (mut vs, mut ps) = (None, None);
        device.CreateVertexShader(vertex, None, Some(&mut vs))?;
        device.CreatePixelShader(fragment, None, Some(&mut ps))?;
        Ok((made(vs, "vertex shader")?, made(ps, "pixel shader")?))
      };
      let draw_code = bytecode!("draw_vertex");
      let draw = stage(draw_code, bytecode!("draw_fragment"))?;
      let attributes: Vec<_> = (0..ATTRIBUTES as u32)
        .map(|index| D3D11_INPUT_ELEMENT_DESC {
          SemanticName: PCSTR(c"I".as_ptr().cast()),
          SemanticIndex: index,
          Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
          InputSlot: 0,
          AlignedByteOffset: index * 16,
          InputSlotClass: D3D11_INPUT_PER_INSTANCE_DATA,
          InstanceDataStepRate: 1,
        })
        .collect();
      let mut layout = None;
      device.CreateInputLayout(&attributes, draw_code, Some(&mut layout))?;
      // Shaders return premultiplied colors. Blurs replace what the target holds.
      let blend = |on: bool| -> Result<ID3D11BlendState> {
        let target = D3D11_RENDER_TARGET_BLEND_DESC {
          BlendEnable: on.into(),
          SrcBlend: D3D11_BLEND_ONE,
          DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
          BlendOp: D3D11_BLEND_OP_ADD,
          SrcBlendAlpha: D3D11_BLEND_ONE,
          DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
          BlendOpAlpha: D3D11_BLEND_OP_ADD,
          RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mut made_state = None;
        let all = D3D11_BLEND_DESC {
          RenderTarget: [target; 8],
          ..Default::default()
        };
        device.CreateBlendState(&all, Some(&mut made_state))?;
        made(made_state, "blend state")
      };
      // Pages and layers have one level, so the sampler reads level 0 only.
      let edges = D3D11_TEXTURE_ADDRESS_CLAMP;
      let mut sampler = None;
      device.CreateSamplerState(
        &D3D11_SAMPLER_DESC {
          Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
          AddressU: edges,
          AddressV: edges,
          AddressW: edges,
          MaxAnisotropy: 1,
          ComparisonFunc: D3D11_COMPARISON_NEVER,
          ..Default::default()
        },
        Some(&mut sampler),
      )?;
      // Composite transforms can mirror quads, so no side is culled.
      let rasterizer = |scissor: bool| -> Result<_> {
        let mut state = None;
        device.CreateRasterizerState(
          &D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            ScissorEnable: scissor.into(),
            ..Default::default()
          },
          Some(&mut state),
        )?;
        made(state, "rasterizer state")
      };
      let mut options = D3D11_FEATURE_DATA_D3D11_OPTIONS::default();
      let clear_rect = if device
        .CheckFeatureSupport(
          D3D11_FEATURE_D3D11_OPTIONS,
          (&raw mut options).cast(),
          size_of_val(&options) as u32,
        )
        .is_ok()
        && options.ClearView.as_bool()
      {
        context.cast().ok()
      } else {
        None
      };
      let uniform = |bytes: usize| dynamic(&device, bytes, D3D11_BIND_CONSTANT_BUFFER).map(Some);
      Ok(Self {
        layout: made(layout, "input layout")?,
        draw,
        composite: stage(
          bytecode!("composite_vertex"),
          bytecode!("composite_fragment"),
        )?,
        blur: stage(bytecode!("blur_vertex"), bytecode!("blur_fragment"))?,
        over: blend(true)?,
        replace: blend(false)?,
        sampler: made(sampler, "sampler")?,
        rasterizer: rasterizer(false)?,
        scissor: rasterizer(true)?,
        clear_rect,
        uniforms: [
          uniform(size_of::<Globals>())?,
          uniform(size_of::<Composite>())?,
          uniform(size_of::<Blur>())?,
        ],
        instances: RefCell::new(None),
        max_side: if level.0 >= D3D_FEATURE_LEVEL_11_0.0 {
          16384
        } else {
          8192
        },
        device,
        context,
        factory,
        composition,
      })
    }
  }

  fn write<T: Plain>(&self, buffer: &Option<ID3D11Buffer>, value: &T) -> Result<()> {
    let buffer = buffer.as_ref().context("no uniform buffer")?;
    fill(&self.context, buffer, bytes(slice::from_ref(value)))
  }

  fn instances(&self, data: &[u8]) -> Result<Option<ID3D11Buffer>> {
    if data.is_empty() {
      return Ok(None);
    }
    ensure!(
      data.len() <= MAX_INSTANCE_BYTES,
      "a frame has more than {MAX_INSTANCE_BYTES} bytes of instances"
    );
    let mut slot = self.instances.borrow_mut();
    if slot.as_ref().is_none_or(|(_, room)| *room < data.len()) {
      let room = data.len().next_power_of_two().max(64 << 10);
      let buffer = dynamic(&self.device, room, D3D11_BIND_VERTEX_BUFFER)?;
      *slot = Some((buffer, room));
    }
    let (buffer, _) = slot.as_ref().context("no instance buffer")?;
    fill(&self.context, buffer, data)?;
    Ok(Some(buffer.clone()))
  }
}

fn dynamic(device: &ID3D11Device, bytes: usize, bind: D3D11_BIND_FLAG) -> Result<ID3D11Buffer> {
  let mut buffer = None;
  // SAFETY: a plain resource creation from a local description.
  unsafe {
    device.CreateBuffer(
      &D3D11_BUFFER_DESC {
        ByteWidth: bytes as u32,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: bind.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        ..Default::default()
      },
      None,
      Some(&mut buffer),
    )?;
  }
  made(buffer, "buffer")
}

// Callers unmap it.
fn map(
  context: &ID3D11DeviceContext,
  resource: impl windows::core::Param<ID3D11Resource>,
  how: D3D11_MAP,
) -> Result<D3D11_MAPPED_SUBRESOURCE> {
  let mut mapped = Default::default();
  // SAFETY: the out struct is a local.
  unsafe { context.Map(resource, 0, how, 0, Some(&mut mapped))? };
  Ok(mapped)
}

// The buffer must hold at least `data`.
fn fill(context: &ID3D11DeviceContext, buffer: &ID3D11Buffer, data: &[u8]) -> Result<()> {
  let open = map(context, buffer, D3D11_MAP_WRITE_DISCARD)?;
  // SAFETY: the mapping covers the whole buffer, which callers size for the data.
  unsafe {
    data
      .as_ptr()
      .copy_to_nonoverlapping(open.pData.cast(), data.len());
    context.Unmap(buffer, 0);
  }
  Ok(())
}

const ONE_SAMPLE: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC {
  Count: 1,
  Quality: 0,
};

// The CPU reads it when `bind` is empty.
fn texture(
  device: &ID3D11Device,
  [width, height]: [u32; 2],
  format: DXGI_FORMAT,
  bind: D3D11_BIND_FLAG,
) -> Result<ID3D11Texture2D> {
  let readable = bind.0 == 0;
  let spec = D3D11_TEXTURE2D_DESC {
    Width: width,
    Height: height,
    MipLevels: 1,
    ArraySize: 1,
    Format: format,
    SampleDesc: ONE_SAMPLE,
    Usage: if readable {
      D3D11_USAGE_STAGING
    } else {
      D3D11_USAGE_DEFAULT
    },
    BindFlags: bind.0 as u32,
    CPUAccessFlags: if readable {
      D3D11_CPU_ACCESS_READ.0 as u32
    } else {
      0
    },
    MiscFlags: 0,
  };
  let mut made_texture = None;
  // SAFETY: a plain resource creation from a local description.
  unsafe { device.CreateTexture2D(&spec, None, Some(&mut made_texture))? };
  made(made_texture, "texture")
}

struct Image {
  pixels: ID3D11Texture2D,
  draw_to: Option<ID3D11RenderTargetView>,
  read: Option<ID3D11ShaderResourceView>,
}

impl Image {
  fn new(device: &ID3D11Device, pixels: ID3D11Texture2D, bind: D3D11_BIND_FLAG) -> Result<Self> {
    let (mut draw_to, mut read) = (None, None);
    // SAFETY: views of a live texture that has these bindings.
    unsafe {
      if bind.contains(D3D11_BIND_RENDER_TARGET) {
        device.CreateRenderTargetView(&pixels, None, Some(&mut draw_to))?;
      }
      if bind.contains(D3D11_BIND_SHADER_RESOURCE) {
        device.CreateShaderResourceView(&pixels, None, Some(&mut read))?;
      }
    }
    Ok(Self {
      pixels,
      draw_to,
      read,
    })
  }
}

// A window has one composition target.
struct Surface {
  chain: IDXGISwapChain1,
  next_buffer: u32,
  back: Option<Image>,
  _target: IDCompositionTarget,
  _visual: IDCompositionVisual,
}

fn back_buffer(gpu: &Gpu, chain: &IDXGISwapChain1) -> Result<Image> {
  // SAFETY: a plain query of a live swap chain.
  let pixels = unsafe { chain.GetBuffer(0)? };
  Image::new(&gpu.device, pixels, D3D11_BIND_RENDER_TARGET)
}

impl Surface {
  fn new(gpu: &Gpu, hwnd: HWND, size: [u32; 2], opaque: bool) -> Result<Self> {
    let chain_spec = DXGI_SWAP_CHAIN_DESC1 {
      Width: size[0],
      Height: size[1],
      Format: FORMAT,
      SampleDesc: ONE_SAMPLE,
      BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
      BufferCount: SWAP_BUFFERS,
      SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
      AlphaMode: match opaque {
        true => DXGI_ALPHA_MODE_IGNORE,
        false => DXGI_ALPHA_MODE_PREMULTIPLIED,
      },
      ..Default::default()
    };
    // SAFETY: COM calls with a live device, and a window that outlives its surface.
    unsafe {
      let chain = gpu
        .factory
        .CreateSwapChainForComposition(&gpu.device, &chain_spec, None)?;
      let target = gpu.composition.CreateTargetForHwnd(hwnd, false)?;
      let visual = gpu.composition.CreateVisual()?;
      visual.SetContent(&chain)?;
      target.SetRoot(&visual)?;
      gpu.composition.Commit()?;
      Ok(Self {
        next_buffer: 0,
        back: Some(back_buffer(gpu, &chain)?),
        chain,
        _target: target,
        _visual: visual,
      })
    }
  }
}

pub(crate) struct Renderer {
  gpu: Rc<Gpu>,
  // Each window has its own atlas, since its sweeps and frame counts are for the scene of one window.
  atlas: Rc<Atlas>,
  hwnd: HWND,
  opaque: bool,
  background: [f32; 4],
  size: [u32; 2],
  surface: Option<Surface>,
  history: FrameHistory<u32>,
  pool: Pool<Image>,
  frame: RenderFrame,
  pub snapshots: Vec<crate::Snapshot>,
  // Staging textures of the snapshot layers of the last frame, for the next one with the same sizes.
  staging: Vec<ID3D11Texture2D>,
}

impl Renderer {
  pub fn new(hwnd: HWND, size: [u32; 2], transparent: bool) -> Result<Self> {
    let gpu = gpu()?;
    let size = size.map(|side| side.max(1));
    let surface = Surface::new(&gpu, hwnd, size, !transparent)?;
    Ok(Self {
      atlas: Rc::new(Atlas::new(Pages::new(&gpu))),
      gpu,
      hwnd,
      opaque: !transparent,
      background: [0., 0., 0., f32::from(u8::from(!transparent))],
      size,
      surface: Some(surface),
      history: FrameHistory::new(),
      pool: Pool::default(),
      frame: RenderFrame::default(),
      snapshots: Vec::new(),
      staging: Vec::new(),
    })
  }

  pub fn atlas(&self) -> &Rc<Atlas> {
    &self.atlas
  }

  pub fn set_background(&mut self, color: Color) {
    self.history.clear();
    self.background = match self.opaque {
      true => [color.r, color.g, color.b, 1.],
      false => [
        color.r * color.a,
        color.g * color.a,
        color.b * color.a,
        color.a,
      ],
    };
  }

  pub fn resize(&mut self, size: [u32; 2]) -> Result<()> {
    let size = size.map(|side| side.max(1));
    if size == self.size {
      return Ok(());
    }
    self.size = size;
    self.history.clear();
    let Some(mut surface) = self.surface.take() else {
      return Ok(());
    };
    // The swap chain resizes only once nothing holds its buffers.
    surface.back = None;
    // SAFETY: the back buffer and its view are released and unbound.
    unsafe {
      self.gpu.context.OMSetRenderTargets(None, None);
      surface.chain.ResizeBuffers(
        SWAP_BUFFERS,
        size[0],
        size[1],
        FORMAT,
        DXGI_SWAP_CHAIN_FLAG::default(),
      )?;
    }
    surface.back = Some(back_buffer(&self.gpu, &surface.chain)?);
    self.surface = Some(surface);
    Ok(())
  }

  // Layers go; the swap chain keeps the last frame on screen. Direct3D orders the writes to freed tiles
  // after the frames that read them.
  pub fn release(&mut self, scene: &Scene) {
    self.atlas.release(scene.texels());
    self.frame.clear_pool(&mut self.pool);
    self.staging.clear();
    self.gpu.instances.take();
  }

  pub fn draw(&mut self, scene: &Scene, capture: bool) -> Option<Result<([u32; 2], Vec<u8>)>> {
    match self.render(scene, capture) {
      Ok(pixels) => pixels.map(|pixels| Ok((self.size, pixels))),
      Err(error) => {
        self.history.clear();
        self.frame.clear_pool(&mut self.pool);
        eprintln!("apps: failed to render: {error:#}");
        // SAFETY: a plain device query.
        if unsafe { self.gpu.device.GetDeviceRemovedReason() }.is_err() {
          // The next frame makes a new device. Every window must draw again on it.
          self.surface = None;
          super::run_after(Duration::from_millis(100), || {
            crate::platform::events().device_lost()
          });
        }
        capture.then_some(Err(error))
      }
    }
  }

  fn render(&mut self, scene: &Scene, capture: bool) -> Result<Option<Vec<u8>>> {
    let gpu = gpu()?;
    if !Rc::ptr_eq(&gpu, &self.gpu) || self.surface.is_none() {
      // The old composition target must go before the window takes a new one.
      self.surface = None;
      self.frame.clear_pool(&mut self.pool);
      self.history.clear();
      // The scene reads tiles of the lost atlas, so the windows build again on the empty one.
      let lost = !Rc::ptr_eq(&gpu, &self.gpu);
      if lost {
        self.staging.clear();
        self.atlas.clear(Pages::new(&gpu));
        super::run_after(Duration::ZERO, || crate::platform::events().device_lost());
      }
      self.gpu = gpu;
      self.surface = Some(Surface::new(&self.gpu, self.hwnd, self.size, self.opaque)?);
      if lost {
        ensure!(!capture, "The GPU was lost");
        return Ok(None);
      }
    }
    let own = scene.frame_damage(self.size, !capture && !self.history.is_empty(), capture);
    if own.as_ref().is_some_and(Vec::is_empty) {
      return Ok(None);
    }
    let surface = self.surface.as_ref().context("no surface")?;
    // WARNING: D3D11 remaps buffer zero across flips. Track successful presents to identify its pixels.
    let buffer = surface.next_buffer;
    let damage = if own.is_some() && scene.shift.is_none() && self.gpu.clear_rect.is_some() {
      self.history.repair(scene, self.size, |old| *old == buffer)
    } else {
      None
    };
    let mut frame = mem::take(&mut self.frame);
    frame.prepare_scissors(damage.unwrap_or_default(), false);
    frame.take_spare(&self.pool);
    frame.record(scene, self.size, self.gpu.max_side as u32, true);
    let encoded = self.encode(&frame);
    // The CPU reads the copies after the present, so the GPU has the frame first.
    let mut spare = mem::take(&mut self.staging);
    let shots: Vec<_> = (frame.shots.iter())
      .filter(|_| encoded.is_ok())
      .filter_map(|&(key, target, region)| {
        let size = [region[2] as u32, region[3] as u32];
        let layer = frame.pooled(&self.pool, target)?;
        let copy = copy_out(&self.gpu, &layer.pixels, size, &mut spare);
        let copy = copy.inspect_err(|error| eprintln!("apps: failed to read a layer: {error:#}"));
        Some((key, size, copy.ok()?))
      })
      .collect();
    self.frame = frame;
    encoded?;
    let surface = self.surface.as_mut().context("no surface")?;
    let back = surface.back.as_ref().context("no back buffer")?;
    let whole = capture
      .then(|| copy_out(&self.gpu, &back.pixels, self.size, &mut Vec::new()))
      .transpose()?;
    // The pacing thread times frames, so presents don't wait for a vertical blank.
    // SAFETY: presents the back buffer that was just drawn.
    let mut dirty: Vec<_> = self.frame.damage().iter().copied().map(rectangle).collect();
    let params = DXGI_PRESENT_PARAMETERS {
      DirtyRectsCount: dirty.len() as u32,
      pDirtyRects: if dirty.is_empty() {
        std::ptr::null_mut()
      } else {
        dirty.as_mut_ptr()
      },
      ..Default::default()
    };
    let status = unsafe { surface.chain.Present1(0, DXGI_PRESENT(0), &params) };
    status.ok()?;
    if status == S_OK {
      surface.next_buffer = (buffer + 1) % SWAP_BUFFERS;
      self
        .history
        .presented(buffer, own.filter(|_| scene.shift.is_none()));
      #[cfg(feature = "test-frames")]
      crate::test_frames::submitted();
    } else {
      self.history.clear();
    }
    for (key, size, copy) in shots {
      match read_out(&self.gpu, &copy, size) {
        Ok(pixels) => self.snapshots.push(crate::Snapshot { key, size, pixels }),
        Err(error) => eprintln!("apps: failed to read a layer: {error:#}"),
      }
      self.staging.push(copy);
    }
    whole
      .map(|copy| read_out(&self.gpu, &copy, self.size))
      .transpose()
  }

  fn encode(&mut self, frame: &RenderFrame) -> Result<()> {
    let gpu = &*self.gpu;
    frame.fill_pool(&mut self.pool, |size| {
      let bind = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
      Image::new(&gpu.device, texture(&gpu.device, size, FORMAT, bind)?, bind)
    })?;
    let context = &gpu.context;
    let instances = gpu.instances(bytes(&frame.instances))?;
    let back = self
      .surface
      .as_ref()
      .and_then(|surface| surface.back.as_ref())
      .context("no back buffer")?;
    let image = |target: Target| frame.pooled(&self.pool, target).unwrap_or(back);
    let source = |target: Target| image(target).read.clone();
    let pages = self.atlas.pages.borrow();
    let page = |kind, index: Option<u32>| index.and_then(|index| pages.view(kind, index));
    let none: [Option<ID3D11ShaderResourceView>; 3] = Default::default();
    let bind = |target: Target, clear: bool, scissor: Option<RECT>| -> Result<()> {
      let view = &image(target).draw_to;
      let [width, height] = frame.pixels(target);
      // SAFETY: state changes on live resources. Sources unbind first, since the target can be one.
      unsafe {
        context.PSSetShaderResources(0, Some(&none));
        context.OMSetRenderTargets(Some(slice::from_ref(view)), None);
        context.RSSetViewports(Some(&[D3D11_VIEWPORT {
          Width: width,
          Height: height,
          MaxDepth: 1.,
          ..Default::default()
        }]));
        let scissor = scissor.filter(|_| target == Target::Frame);
        if let Some(rect) = scissor {
          context.RSSetState(&gpu.scissor);
          context.RSSetScissorRects(Some(&[rect]));
        } else {
          context.RSSetState(&gpu.rasterizer);
        }
        if clear && let Some(view) = view {
          let color = match target {
            Target::Frame => self.background,
            Target::Layer(_) => [0.; 4],
          };
          if let Some(rect) = scissor {
            gpu
              .clear_rect
              .as_ref()
              .context("no rectangular clear")?
              .ClearView(view, &color, Some(&[rect]));
          } else {
            context.ClearRenderTargetView(view, &color);
          }
        }
      }
      gpu.write(&gpu.uniforms[0], &frame.globals(target, TEXT_CONTRAST))
    };
    let quad =
      |stage: &Stage, blend: &ID3D11BlendState, sources: &[Option<ID3D11ShaderResourceView>]| {
        // SAFETY: state changes and a draw with live shaders and views.
        unsafe {
          context.VSSetShader(&stage.0, None);
          context.PSSetShader(&stage.1, None);
          context.OMSetBlendState(blend, None, u32::MAX);
          context.PSSetShaderResources(0, Some(sources));
          context.Draw(4, 0);
        }
      };
    let stride = size_of::<Instance>() as u32;
    // SAFETY: state that every draw of the frame shares.
    unsafe {
      context.IASetInputLayout(&gpu.layout);
      context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
      context.IASetVertexBuffers(0, 1, Some(&instances), Some(&stride), Some(&0u32));
      context.VSSetConstantBuffers(0, Some(&gpu.uniforms));
      context.PSSetConstantBuffers(0, Some(&gpu.uniforms));
      context.PSSetSamplers(0, Some(&[Some(gpu.sampler.clone())]));
    }
    let (mut current, mut bound) = (Target::Frame, false);
    let mut scissor = None;
    for command in &frame.commands {
      match *command {
        Command::Pass(target, false)
          if bound && frame.texture(target) == frame.texture(current) =>
        {
          current = target;
          gpu.write(&gpu.uniforms[0], &frame.globals(target, TEXT_CONTRAST))?;
        }
        // Targets clear at once, since a later pass can draw into them.
        Command::Pass(target, clear) => {
          current = target;
          bind(target, clear, scissor)?;
          bound = true;
        }
        Command::Draw {
          ref instances,
          mask_page,
          color_page,
        } => {
          if !bound {
            bind(current, false, scissor)?;
            bound = true;
          }
          // SAFETY: the instance buffer holds this frame, and the pages are live.
          unsafe {
            context.VSSetShader(&gpu.draw.0, None);
            context.PSSetShader(&gpu.draw.1, None);
            context.OMSetBlendState(&gpu.over, None, u32::MAX);
            context.PSSetShaderResources(
              0,
              Some(&[
                page(PageKind::Mask, mask_page),
                page(PageKind::Color, color_page),
              ]),
            );
            context.DrawInstanced(4, instances.len() as u32, 0, instances.start);
          }
        }
        Command::Blur { src, dst, index } => {
          bind(dst, true, None)?;
          gpu.write(&gpu.uniforms[2], &frame.blurs[index as usize])?;
          quad(&gpu.blur, &gpu.replace, &[source(src)]);
          bound = false;
        }
        Command::Copy { src, dst, region } => {
          let (from, to) = (frame.origin(src), frame.origin(dst));
          let [left, top] = [region[0] - from[0], region[1] - from[1]].map(|v| v as u32);
          // SAFETY: the region lies within both textures, which have the same format.
          unsafe {
            context.CopySubresourceRegion(
              &image(dst).pixels,
              0,
              (region[0] - to[0]) as u32,
              (region[1] - to[1]) as u32,
              0,
              &image(src).pixels,
              0,
              Some(&D3D11_BOX {
                left,
                top,
                front: 0,
                right: left + region[2] as u32,
                bottom: top + region[3] as u32,
                back: 1,
              }),
            );
          }
        }
        Command::Scissor(region) => {
          scissor = region.map(rectangle);
          bound = false;
        }
        Command::Composite {
          src,
          mask,
          backdrop,
          index,
        } => {
          if !bound {
            bind(current, false, scissor)?;
            bound = true;
          }
          gpu.write(&gpu.uniforms[1], &frame.composites[index as usize])?;
          let layer = source(src);
          let mask = match mask {
            Some(Mask::Page(mask)) => page(PageKind::Color, Some(mask)),
            Some(Mask::Layer(mask)) => source(mask),
            None => None,
          }
          .or_else(|| layer.clone());
          let below = backdrop.map_or_else(|| layer.clone(), source);
          quad(&gpu.composite, &gpu.over, &[layer, mask, below]);
        }
      }
    }
    // SAFETY: unbinds the layers, which the next frame draws into.
    unsafe { context.PSSetShaderResources(0, Some(&none)) };
    Ok(())
  }
}

fn rectangle([left, top, width, height]: [i32; 4]) -> RECT {
  RECT {
    left,
    top,
    right: left + width,
    bottom: top + height,
  }
}

// Copies the top left `size` pixels of a texture into a staging texture, from `spare` when one has the size.
fn copy_out(
  gpu: &Gpu,
  source: &ID3D11Texture2D,
  size: [u32; 2],
  spare: &mut Vec<ID3D11Texture2D>,
) -> Result<ID3D11Texture2D> {
  let sized = |copy: &ID3D11Texture2D| {
    let mut spec = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: a plain query into a local.
    unsafe { copy.GetDesc(&mut spec) };
    [spec.Width, spec.Height] == size
  };
  let copy = match spare.iter().position(sized) {
    Some(at) => spare.swap_remove(at),
    None => texture(&gpu.device, size, FORMAT, D3D11_BIND_FLAG(0))?,
  };
  let part = D3D11_BOX {
    left: 0,
    top: 0,
    front: 0,
    right: size[0],
    bottom: size[1],
    back: 1,
  };
  // SAFETY: the copy has the format of the source, which is at least as large.
  unsafe { (gpu.context).CopySubresourceRegion(&copy, 0, 0, 0, 0, source, 0, Some(&part)) };
  Ok(copy)
}

// Reads the pixels of a staging texture, as RGBA, once the GPU has written them.
fn read_out(gpu: &Gpu, copy: &ID3D11Texture2D, size: [u32; 2]) -> Result<Vec<u8>> {
  let open = map(&gpu.context, copy, D3D11_MAP_READ)?;
  let row = size[0] as usize * 4;
  let mut pixels = vec![0u8; row * size[1] as usize];
  for (y, line) in pixels.chunks_exact_mut(row).enumerate() {
    // SAFETY: each mapped row holds `RowPitch` bytes, of which the first `row` are pixels.
    unsafe {
      let start = open.pData.cast::<u8>().add(y * open.RowPitch as usize);
      line.copy_from_slice(slice::from_raw_parts(start, row));
    }
  }
  // SAFETY: ends the mapping made above.
  unsafe { gpu.context.Unmap(copy, 0) };
  for bgra in pixels.as_chunks_mut::<4>().0 {
    bgra.swap(0, 2);
  }
  Ok(pixels)
}

// Atlas pages: mask pages keep coverage in red, color pages are BGRA like the frame.
pub(crate) struct Pages {
  device: ID3D11Device,
  context: ID3D11DeviceContext,
  max: i32,
  // Indexed by `PageKind`.
  pages: [PageList<Image>; 2],
}

impl Pages {
  fn new(gpu: &Gpu) -> Self {
    Self {
      device: gpu.device.clone(),
      context: gpu.context.clone(),
      max: gpu.max_side,
      pages: Default::default(),
    }
  }

  fn view(&self, kind: PageKind, index: u32) -> Option<ID3D11ShaderResourceView> {
    self.pages[kind as usize].get(index as usize)?.read.clone()
  }
}

impl PageStore for Pages {
  fn insert(
    &mut self,
    kind: PageKind,
    size: Size<i32>,
    bytes: &[u8],
  ) -> Result<(usize, Rect<i32>, u32)> {
    let format = match kind {
      PageKind::Mask => DXGI_FORMAT_R8_UNORM,
      PageKind::Color => FORMAT,
    };
    let row = bytes.len() / size.height as usize;
    let (device, context) = (&self.device, &self.context);
    let (index, page, rect, id) = self.pages[kind as usize].allocate(size, |size| {
      let side = [size.width as u32, size.height as u32];
      let bind = D3D11_BIND_SHADER_RESOURCE;
      Image::new(device, texture(device, side, format, bind)?, bind)
    })?;
    let (x, y) = (rect.origin.x as u32, rect.origin.y as u32);
    // SAFETY: the bytes cover the tile, which lies within the page.
    unsafe {
      context.UpdateSubresource(
        &page.pixels,
        0,
        Some(&D3D11_BOX {
          left: x,
          top: y,
          front: 0,
          right: x + size.width as u32,
          bottom: y + size.height as u32,
          back: 1,
        }),
        bytes.as_ptr().cast(),
        row as u32,
        0,
      );
    }
    Ok((index, rect, id))
  }

  fn remove(&mut self, tile: Tile) {
    self.pages[tile.kind as usize].free(tile.page as usize, tile.id);
  }

  fn trim(&mut self) {
    for list in &mut self.pages {
      list.trim();
    }
  }

  fn max_side(&self) -> i32 {
    self.max
  }
}
