use crate::geometry::{Detection, Plan, measurement};
use image::{DynamicImage, ImageDecoder, ImageError, ImageReader, codecs::png::PngEncoder};
use std::{error::Error, fs::File, io::Write, path::Path};

/// Decode a local photo and apply its EXIF orientation once so analysis and
/// cropping always operate on the exact same upright pixel grid.
pub(crate) fn load_oriented(path: &Path) -> Result<DynamicImage, ImageError> {
    // Guess the format from file content rather than extension, matching previous behavior.
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Replay a detection on a single local photograph without calling a provider.
pub fn replay_crop(
    source: &Path,
    output: &Path,
    detection: Detection,
) -> Result<Plan, Box<dyn Error>> {
    let image = load_oriented(source)?;
    let (w, h) = (image.width(), image.height());
    let plan = measurement((w, h), detection)?;
    let cropped = image.crop_imm(0, plan.crop_top, w, h - plan.crop_top);

    // Encode into memory before creating the output file so an encoding error
    // never leaves a partial file behind, and fresh encoding strips source EXIF metadata.
    let mut png = Vec::new();
    cropped.write_with_encoder(PngEncoder::new(&mut png))?;
    File::create_new(output)?.write_all(&png)?;
    Ok(plan)
}
