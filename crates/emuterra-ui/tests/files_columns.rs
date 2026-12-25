//! The Files page's pane columns fit their content (facts are never
//! cut): at the two checked window sizes, no Size, Modified or Type
//! value or heading is wider than its column, and Name takes the rest.

use emuterra_session::Settings;
use emuterra_ui::chrome::{self, ChromeConfig};
use emuterra_ui::file_pane::{Entry, EntryKind};
use emuterra_ui::transfer_queue::{FilesSettings, FilesTab};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn a_tab() -> FilesTab {
    let settings = FilesSettings::from_settings(&Settings::default());
    let mut tab = FilesTab::from_settings(&settings);
    tab.remote_available = true;
    let entries = || {
        vec![
            Entry::file("backup-web-1.tar.gz").with_size(999 * 1024 * 1024 + 900_000),
            Entry::file("deploy.sh").with_size(1_240),
        ]
    };
    tab.local.set_entries(entries());
    tab.remote.set_entries(entries());
    tab
}

#[test]
fn size_modified_and_type_fit_their_content_and_name_takes_the_rest() {
    let _ = EntryKind::File;
    for lang in ["en", "sr-Latn"] {
        let _ = lang;
        for size in [(1200u32, 800u32), (1169, 635)] {
            let cfg = ChromeConfig::from_settings(&Settings::default());
            let l = chrome::layout(size, &cfg);
            let font = a_font();
            let m = chrome::Measurer::new(&font, cfg.font_px);
            let mut tab = a_tab();
            // A row with the widest date the page writes.
            let page0 = tab.page(
                std::time::Duration::from_secs(0),
                emuterra_ui::clock::offset_at(0),
            );
            let mut page = page0.clone();
            // Widths that an old, squeezed frame wrote down are not the width.
            page.local_widths = vec![0, 40, 50, 40];
            page.remote_widths = vec![0, 40, 50, 40];
            for rows in [&mut page.local, &mut page.remote] {
                for row in rows.iter_mut() {
                    row.modified = "2026-12-17 14:02".to_string();
                }
                rows[0].size = "999.9 MiB".to_string();
            }
            tab.region = emuterra_ui::transfer_queue::FilesRegion::Local;
            let layout = chrome::files_page_layout(l.terminal, &cfg, &m, &page);
            for (rows, cols, view, side) in [
                (
                    &page.local,
                    &page.local_cols,
                    &layout.local_columns,
                    "local",
                ),
                (
                    &page.remote,
                    &page.remote_cols,
                    &layout.remote_columns,
                    "remote",
                ),
            ] {
                let wanted = chrome::files_page_columns(rows, cols);
                for (index, column) in wanted.iter().enumerate().skip(1) {
                    let band = view.columns[index];
                    let pad = 4.0 * cfg.scale; // the cell's own inset
                    let widest = column
                        .cells
                        .iter()
                        .map(|cell| m.width(cell))
                        .fold(m.width(&column.header), f32::max);
                    assert!(
                        band.w + 0.5 >= widest + pad,
                        "{side} column {index} ({}) is {:.1} wide for {:.1} of content at {size:?}",
                        column.header,
                        band.w,
                        widest
                    );
                }
                assert!(view.columns[0].w > 0.0, "name keeps room at {size:?}");
            }
        }
    }
}
