//! Device acquisition: the adapter, the device, the queue, and the offscreen
//! stand-in the tests render into.
//!
//! ## Why the offscreen target exists
//!
//! The acceptance for this crate is "Hello is displayed", and a test that needs
//! a window proves two things at once: that the drawing works *and* that the
//! machine has a display. This one is a CI machine. So every render test in this
//! crate draws into a plain texture with no surface, reads the pixels back, and
//! asserts on them — the window path is a separate, human-visible check.

use std::fmt;

/// Which adapter to prefer.
///
/// `LowPower` is not a wish about power: on a machine with no discrete GPU the
/// only adapter *is* the CPU rasterizer, and asking for `HighPerformance` there
/// buys nothing but a slower path to the same device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerPreference {
    LowPower,
    HighPerformance,
}

/// Why there is no GPU to talk to.
///
/// `NoAdapter` carries the wgpu error as text because the caller is a log line
/// or a UI error box, not a match: the distinction that matters is "there is
/// nothing to draw on", and the driver message is what tells a person which
/// layer refused.
#[derive(Debug)]
pub enum GpuError {
    NoAdapter(String),
    DeviceLost(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GpuError::NoAdapter(d) => write!(f, "no GPU adapter: {d}"),
            GpuError::DeviceLost(d) => write!(f, "the GPU device was lost: {d}"),
        }
    }
}

impl std::error::Error for GpuError {}

/// Adapter class allowed during one backend-selection step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterClass {
    Hardware,
    Any,
    Cpu,
}

/// One backend attempt in the Windows GPU-first fallback chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendAttempt {
    pub backends: wgpu::Backends,
    pub adapter_class: AdapterClass,
    pub label: &'static str,
}

/// Ordered backend attempts. `forced` mirrors wgpu's WGPU_BACKEND syntax and,
/// when supplied, prevents all automatic backend fallback. Windows tries
/// hardware DX12, Vulkan and GL in that order, then WARP and a CPU adapter.
pub fn backend_attempts(is_windows: bool, forced: Option<&str>) -> Vec<BackendAttempt> {
    if let Some(forced) = forced {
        return vec![BackendAttempt {
            backends: wgpu::Backends::from_comma_list(forced),
            adapter_class: AdapterClass::Any,
            label: "WGPU_BACKEND override",
        }];
    }
    if !is_windows {
        return vec![BackendAttempt {
            backends: wgpu::Backends::all(),
            adapter_class: AdapterClass::Any,
            label: "default backends",
        }];
    }
    vec![
        BackendAttempt {
            backends: wgpu::Backends::DX12,
            adapter_class: AdapterClass::Hardware,
            label: "DX12 hardware",
        },
        BackendAttempt {
            backends: wgpu::Backends::VULKAN,
            adapter_class: AdapterClass::Hardware,
            label: "Vulkan hardware",
        },
        BackendAttempt {
            backends: wgpu::Backends::GL,
            adapter_class: AdapterClass::Hardware,
            label: "OpenGL hardware fallback",
        },
        BackendAttempt {
            backends: wgpu::Backends::DX12,
            adapter_class: AdapterClass::Cpu,
            label: "DX12 software adapter (WARP)",
        },
        BackendAttempt {
            backends: wgpu::Backends::all(),
            adapter_class: AdapterClass::Cpu,
            label: "CPU adapter fallback",
        },
    ]
}

/// Runs backend steps in order and returns the step that produced a usable
/// result. The callback owns instance/surface creation so each step can use a
/// fresh instance restricted to that step's mask.
pub fn run_backend_attempts<T>(
    attempts: impl IntoIterator<Item = BackendAttempt>,
    mut try_attempt: impl FnMut(BackendAttempt) -> Result<T, GpuError>,
) -> Result<(T, BackendAttempt), GpuError> {
    let mut last_error = GpuError::NoAdapter("no backend attempt was available".into());
    for attempt in attempts {
        match try_attempt(attempt) {
            Ok(value) => {
                tracing::info!(step = attempt.label, "GPU backend step selected");
                return Ok((value, attempt));
            }
            Err(error) => {
                tracing::warn!(step = attempt.label, %error, "GPU backend attempt failed");
                last_error = error;
            }
        }
    }
    Err(last_error)
}

fn runtime_attempts() -> Vec<BackendAttempt> {
    backend_attempts(
        cfg!(target_os = "windows"),
        std::env::var("WGPU_BACKEND").ok().as_deref(),
    )
}

fn runtime_backends() -> wgpu::Backends {
    wgpu::Backends::from_env().unwrap_or_else(|| {
        if cfg!(target_os = "windows") {
            wgpu::Backends::DX12 | wgpu::Backends::VULKAN
        } else {
            wgpu::Backends::all()
        }
    })
}

/// The instance, the adapter, the device and the queue, in one call.
///
/// The **instance** is in the return value on purpose: a wgpu surface belongs
/// to the instance that created it, so a caller that wants a surface must use
/// *this* one. Making a second instance for the surface fails at the first frame
/// with "Cannot get non-existent resource AdapterId" — an error whose message
/// points nowhere near its cause, which is why it is written down here.
///
/// The wgpu 30 API this compiles against, verified on this machine:
/// `Instance::default()` (there is no `Default` on `InstanceDescriptor`),
/// `request_adapter` takes `apply_limit_buckets` and returns `Result`, not
/// `Option`.
pub fn adapter_and_device(
    preference: PowerPreference,
) -> Result<(wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue), GpuError> {
    // The machine-wide device lane: a test process that gets here takes the
    // lock every GPU runner on the machine honours — see
    // [`crate::device_lane`]. It is a no-op for the product and for a process
    // whose runner already holds the lane.
    crate::device_lane::hold_for_process().map_err(|e| GpuError::DeviceLost(e.to_string()))?;
    let ((instance, adapter, device, queue), _) =
        run_backend_attempts(runtime_attempts(), |attempt| {
            let instance = instance_with_display_and_backends(None, attempt.backends);
            choose_adapter_for_backends(
                &instance,
                attempt.backends,
                None,
                preference,
                attempt.adapter_class,
            )
            .and_then(|adapter| {
                device_for(&adapter).map(|(device, queue)| (instance, adapter, device, queue))
            })
        })?;
    Ok((instance, adapter, device, queue))
}

/// The instance, optionally with the window system's display handle, honouring
/// wgpu's environment variables (`WGPU_BACKEND`, `WGPU_ADAPTER_NAME` is handled
/// by [`choose_adapter`], `WGPU_POWER_PREF` likewise).
///
/// **The display handle is what lets the OpenGL backend work.** wgpu's GL
/// backend (EGL) cannot make a surface-compatible adapter without it, so an
/// instance built without one on a Linux VM (VMware SVGA3D: Vulkan is llvmpipe
/// only, OpenGL is the host-accelerated path) offers the CPU rasterizer and
/// nothing else. Windows starts with DX12/Vulkan-only instances and creates a
/// GL instance only after those backends fail.
pub fn instance_with_display(
    display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
) -> wgpu::Instance {
    instance_with_display_and_backends(display, runtime_backends())
}

/// Like [`instance_with_display`], but restricted to an explicit backend mask.
pub fn instance_with_display_and_backends(
    display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
    backends: wgpu::Backends,
) -> wgpu::Instance {
    let descriptor = match display {
        Some(d) => wgpu::InstanceDescriptor::new_with_display_handle_from_env(d),
        None => wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
    };
    let mut descriptor = descriptor;
    descriptor.backends = backends;
    wgpu::Instance::new(descriptor)
}

/// One line per adapter the instance offers: backend, device type, name.
/// `surface` filters nothing here, it only adds the "presents" column.
pub fn describe_adapters(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> String {
    describe_adapters_for_backends(instance, runtime_backends(), surface)
}

pub fn describe_adapters_for_backends(
    instance: &wgpu::Instance,
    backends: wgpu::Backends,
    surface: Option<&wgpu::Surface<'_>>,
) -> String {
    let mut out = String::new();
    for a in pollster::block_on(instance.enumerate_adapters(backends)) {
        let i = a.get_info();
        let presents = match surface {
            Some(s) => {
                if a.is_surface_supported(s) {
                    " presents=yes"
                } else {
                    " presents=no"
                }
            }
            None => "",
        };
        out.push_str(&format!(
            "{:?} / {:?} / {}{presents}\n",
            i.backend, i.device_type, i.name
        ));
    }
    out
}

/// A short name for the status strip and diagnostics, e.g. `SVGA3D (OpenGL)`.
pub fn adapter_label(adapter: &wgpu::Adapter) -> String {
    let i = adapter.get_info();
    let api = match i.backend {
        wgpu::Backend::Vulkan => "Vulkan",
        wgpu::Backend::Gl => "OpenGL",
        wgpu::Backend::Metal => "Metal",
        wgpu::Backend::Dx12 => "Direct3D 12",
        wgpu::Backend::BrowserWebGpu => "WebGPU",
        _ => "no backend",
    };
    // Mesa names read "SVGA3D; build: RELEASE;  LLVM;": keep the part before the first ';'.
    let name = i.name.split(';').next().unwrap_or(&i.name).trim();
    format!("{name} ({api})")
}

/// The adapter choice: from every adapter that can present to `surface` (all
/// of them when there is none), the `WGPU_ADAPTER_NAME` match if that variable
/// is set; otherwise **a non-CPU adapter before a CPU one** on any backend, the
/// `WGPU_POWER_PREF` / `preference` order within each class (discrete,
/// integrated, virtual), then the backend's own order. A CPU adapter is chosen
/// only when nothing else exists.
pub fn choose_adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
    preference: PowerPreference,
) -> Result<wgpu::Adapter, GpuError> {
    choose_adapter_for_backends(
        instance,
        runtime_backends(),
        surface,
        preference,
        AdapterClass::Any,
    )
}

pub fn choose_adapter_for_backends(
    instance: &wgpu::Instance,
    backends: wgpu::Backends,
    surface: Option<&wgpu::Surface<'_>>,
    preference: PowerPreference,
    class: AdapterClass,
) -> Result<wgpu::Adapter, GpuError> {
    let mut adapters: Vec<wgpu::Adapter> =
        pollster::block_on(instance.enumerate_adapters(backends))
            .into_iter()
            .filter(|a| {
                surface.is_none_or(|s| a.is_surface_supported(s))
                    && match class {
                        AdapterClass::Hardware => a.get_info().device_type != wgpu::DeviceType::Cpu,
                        AdapterClass::Any => true,
                        AdapterClass::Cpu => a.get_info().device_type == wgpu::DeviceType::Cpu,
                    }
            })
            .collect();
    if let Ok(name) = std::env::var("WGPU_ADAPTER_NAME") {
        let name = name.to_lowercase();
        adapters.retain(|a| a.get_info().name.to_lowercase().contains(&name));
    }
    let low = match std::env::var("WGPU_POWER_PREF").ok().as_deref() {
        Some("low") => true,
        Some("high") => false,
        _ => preference == PowerPreference::LowPower,
    };
    let rank = |t: wgpu::DeviceType| -> u8 {
        use wgpu::DeviceType::*;
        match (t, low) {
            (Cpu, _) => 9,
            (DiscreteGpu, false) => 0,
            (IntegratedGpu, false) => 1,
            (IntegratedGpu, true) => 0,
            (DiscreteGpu, true) => 1,
            (VirtualGpu, _) => 2,
            (Other, _) => 3,
        }
    };
    // `min_by_key` keeps the first of equals: the backend order is unchanged.
    adapters
        .into_iter()
        .min_by_key(|a| rank(a.get_info().device_type))
        .ok_or_else(|| {
            GpuError::NoAdapter("no adapter on any backend can present to this window".to_string())
        })
}

/// A device for `adapter`. The **adapter's own limits**, not the defaults: the
/// OpenGL backend (GLES 3.1 / GL 4.3) offers less than the defaults ask for.
pub fn device_for(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), GpuError> {
    let mut descriptor = wgpu::DeviceDescriptor::default();
    if adapter.get_info().backend == wgpu::Backend::Gl {
        // Vulkan, Metal and Direct3D 12 keep the defaults (unchanged draws).
        descriptor.required_limits = adapter.limits();
    }
    // **Memory usage, not performance** — the sub-allocator's block size is
    // the whole difference between a window that holds a few megabytes and a
    // window that holds a quarter of a gigabyte.
    //
    // Measured on native Windows: with the default hint the Direct3D 12
    // backend's allocator commits a device block of **128–256 MiB** for a
    // window whose whole surface is 2 MiB and whose glyph atlas is 4 MiB. The
    // cost shows up in two places at once — **232 MiB of dedicated GPU
    // memory** and **355 MiB of private commit** — and neither is the
    // program's own memory: the same window on the CPU path holds 68 MiB of
    // private memory and no GPU memory at all.
    //
    // `MemoryUsage` asks for 8–64 MiB device blocks and 4–32 MiB host blocks,
    // which is what a window this size actually needs. The cost is a few more
    // sub-allocations, which a terminal's handful of textures and buffers do
    // not notice.
    //
    // **`Manual` with an 8–16 MiB block** is the same idea with the ceiling
    // written down: the first device block is 8 MiB and the allocator may
    // grow it to 16 MiB, so the window's dedicated GPU memory stays a small
    // multiple of what the window actually draws — the 4 MiB atlas, the 2 MiB
    // front buffer and the swapchain — and is not a quarter of a gigabyte the
    // allocator reserved "for later".
    descriptor.memory_hints = wgpu::MemoryHints::Manual {
        suballocated_device_memory_block_size: 8 * 1024 * 1024..16 * 1024 * 1024,
    };
    pollster::block_on(adapter.request_device(&descriptor))
        .map_err(|e| GpuError::DeviceLost(e.to_string()))
}

// --------------------------------------------------------------------------------------
// The maintenance poll: how the window tells the device which frames are done.
// --------------------------------------------------------------------------------------

/// The cadence of the **cheap** device maintenance poll.
///
/// ## The fact this exists for
///
/// Every frame the window draws is **submitted** to the device, and the device
/// keeps the resources a submission used — the frame's instance buffers, the
/// swapchain image's tracking, the driver's own per-frame objects — until
/// **maintenance** tells it the submission is finished. `wgpu::Device::poll` is
/// that call, and a winit event loop never makes it: nothing in this program
/// submits and nothing in it polls.
///
/// ## Why the poll is rare and not per frame
///
/// `PollType::Poll` is **non-blocking** — it checks the fence and returns, it
/// does not wait — and it is still not free: a poll **every frame** measured
/// +7.3 % of the window's CPU (the first attempt at this, reverted). So the rule
/// is the one the owner set: **once per second**, which is the clock the quiet
/// window already wakes on, and **once more when a burst of frames ends**, so the
/// last frames of a burst do not sit on the device until the next second.
///
/// ## Why this is a plain struct over an injected `Instant`
///
/// The cadence is arithmetic, and the thing that can be wrong is the arithmetic:
/// a rule that fires every frame is a 7.3 % regression, and a rule that never
/// fires is the drift this file exists to stop. Neither is testable through a
/// window, so the decision is separated from the wgpu call and given the clock
/// it judges. The caller owns the answering: [`DevicePoll::due`] says *now*, and
/// [`DevicePoll::mark_polled`] says *it happened*.
#[derive(Debug, Clone)]
pub struct DevicePoll {
    /// How much a poll must be alone in. One second, which is the status strip's
    /// own clock: a quiet window wakes once a second for it, and the poll rides
    /// that wake-up instead of costing a wake-up of its own.
    interval: std::time::Duration,
    /// The instant of the last poll. `None` before the first, so the **first**
    /// frame of a window is followed by a poll and not by an interval wait.
    last_poll: Option<std::time::Instant>,
    /// Frames submitted since the last poll. This is what makes the poll
    /// **free** on a window that draws nothing: with nothing outstanding there
    /// is nothing for the device to release, and `due` answers `false`.
    outstanding: u64,
    /// How many polls the cadence has authorised — a test instrument, the same
    /// kind as `Window::icon_clears`.
    polls: u64,
}

impl DevicePoll {
    /// The interval: one second.
    pub const INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

    pub fn new() -> Self {
        Self {
            interval: Self::INTERVAL,
            last_poll: None,
            outstanding: 0,
            polls: 0,
        }
    }

    /// A cadence that answers as if it had last polled at `since`.
    pub fn since(since: std::time::Instant) -> Self {
        Self {
            interval: Self::INTERVAL,
            last_poll: Some(since),
            outstanding: 0,
            polls: 0,
        }
    }

    /// A frame was submitted. Called from the window's present door, which is
    /// the one place a frame becomes the device's.
    pub fn frame_submitted(&mut self) {
        self.outstanding = self.outstanding.saturating_add(1);
    }

    /// Whether to poll the device **now**.
    ///
    /// Two reasons, and no third:
    ///
    ///  - **the second is up** and frames are outstanding — the clock tick;
    ///  - **the burst ended**: `quiet` is the caller saying it will ask for no
    ///    further frame, with frames still outstanding. One poll for one burst.
    ///
    /// A poll **clears** the outstanding count (see [`Self::mark_polled`]), so
    /// neither reason can fire twice for the same frames: a window that draws
    /// nothing polls nothing.
    pub fn due(&self, now: std::time::Instant, quiet: bool) -> bool {
        if self.outstanding == 0 {
            return false;
        }
        if quiet {
            return true;
        }
        match self.last_poll {
            None => true,
            Some(at) => now.duration_since(at) >= self.interval,
        }
    }

    /// The poll happened.
    pub fn mark_polled(&mut self, now: std::time::Instant) {
        self.last_poll = Some(now);
        self.outstanding = 0;
        self.polls = self.polls.saturating_add(1);
    }

    /// Frames submitted and not yet accounted for by a poll.
    #[must_use]
    pub fn outstanding(&self) -> u64 {
        self.outstanding
    }

    /// Polls this cadence has authorised — a test instrument.
    #[must_use]
    pub fn polls(&self) -> u64 {
        self.polls
    }

    /// The interval, for the caller that wants to say it in a log line.
    #[must_use]
    pub fn interval(&self) -> std::time::Duration {
        self.interval
    }
}

impl Default for DevicePoll {
    fn default() -> Self {
        Self::new()
    }
}

/// The cheap maintenance poll itself: `wgpu::PollType::Poll`, which **does not
/// wait**.
///
/// The return value is the drain verdict, and it is a verdict and not an error:
/// `true` is `PollStatus::QueueEmpty` — every submission the device had is
/// finished and its resources are released — and `false` is "work was still in
/// flight, or the device refused". A caller that polled because a second is up
/// does not care which; a **test** cares, because the sentence it wants to make
/// is "the poll finished the work".
///
/// The error is swallowed on purpose: a `DeviceError` here is a device that is
/// lost, and the frame path already reports that where the person can see it —
/// a maintenance call that also had a say would be a second voice about the same
/// fault.
pub fn poll_maintenance(device: &wgpu::Device) -> bool {
    matches!(
        device.poll(wgpu::PollType::Poll),
        Ok(wgpu::PollStatus::QueueEmpty)
    )
}

/// Whether a GPU adapter can be found on this machine.
///
/// The **fallback's** question, asked **before** the window exists: a machine
/// with no adapter has to be drawn by the CPU, and the status strip has to say
/// so before the first frame — which is why this asks for the adapter and
/// **not** for a device. Without a surface (there is no window yet), so a CPU
/// adapter counts as "an adapter": the window's own choice, with the display
/// handle, is what decides GPU or CPU path.
pub fn probe_adapter(preference: PowerPreference) -> Result<(), GpuError> {
    run_backend_attempts(runtime_attempts(), |attempt| {
        let instance = instance_with_display_and_backends(None, attempt.backends);
        choose_adapter_for_backends(
            &instance,
            attempt.backends,
            None,
            preference,
            attempt.adapter_class,
        )
        .map(|_| ())
    })
    .map(|_| ())
}

/// A texture that stands in for a window surface.
///
/// `COPY_SRC` is not optional decoration: it is what lets a test read the
/// framebuffer back and assert that something was actually drawn, which is the
/// only difference between "the pipeline runs" and "the pipeline drew Hello".
/// `width.max(1)`/`height.max(1)` guard the zero-sized case that a minimised
/// window produces.
///
/// ## The format is **linear**, and that is a choice
///
/// The window's **surface** is an sRGB one, and an sRGB surface encodes the
/// linear values the shader writes as it stores them. A target that is not
/// sRGB keeps them linear, and the comparison against the CPU path's
/// framebuffer is a comparison of **linear** bytes on both sides — which is
/// the point: a conversion in between is where a "the two paths differ"
/// claim goes wrong. [`offscreen_target_in`] is the same target in another
/// format, for the claim about what the person **sees**.
pub fn offscreen_target(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    offscreen_target_in(device, width, height, wgpu::TextureFormat::Rgba8Unorm)
}

/// A texture that stands in for a window surface, in **one format**.
///
/// One definition for both: the linear target above and the **sRGB** one the
/// window's surface really is. A test that needs the sRGB one asks for it
/// here rather than writing a second copy of this descriptor.
pub fn offscreen_target_in(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("emuterra offscreen target"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    use super::{backend_attempts, run_backend_attempts, DevicePoll};
    // Only the Windows-only tests open a real adapter.
    #[cfg(windows)]
    use super::{adapter_and_device, PowerPreference};
    use std::time::{Duration, Instant};

    fn clock() -> Instant {
        Instant::now()
    }

    #[test]
    fn windows_backend_attempts_try_dx12_vulkan_gl_then_software() {
        let attempts = backend_attempts(true, None);
        assert_eq!(attempts[0].backends, wgpu::Backends::DX12);
        assert_eq!(attempts[0].adapter_class, super::AdapterClass::Hardware);
        assert_eq!(attempts[1].backends, wgpu::Backends::VULKAN);
        assert_eq!(attempts[1].adapter_class, super::AdapterClass::Hardware);
        assert_eq!(attempts[2].backends, wgpu::Backends::GL);
        assert_eq!(attempts[2].adapter_class, super::AdapterClass::Hardware);
        assert_eq!(attempts[3].backends, wgpu::Backends::DX12);
        assert_eq!(attempts[3].adapter_class, super::AdapterClass::Cpu);
        assert_eq!(attempts[4].adapter_class, super::AdapterClass::Cpu);
        assert_eq!(attempts.len(), 5);
    }

    #[test]
    fn failed_hardware_steps_try_gl_then_warp_before_the_cpu_adapter() {
        let mut tried = Vec::new();
        let (selected, attempt) = run_backend_attempts(backend_attempts(true, None), |step| {
            tried.push(step.label);
            if step.label == "DX12 software adapter (WARP)" {
                Ok(step.label)
            } else {
                Err(super::GpuError::NoAdapter(format!(
                    "{} forced to fail",
                    step.label
                )))
            }
        })
        .expect("WARP is the first successful software attempt");

        assert_eq!(selected, "DX12 software adapter (WARP)");
        assert_eq!(attempt.label, "DX12 software adapter (WARP)");
        assert_eq!(
            tried,
            [
                "DX12 hardware",
                "Vulkan hardware",
                "OpenGL hardware fallback",
                "DX12 software adapter (WARP)",
            ]
        );
    }

    #[test]
    fn an_explicit_backend_environment_value_forces_that_mask_on_each_platform() {
        let forced = backend_attempts(true, Some("gl"));
        assert_eq!(forced.len(), 1);
        assert_eq!(forced[0].backends, wgpu::Backends::GL);
        assert_eq!(forced[0].adapter_class, super::AdapterClass::Any);

        let linux = backend_attempts(false, None);
        assert_eq!(linux.len(), 1);
        assert_eq!(linux[0].backends, wgpu::Backends::all());
        assert_eq!(linux[0].adapter_class, super::AdapterClass::Any);
    }

    #[cfg(windows)]
    #[test]
    fn normal_windows_gpu_selection_does_not_load_a_vendor_gl_icd() {
        if std::env::var_os("WGPU_BACKEND").is_some() {
            eprintln!("skipping default-backend DLL check because WGPU_BACKEND is set");
            return;
        }
        let (_instance, adapter, _device, _queue) =
            adapter_and_device(PowerPreference::HighPerformance)
                .expect("the normal Windows GPU backend should create a usable device");
        eprintln!(
            "selected test adapter backend: {:?}",
            adapter.get_info().backend
        );
        if adapter.get_info().backend == wgpu::Backend::Gl {
            eprintln!("OpenGL fallback selected; vendor ICD loading is expected");
            return;
        }

        let opengl32_loaded = windows_module_is_loaded("opengl32.dll");
        eprintln!("Microsoft OpenGL stub loaded: {opengl32_loaded}");
        let mut forbidden = vec!["atio6axx.dll".to_owned()];
        forbidden.extend((0..100).map(|version| format!("ig{version}icd64.dll")));
        if adapter.get_info().backend != wgpu::Backend::Vulkan {
            forbidden.push("nvoglv64.dll".to_owned());
        } else {
            // The Khronos Vulkan loader uses nvoglv64.dll as NVIDIA's implicit
            // VK_LAYER_NV_optimus layer. Its presence on a Vulkan adapter does
            // not mean wgpu's OpenGL backend was initialized.
            eprintln!("nvoglv64.dll is permitted here as the Vulkan Optimus layer");
        }
        let loaded: Vec<_> = forbidden
            .into_iter()
            .filter(|name| windows_module_is_loaded(name))
            .collect();
        assert!(
            loaded.is_empty(),
            "the DX12/Vulkan hardware path loaded vendor OpenGL ICDs: {loaded:?}"
        );
    }

    #[cfg(windows)]
    fn windows_module_is_loaded(name: &str) -> bool {
        use std::ffi::c_void;

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
        }

        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a live, null-terminated UTF-16 string for the call;
        // GetModuleHandleW only checks the current process's loaded-module table.
        unsafe { !GetModuleHandleW(wide.as_ptr()).is_null() }
    }

    #[test]
    fn a_window_that_drew_nothing_is_never_polled() {
        // The free case, and the one that keeps the idle-CPU row idle: a quiet
        // window with nothing outstanding is not a window with work to release.
        let poll = DevicePoll::new();
        let now = clock();
        for step in 0..600 {
            assert!(!poll.due(now + Duration::from_millis(step * 10), step % 2 == 0));
        }
        assert_eq!(poll.polls(), 0);
    }

    #[test]
    fn the_poll_is_once_a_second_and_not_once_a_frame() {
        // 7.3 % of the window's CPU was the price of the per-frame poll. Sixty
        // frames inside one second are answered by **one** poll, and the next is
        // a second later.
        let start = clock();
        let mut poll = DevicePoll::since(start);
        let mut authorised = 0;
        for frame in 0..120 {
            poll.frame_submitted();
            // One frame period apart at 60 fps, so 120 frames span two seconds.
            let now = start + Duration::from_millis(frame * 1000 / 60);
            if poll.due(now, false) {
                poll.mark_polled(now);
                authorised += 1;
            }
        }
        assert!(
            (1..=2).contains(&authorised),
            "120 frames over two seconds authorised {authorised} polls, not one or two"
        );
        // The frames after the last poll are still owed — and they are exactly
        // what the `quiet` rule releases at the end of the burst. Frames 0..=60
        // are released by the poll at the second; 61..119 are not.
        assert_eq!(poll.outstanding(), 59, "the poll released the wrong frames");
    }

    #[test]
    fn the_first_frame_is_followed_by_a_poll_and_not_by_an_interval() {
        // `None` for the last poll is "never polled": waiting a second from here
        // would hold the first frames' resources for no reason.
        let start = clock();
        let mut poll = DevicePoll::new();
        poll.frame_submitted();
        assert!(poll.due(start, false));
        poll.mark_polled(start);
        // A poll that released nothing is not owed another one: the second rule
        // only counts frames that came after it.
        assert!(!poll.due(start + Duration::from_secs(5), false));
        poll.frame_submitted();
        assert!(!poll.due(start + Duration::from_millis(900), false));
        assert!(poll.due(start + Duration::from_secs(1), false));
    }

    #[test]
    fn a_burst_that_ends_is_polled_once_more() {
        // The frames after the last poll are the ones the interval rule would
        // leave on the device for up to a second. The caller says "no more
        // frames", and the answer is one poll.
        let start = clock();
        let mut poll = DevicePoll::since(start);
        poll.mark_polled(start);
        for _ in 0..9 {
            poll.frame_submitted();
        }
        let ten_ms_later = start + Duration::from_millis(10);
        assert!(!poll.due(ten_ms_later, false), "the interval is not up");
        assert!(poll.due(ten_ms_later, true), "the burst ended");
        poll.mark_polled(ten_ms_later);
        assert!(
            !poll.due(ten_ms_later + Duration::from_millis(1), true),
            "the same burst was polled twice"
        );
        assert_eq!(poll.polls(), 2);
    }
}
