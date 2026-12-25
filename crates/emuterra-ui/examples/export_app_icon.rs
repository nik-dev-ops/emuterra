//! Export the shared SVG app mark as a multi-resolution Windows icon.
//!
//! Run with `cargo run -p emuterra-ui --example export_app_icon -- assets/icons`.

use std::path::PathBuf;

const APP_SVG: &[u8] = include_bytes!("../../../assets/icons/app.svg");
const SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("assets/icons"));
    std::fs::create_dir_all(&output)?;
    let tree = resvg::usvg::Tree::from_data(APP_SVG, &resvg::usvg::Options::default())?;
    let pngs = SIZES
        .iter()
        .map(|&size| render_png(&tree, size))
        .collect::<Result<Vec<_>, _>>()?;
    std::fs::write(output.join("app.png"), pngs.last().expect("256 px output"))?;
    let mut icon = Vec::new();
    icon.extend_from_slice(&0u16.to_le_bytes());
    icon.extend_from_slice(&1u16.to_le_bytes());
    icon.extend_from_slice(&(pngs.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * pngs.len();
    for (&size, png) in SIZES.iter().zip(&pngs) {
        icon.push(if size == 256 { 0 } else { size as u8 });
        icon.push(if size == 256 { 0 } else { size as u8 });
        icon.push(0);
        icon.push(0);
        icon.extend_from_slice(&1u16.to_le_bytes());
        icon.extend_from_slice(&32u16.to_le_bytes());
        icon.extend_from_slice(&(png.len() as u32).to_le_bytes());
        icon.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += png.len();
    }
    for png in pngs {
        icon.extend_from_slice(&png);
    }
    let path = output.join("app.ico");
    std::fs::write(&path, icon)?;
    println!(
        "wrote {} and app.png from assets/icons/app.svg",
        path.display()
    );
    Ok(())
}

fn render_png(tree: &resvg::usvg::Tree, size: u32) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).ok_or("invalid icon dimensions")?;
    let scale = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap.encode_png()?)
}
