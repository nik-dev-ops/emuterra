//! The adapter choice: `WGPU_BACKEND` is honoured, and a non-CPU adapter
//! beats a CPU one. `WGPU_BACKEND=gl cargo test -p emuterra-termgpu` runs the
//! whole suite on the OpenGL adapter (this VM's SVGA3D).

use emuterra_termgpu::device::{adapter_and_device, adapter_label, PowerPreference};

#[test]
fn the_adapter_follows_wgpu_backend_and_names_itself() {
    let (_i, adapter, _d, _q) = adapter_and_device(PowerPreference::HighPerformance)
        .expect("an adapter (llvmpipe is enough)");
    let label = adapter_label(&adapter);
    eprintln!("adapter: {label}");
    let want = match std::env::var("WGPU_BACKEND").ok().as_deref() {
        Some("gl") => Some(wgpu::Backend::Gl),
        Some("vulkan") | Some("vk") => Some(wgpu::Backend::Vulkan),
        _ => None,
    };
    if let Some(want) = want {
        assert_eq!(adapter.get_info().backend, want, "{label}");
    }
    assert!(label.ends_with(')') && !label.contains(';'), "{label}");
}
