//! An image attached to a prompt.

use super::failure;
use crate::rpc::AgentError;

const IMAGE_LIMIT: usize = 20 * 1024 * 1024;

/// PNG, JPEG, GIF or WebP as Claude takes them; other formats would need a conversion the worker cannot make.
pub(super) fn read(path: &str) -> Result<(Vec<u8>, &'static str), AgentError> {
    let data = std::fs::read(path).map_err(|error| failure(format!("Cannot read the image: {error}")))?;
    if data.len() > IMAGE_LIMIT {
        return Err(failure("Image is larger than 20 MB. Use a smaller image."));
    }
    let media = match data.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return Err(failure("This file is not a supported image.")),
    };
    Ok((data, media))
}
