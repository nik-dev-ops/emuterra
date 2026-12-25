// GPU adapter/device tests; ci/test.sh runs this target serially.
//
// adapter_and_device is the test-only device acquisition boundary.
#[path = "../adapter_choice.rs"]
mod adapter_choice;
#[path = "../attributes.rs"]
mod attributes;
#[path = "../chrome.rs"]
mod chrome;
#[path = "../chrome_alpha.rs"]
mod chrome_alpha;
#[path = "../damage.rs"]
mod damage;
#[path = "../decscnm.rs"]
mod decscnm;
#[path = "../device_leak.rs"]
mod device_leak;
#[path = "../device_poll.rs"]
mod device_poll;
#[path = "../first_draw.rs"]
mod first_draw;
#[path = "../front_buffer.rs"]
mod front_buffer;
#[path = "../glyph_shape.rs"]
mod glyph_shape;
#[path = "../highlight.rs"]
mod highlight;
#[path = "../icon_colour.rs"]
mod icon_colour;
#[path = "../images.rs"]
mod images;
#[path = "./lane.rs"]
mod lane;
#[path = "../palette.rs"]
mod palette;
#[path = "../rounded.rs"]
mod rounded;
#[path = "../row_damage.rs"]
mod row_damage;
#[path = "../software.rs"]
mod software;
#[path = "../subpixel.rs"]
mod subpixel;
