use crate::geometry::{Detection, Plan, measurement};
use std::{error::Error, fs::File, io::Write, path::Path, process::Command};

/// Replay a detection on a single local photograph without calling a provider.
pub fn replay_crop(
    source: &Path,
    output: &Path,
    detection: Detection,
) -> Result<Plan, Box<dyn Error>> {
    // Feed the file via stdin, so file names never become ImageMagick expressions.
    // Both passes must use the same EXIF orientation as the detection coordinates.
    let run = |args: &[&str]| -> Result<Vec<u8>, Box<dyn Error>> {
        let result = Command::new("magick")
            .args(["-[0]", "-auto-orient"])
            .args(args)
            .stdin(File::open(source)?)
            .output()?;
        if !result.status.success() {
            return Err(format!("ImageMagick: {}", String::from_utf8_lossy(&result.stderr)).into());
        }
        Ok(result.stdout)
    };
    let size = String::from_utf8(run(&["-format", "%w %h", "info:"])?)?;
    let (w, h) = size.split_once(' ').ok_or("Unbekannte Bildgröße")?;
    let (w, h) = (w.parse::<u32>()?, h.parse::<u32>()?);
    let plan = measurement((w, h), detection)?;
    let area = format!("{}x{}+0+{}", w, h - plan.crop_top, plan.crop_top);
    let png = run(&["-crop", &area, "+repage", "-strip", "png:-"])?;
    File::create_new(output)?.write_all(&png)?;
    Ok(plan)
}
