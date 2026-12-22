use crate::analysis::Analysis;
use image::{
    DynamicImage, ImageDecoder, ImageError, ImageReader, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};
use std::{error::Error, fs::File, io::Write, path::Path};

const MIN_UPLOAD_EDGE_PX: u32 = 280;
const MAX_UPLOAD_EDGE_PX: u32 = 1568;
const UPLOAD_JPEG_QUALITY: u8 = 88;
const LISTING_CROP_JPEG_QUALITY: u8 = 90;

/// Category, colour, condition and packaging all use the same garment image.
/// Keep only its encoded asset alive across questions, not the full-resolution frame.
#[derive(Clone)]
pub struct JevPhoto<'a> {
    pub(crate) client: &'a typesafe::blocking::Client,
    image: std::sync::Arc<typesafe::Image>,
    pub(crate) source: std::path::PathBuf,
    pub(crate) original_size: [u32; 2],
}
impl<'a> JevPhoto<'a> {
    pub fn new(
        client: &'a typesafe::blocking::Client,
        photo: &Path,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let prepared = prepare_upload_jpeg(photo)?;
        Ok(Self {
            client,
            source: photo.to_owned(),
            original_size: prepared.original_size,
            image: typesafe::Image::from_bytes(prepared.jpeg_bytes)?.into(),
        })
    }
    // The SDK takes ownership of an asset per request.
    pub(crate) fn asset(&self) -> typesafe::Image {
        self.image.as_ref().clone()
    }
}

pub(crate) struct PreparedUpload {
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
/// vision uploads. Retain the original dimensions, not the decoded frame.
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
    let _timer = crate::usage::ImageTimer::start("crop");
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

const LABEL_CROP_PADDING_RATIO: f64 = 0.12;

/// Crop a detected label from the upright full-resolution photo with slight
/// padding, ensuring the crop stays within Jev's `[280, 1568]` upload bounds.
pub fn crop_label_jpeg(
    photo_path: &Path,
    box_px: [u32; 4],
) -> Result<Vec<u8>, Box<dyn Error + Send + Sync>> {
    let image = load_oriented(photo_path)?;
    let (w, h) = (image.width(), image.height());
    let [x0, y0, x1, y1] = box_px;
    if x0 >= x1 || y0 >= y1 || x1 > w || y1 > h {
        return Err("Erkannte Etikett-Box liegt außerhalb der Bildgröße oder ist leer".into());
    }

    let pad_x = ((f64::from(x1 - x0) * LABEL_CROP_PADDING_RATIO).round() as u32).max(8);
    let pad_y = ((f64::from(y1 - y0) * LABEL_CROP_PADDING_RATIO).round() as u32).max(8);
    let (cl, cr) = expand_span(x0.saturating_sub(pad_x), (x1 + pad_x).min(w), w);
    let (ct, cb) = expand_span(y0.saturating_sub(pad_y), (y1 + pad_y).min(h), h);
    encode_crop_jpeg(&image.crop_imm(cl, ct, cr - cl, cb - ct))
}

fn expand_span(start: u32, end: u32, max_len: u32) -> (u32, u32) {
    let cur = end.saturating_sub(start);
    let target = MIN_UPLOAD_EDGE_PX.min(max_len);
    if cur >= target {
        return (start, end);
    }
    let deficit = target - cur;
    let mut new_start = start.saturating_sub(deficit / 2);
    let new_end = (new_start + target).min(max_len);
    if new_end - new_start < target {
        new_start = new_end.saturating_sub(target);
    }
    (new_start, new_end)
}

fn encode_crop_jpeg(image: &DynamicImage) -> Result<Vec<u8>, Box<dyn Error + Send + Sync>> {
    let resized;
    let upload = if image.width() > MAX_UPLOAD_EDGE_PX || image.height() > MAX_UPLOAD_EDGE_PX {
        resized = image.resize(
            MAX_UPLOAD_EDGE_PX,
            MAX_UPLOAD_EDGE_PX,
            FilterType::CatmullRom,
        );
        &resized
    } else {
        image
    };
    let mut jpeg = Vec::new();
    upload.write_with_encoder(JpegEncoder::new_with_quality(
        &mut jpeg,
        LISTING_CROP_JPEG_QUALITY,
    ))?;
    Ok(jpeg)
}
