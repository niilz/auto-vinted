use std::{env, error::Error, path::Path};
use vinted_draft::{geometry::Detection, images::replay_crop};

fn bbox(text: &str) -> Result<[u32; 4], Box<dyn Error>> {
    let fields = text
        .split(',')
        .map(str::parse)
        .collect::<Result<Vec<u32>, _>>()?;
    Ok(fields
        .try_into()
        .map_err(|_| "Box: links,oben,rechts,unten erwartet")?)
}
fn mark(text: &str) -> Result<(u32, u32, f64), Box<dyn Error>> {
    let parts: Vec<_> = text.split(',').collect();
    let [x, y, cm] = parts.as_slice() else {
        return Err("Skalenstrich: x,y,cm erwartet".into());
    };
    Ok((x.parse()?, y.parse()?, cm.parse()?))
}
fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [source, out, ruler, garment, start, end] = args.as_slice() else {
        return Err(
            "replay_crop QUELLE AUSGABE.png ZOLLSTOCKBOX KLEIDUNGSBOX MARKE1 MARKE2".into(),
        );
    };
    eprintln!("vision=replay (vorgegebene Erkennung, kein API-Aufruf)");
    let plan = replay_crop(
        Path::new(source),
        Path::new(out),
        Detection {
            ruler: bbox(ruler)?,
            garment: bbox(garment)?,
            marks: [mark(start)?, mark(end)?],
        },
    )?;
    println!(
        "Außenbreite ca. {:.1} cm; Außenlänge ca. {:.1} cm",
        plan.width_cm, plan.height_cm
    );
    Ok(())
}
