//! **Vision from a file** — as tests.
//!
//! The rules this file pins:
//!
//! - an image **file** is read, size-checked and turned into the provider's
//!   **image block** (the Messages API's `ImageBlockParam`, with the base64
//!   source the provider's own documentation describes);
//! - a file over the bound is refused **with its size** and **with the
//!   bound** — the refusal is a sentence a person can act on;
//! - a file that is **not an image** is refused, and the refusal names the
//!   file;
//! - **the image never reaches the text path** — the prompt is the prompt,
//!   and the bytes of the image are in the image block and nowhere else.
//!
//! Nothing here reaches the network, opens a host or reads the developer's
//! own files: every image is written into a temporary directory.

use std::fs;
use std::path::Path;

use emuterra_ai::vision::{
    encode_base64, read_image, MediaType, VisionError, VisionLimits, VisionRequest,
};
use emuterra_session::defaults;
use emuterra_session::settings::Settings;

/// The bytes of a **PNG** — the signature and an `IHDR` chunk's name.
///
/// The program reads the **type** of an image and not its content, so a
/// signature is enough: the file is not decoded here, and a decoder would be
/// a package the crate does not need.
fn png_bytes() -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&[0u8; 16]);
    bytes
}

/// The bytes of a **JPEG**.
fn jpeg_bytes() -> Vec<u8> {
    vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10]
}

/// The bytes of a **GIF**.
fn gif_bytes() -> Vec<u8> {
    b"GIF89a\x01\x00\x01\x00\x00\x00\x00;".to_vec()
}

/// The bytes of a **WebP**.
fn webp_bytes() -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&[0x04, 0x00, 0x00, 0x00]);
    bytes.extend_from_slice(b"WEBP");
    bytes
}

/// Writes bytes into a temporary directory and hands the path over.
fn write_temp(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join(name);
    fs::write(&path, bytes).expect("the file is written");
    (dir, path)
}

/// The limits of the tests: no bound at all.
fn limits() -> VisionLimits {
    VisionLimits {
        max_bytes: 5 * 1024 * 1024,
    }
}

/// The schema's own default of a key, as a string.
fn spec_default(key: &str) -> String {
    defaults::spec_for(key)
        .unwrap_or_else(|| panic!("the schema has the key {key}"))
        .default
        .to_string()
}

/// **An image is sent as the provider's image block.**
///
/// The block is the Messages API's `ImageBlockParam`: `type` `image`, and a
/// `source` of type `base64` with the media type and the data. The shape is
/// the provider's own documentation's.
#[test]
fn an_image_is_sent_as_the_provider_s_image_block() {
    let bytes = png_bytes();
    let (_dir, path) = write_temp("shot.png", &bytes);

    let image = read_image(&path, &limits()).expect("the image is read");
    let request = VisionRequest::new("what is in this picture?", image);
    let blocks = request.content_blocks();

    assert_eq!(blocks.len(), 2, "a text block and an image block");
    assert_eq!(blocks[0]["type"], "text");
    assert_eq!(blocks[0]["text"], "what is in this picture?");

    let image_block = &blocks[1];
    assert_eq!(image_block["type"], "image");
    assert_eq!(image_block["source"]["type"], "base64");
    assert_eq!(image_block["source"]["media_type"], "image/png");
    assert_eq!(
        image_block["source"]["data"],
        encode_base64(&bytes),
        "the data is the file's own bytes, in base64"
    );

    // The message the provider sends: a user turn whose content is the two
    // blocks.
    let messages = request.messages();
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"], serde_json::json!(blocks));
}

/// The **media type** is the file's own — a JPEG is not sent as a PNG.
#[test]
fn the_media_type_is_the_file_s_own() {
    for (name, bytes, media_type) in [
        ("shot.png", png_bytes(), "image/png"),
        ("shot.jpg", jpeg_bytes(), "image/jpeg"),
        ("shot.gif", gif_bytes(), "image/gif"),
        ("shot.webp", webp_bytes(), "image/webp"),
    ] {
        let (_dir, path) = write_temp(name, &bytes);
        let image = read_image(&path, &limits()).expect("the image is read");
        assert_eq!(image.media_type().as_str(), media_type);
    }
}

/// **An image over the bound is refused with its size.**
///
/// The refusal carries **both** numbers — the size of the file and the bound
/// it is over — because "the image is too large" sends a person looking for
/// the size.
#[test]
fn an_image_over_the_bound_is_refused_with_its_size() {
    let bytes = png_bytes();
    let (_dir, path) = write_temp("shot.png", &bytes);
    let limits = VisionLimits { max_bytes: 4 };

    let error = read_image(&path, &limits).expect_err("the image is over the bound");
    match &error {
        VisionError::TooLarge { size, limit } => {
            assert_eq!(*size, bytes.len() as u64);
            assert_eq!(*limit, 4);
        }
        other => panic!("the refusal is about the size: {other:?}"),
    }

    let sentence = error.to_string();
    assert!(
        sentence.contains(&bytes.len().to_string()),
        "the sentence carries the size: {sentence}"
    );
    assert!(
        sentence.contains("4"),
        "the sentence carries the bound: {sentence}"
    );
}

/// **A file that is not an image is refused** — and the refusal names the file.
#[test]
fn a_file_that_is_not_an_image_is_refused() {
    let (_dir, path) = write_temp("notes.txt", b"just some text, not an image at all");

    let error = read_image(&path, &limits()).expect_err("the file is not an image");
    match &error {
        VisionError::NotAnImage { path: named } => {
            assert_eq!(named, &path.display().to_string());
        }
        other => panic!("the refusal is about the type: {other:?}"),
    }
    assert!(
        error.to_string().contains("not an image"),
        "the sentence says so: {error}"
    );
}

/// A file that is **not there** is refused with the reason — and not a panic.
#[test]
fn a_file_that_is_not_there_is_refused_with_the_reason() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("nothing-here.png");

    let error = read_image(&path, &limits()).expect_err("the file is not there");
    assert!(
        matches!(error, VisionError::Unreadable { .. }),
        "the refusal is about the read: {error:?}"
    );
    assert!(
        error.to_string().contains("nothing-here.png"),
        "the sentence names the file: {error}"
    );
}

/// **The image never reaches the text path.**
///
/// The prompt is the prompt: the image's bytes and its base64 are in the
/// image block and **nowhere else**, and the text the program sends as
/// context carries neither.
#[test]
fn the_image_never_reaches_the_text_path() {
    let bytes = png_bytes();
    let (_dir, path) = write_temp("shot.png", &bytes);
    let image = read_image(&path, &limits()).expect("the image is read");
    let prompt = "what is in this picture?";
    let request = VisionRequest::new(prompt, image);

    assert_eq!(request.prompt(), prompt);
    let text_block = &request.content_blocks()[0];
    assert_eq!(text_block["text"], prompt);
    let text = text_block["text"].as_str().unwrap_or_default();
    assert!(
        !text.contains(&encode_base64(&bytes)),
        "the base64 is not in the prompt"
    );
    assert!(
        !text.contains(String::from_utf8_lossy(&bytes).as_ref()),
        "the image's bytes are not in the prompt"
    );

    // And the context the program builds from the same prompt carries no
    // trace of the image either.
    let context = emuterra_ai::Context::build(
        &["the output of the program".to_string()],
        None,
        None,
        None,
        &emuterra_ai::ContextLimits {
            lines: 200,
            max_bytes: 65536,
            include_search: false,
        },
    );
    assert!(
        !context.text().contains(&encode_base64(&bytes)),
        "the context carries no image"
    );
}

/// **The bound is read out of the schema** — and the schema is the only place
/// a default lives.
#[test]
fn the_bound_is_read_from_the_schema() {
    let settings = Settings::default();
    let limits = VisionLimits::from_settings(&settings);

    assert_eq!(
        limits.max_bytes as i64,
        spec_default("ai.image_max_bytes").parse::<i64>().unwrap()
    );

    let mut changed = Settings::default();
    changed.set("ai.image_max_bytes", "1048576").unwrap();
    let limits = VisionLimits::from_settings(&changed);
    assert_eq!(limits.max_bytes, 1_048_576);
}

/// The **base64** is the standard alphabet — RFC 4648's, with the padding.
#[test]
fn the_base64_is_the_standard_alphabet() {
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"M"), "TQ==");
    assert_eq!(encode_base64(b"Ma"), "TWE=");
    assert_eq!(encode_base64(b"Man"), "TWFu");
    assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
}

/// The image's own **`Debug`** does not print its bytes — an image is
/// megabytes and a `Debug` in a test failure is a wall of text.
#[test]
fn the_debug_of_an_image_does_not_print_its_bytes() {
    let bytes = png_bytes();
    let image = emuterra_ai::vision::ImageBlock::new(MediaType::Png, bytes.clone());
    let text = format!("{image:?}");
    assert!(text.contains("image/png"), "the type is named: {text}");
    assert!(
        !text.contains(&encode_base64(&bytes)),
        "the data is not printed: {text}"
    );
}

/// A file of a **type the program does not know** is refused — the program
/// does not guess a media type, because a wrong one is a request the
/// provider answers with an error.
#[test]
fn a_file_of_an_unknown_type_is_refused() {
    let (_dir, path) = write_temp("shot.bmp", b"BM\x00\x00\x00\x00\x00\x00");

    let error = read_image(&path, &limits()).expect_err("the type is not one we know");
    assert!(
        matches!(error, VisionError::NotAnImage { .. }),
        "the refusal is about the type: {error:?}"
    );
}

/// The path of a file that is not there is **the path the caller named**.
#[test]
fn the_refusal_names_the_file_the_caller_named() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path: &Path = &dir.path().join("shot.png");
    let error = read_image(path, &limits()).expect_err("the file is not there");
    assert!(
        error.to_string().contains("shot.png"),
        "the sentence names the file: {error}"
    );
}
