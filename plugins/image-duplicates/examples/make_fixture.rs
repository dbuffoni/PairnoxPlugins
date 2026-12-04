//! Writes the sample folder `pnxr test` uses for this plugin:
//! `cargo run -p image-duplicates --example make_fixture -- DIR`.
//! A picture, a smaller copy of it, a different picture and a text file.

use image::imageops::FilterType;
use image::{DynamicImage, ImageBuffer, Rgb};

fn scene(width: u32, height: u32, cx: f32, cy: f32) -> DynamicImage {
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(width, height, |x, y| {
        let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
        let blob = (-(((u - cx).powi(2) + (v - cy).powi(2)) * 40.0)).exp();
        let value = (u * 120.0 + v * 60.0 + blob * 120.0).min(255.0) as u8;
        Rgb([value, value / 2, 255 - value])
    }))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("usage: make_fixture DIR")?);
    std::fs::create_dir_all(&dir)?;
    let big = scene(400, 300, 0.3, 0.3);
    big.save(dir.join("holiday.png"))?;
    big.resize_exact(100, 75, FilterType::Lanczos3)
        .save(dir.join("holiday-small.png"))?;
    scene(400, 300, 0.8, 0.7).save(dir.join("other.png"))?;
    std::fs::write(dir.join("notes.txt"), "not a picture\n")?;
    Ok(())
}
