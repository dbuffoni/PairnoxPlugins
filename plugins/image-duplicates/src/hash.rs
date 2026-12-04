//! The picture comparison: a perceptual "difference hash" (dhash) of a 9x8
//! grey thumbnail. Pictures that are resized or re-encoded copies of each
//! other have hashes that differ in a few of the 64 bits.
//!
//! This lives in the plugin, not in the app: the app only hands over bytes.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, Limits};

/// Files bigger than this are not read (the plugin has 128 MiB of memory).
pub const FILE_LIMIT: u64 = 32 * 1024 * 1024;

/// What is known about a decoded picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub hash: u64,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

/// The difference hash: one bit for each pair of neighbouring pixels of a 9x8
/// grey version, set when the left one is brighter.
pub fn dhash(image: &DynamicImage) -> u64 {
    let small = image.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut hash = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            hash <<= 1;
            if small.get_pixel(x, y).0[0] > small.get_pixel(x + 1, y).0[0] {
                hash |= 1;
            }
        }
    }
    hash
}

/// Hashes `data`; `None` when it is not a picture this plugin can read, or a
/// flat one (all flat pictures would look alike).
pub fn describe(data: &[u8]) -> Option<Info> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let hash = dhash(&image);
    (hash != 0).then(|| Info {
        hash,
        width: image.width(),
        height: image.height(),
        bytes: data.len() as u64,
    })
}

/// How many of the 64 bits differ.
pub fn distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// How alike two hashes are, in percent.
pub fn likeness(a: u64, b: u64) -> u32 {
    ((f64::from(64 - distance(a, b)) / 64.0) * 100.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{encode, scene};
    use image::ImageFormat;

    #[test]
    fn resized_and_reencoded_copies_are_close_and_other_scenes_are_far() {
        let big = scene(400, 300, 0.3, 0.3);
        let small = big.resize_exact(100, 75, FilterType::Lanczos3);
        let other = scene(400, 300, 0.8, 0.7);
        let original = describe(&encode(&big, ImageFormat::Png)).unwrap();
        let jpeg = describe(&encode(&big, ImageFormat::Jpeg)).unwrap();
        let thumb = describe(&encode(&small, ImageFormat::Png)).unwrap();
        let different = describe(&encode(&other, ImageFormat::Png)).unwrap();
        assert_eq!((thumb.width, thumb.height), (100, 75));
        assert!(distance(original.hash, jpeg.hash) <= 6);
        assert!(distance(original.hash, thumb.hash) <= 6);
        assert!(distance(original.hash, different.hash) > 6);
    }

    #[test]
    fn flat_pictures_and_other_files_have_no_hash() {
        let flat = DynamicImage::ImageRgb8(image::ImageBuffer::from_pixel(
            20,
            20,
            image::Rgb([9, 9, 9]),
        ));
        assert!(describe(&encode(&flat, ImageFormat::Png)).is_none());
        assert!(describe(b"not a picture").is_none());
    }

    #[test]
    fn likeness_is_a_percentage() {
        assert_eq!(likeness(0, 0), 100);
        assert_eq!(likeness(0, u64::MAX), 0);
    }
}
