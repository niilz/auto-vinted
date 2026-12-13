use crate::analysis::Analysis;
use crate::geometry::{Detection, Plan, measurement};
use image::{
    DynamicImage, ImageDecoder, ImageError, ImageReader, codecs::jpeg::JpegEncoder,
    codecs::png::PngEncoder, imageops::FilterType,
};
use std::{error::Error, fs::File, io::Write, path::Path};

const MIN_UPLOAD_EDGE_PX: u32 = 280;
const MAX_UPLOAD_EDGE_PX: u32 = 1568;
const UPLOAD_JPEG_QUALITY: u8 = 88;
const LISTING_CROP_JPEG_QUALITY: u8 = 90;

pub(crate) struct PreparedUpload {
    pub oriented: DynamicImage,
    pub original_size: [u32; 2],
    pub jpeg_bytes: Vec<u8>,
}

/// Decode a local photo and apply its EXIF orientation once so analysis,
/// cropping, and GUI probes always operate on the exact same upright pixel grid.
pub(crate) fn load_oriented(path: &Path) -> Result<DynamicImage, ImageError> {
    use std::io::{BufReader, Error as IoError, ErrorKind, Read};
    const MAX_BYTES: u64 = 25 * 1024 * 1024;
    let invalid = || {
        IoError::new(
            ErrorKind::InvalidData,
            "Ungültiges Foto oder Größenlimit überschritten",
        )
    };
    if !path.symlink_metadata()?.is_file() {
        return Err(invalid().into());
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() || file.metadata()?.len() > MAX_BYTES {
        return Err(invalid().into());
    }
    // Limit both compressed bytes and decoded pixels before allocating the full frame.
    let mut bytes = Vec::new();
    BufReader::new(file)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid().into());
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > 50_000_000
        || decoder.total_bytes() > 256 * 1024 * 1024
    {
        return Err(invalid().into());
    }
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

/// The browser and the agent must never receive original file bytes, even for labels.
pub fn listing_jpeg(path: &Path) -> Result<Vec<u8>, ImageError> {
    let image = load_oriented(path)?;
    let mut bytes = Vec::new();
    image.write_with_encoder(JpegEncoder::new_with_quality(
        &mut bytes,
        LISTING_CROP_JPEG_QUALITY,
    ))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(std::io::Error::other("Upload-JPEG größer als 8 MiB").into());
    }
    Ok(bytes)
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

/// Remove the folding ruler strip from an overview photo using the `[l, t, r, b]`
/// boxes in `Analysis`, returning `[x, y, width, height]` of the retained region.
///
/// Cuts halfway through the clear gap between ruler and garment (whether the ruler
/// sits above, below, left, or right of the garment) and refuses to cut if the
/// boxes overlap or exceed image bounds.
pub fn crop_from_analysis(
    source: &Path,
    analysis: &Analysis,
    output: &Path,
) -> Result<[u32; 4], Box<dyn Error + Send + Sync>> {
    let ruler = analysis
        .ruler_box
        .ok_or("Kein Zollstock-Bereich (ruler_box) in der Analyse vorhanden")?;
    let garment = analysis
        .garment_box
        .ok_or("Kein Kleidungsstück-Bereich (garment_box) in der Analyse vorhanden")?;

    let image = load_oriented(source)?;
    let (w, h) = (image.width(), image.height());
    for [l, t, r, b] in [ruler, garment] {
        if l >= r || t >= b || r > w || b > h {
            return Err("Analyse-Box liegt außerhalb der Bildgröße oder ist leer".into());
        }
    }

    let [rl, rt, rr, rb] = ruler;
    let [gl, gt, gr, gb] = garment;
    let [cx, cy, cw, ch] = if rb <= gt {
        let mid_y = u32::midpoint(rb, gt);
        [0, mid_y, w, h - mid_y]
    } else if gb <= rt {
        let mid_y = u32::midpoint(gb, rt);
        [0, 0, w, mid_y]
    } else if rr <= gl {
        let mid_x = u32::midpoint(rr, gl);
        [mid_x, 0, w - mid_x, h]
    } else if gr <= rl {
        let mid_x = u32::midpoint(gr, rl);
        [0, 0, mid_x, h]
    } else {
        return Err(
            "Zollstock- und Kleidungsstück-Box überlappen sich; Zuschnitt abgebrochen".into(),
        );
    };

    let cropped = image.crop_imm(cx, cy, cw, ch);
    let mut jpeg = Vec::new();
    cropped.write_with_encoder(JpegEncoder::new_with_quality(
        &mut jpeg,
        LISTING_CROP_JPEG_QUALITY,
    ))?;
    File::create_new(output)?.write_all(&jpeg)?;
    Ok([cx, cy, cw, ch])
}
