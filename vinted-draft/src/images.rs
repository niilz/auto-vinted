use crate::geometry::{Detection, Plan, measurement};
use image::{
    DynamicImage, ImageDecoder, ImageError, ImageReader, codecs::jpeg::JpegEncoder,
    codecs::png::PngEncoder, imageops::FilterType,
};
use std::{error::Error, fs::File, io::Write, path::Path};

const MIN_UPLOAD_EDGE_PX: u32 = 280;
const MAX_UPLOAD_EDGE_PX: u32 = 1568;
const UPLOAD_JPEG_QUALITY: u8 = 88;

pub(crate) struct PreparedUpload {
    pub oriented: DynamicImage,
    pub original_size: [u32; 2],
    pub jpeg_bytes: Vec<u8>,
}

/// Decode a local photo and apply its EXIF orientation once so analysis,
/// cropping, and GUI probes always operate on the exact same upright pixel grid.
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

/// Prepare an EXIF-oriented, proportionally downscaled, metadata-free JPEG for
/// vision uploads while returning the full-resolution oriented frame and size.
pub(crate) fn prepare_upload_jpeg(
    path: &Path,
) -> Result<PreparedUpload, Box<dyn Error + Send + Sync>> {
    let oriented = load_oriented(path)?;
    let original_size = [oriented.width(), oriented.height()];
    let resized;
    let upload = if original_size[0] > MAX_UPLOAD_EDGE_PX || original_size[1] > MAX_UPLOAD_EDGE_PX {
        resized = oriented.resize(
            MAX_UPLOAD_EDGE_PX,
            MAX_UPLOAD_EDGE_PX,
            FilterType::CatmullRom,
        );
        &resized
    } else {
        &oriented
    };
    if [upload.width(), upload.height()]
        .iter()
        .any(|d| !(MIN_UPLOAD_EDGE_PX..=MAX_UPLOAD_EDGE_PX).contains(d))
    {
        return Err(
            "Bild nach Skalierung zu klein oder zu schmal (mindestens 280 px je Seite)".into(),
        );
    }
    // Encoding through a fresh JpegEncoder drops EXIF, XMP, and comment segments automatically.
    let mut jpeg_bytes = Vec::new();
    upload.write_with_encoder(JpegEncoder::new_with_quality(
        &mut jpeg_bytes,
        UPLOAD_JPEG_QUALITY,
    ))?;
    Ok(PreparedUpload {
        oriented,
        original_size,
        jpeg_bytes,
    })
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
