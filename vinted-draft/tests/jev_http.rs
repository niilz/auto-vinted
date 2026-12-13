use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Rgb, RgbImage,
    codecs::jpeg::JpegEncoder, metadata::Orientation,
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Cursor,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use typesafe::{Client, RetryPolicy};
use vinted_draft::analysis::analyze;

fn exif_rotate90_with_marker() -> Vec<u8> {
    let mut exif = Vec::new();
    exif.extend_from_slice(b"II*\0");
    exif.extend_from_slice(&8u32.to_le_bytes());
    exif.extend_from_slice(&2u16.to_le_bytes());
    exif.extend_from_slice(&0x010eu16.to_le_bytes());
    exif.extend_from_slice(&2u16.to_le_bytes());
    exif.extend_from_slice(&15u32.to_le_bytes());
    exif.extend_from_slice(&38u32.to_le_bytes());
    exif.extend_from_slice(&0x0112u16.to_le_bytes());
    exif.extend_from_slice(&3u16.to_le_bytes());
    exif.extend_from_slice(&1u32.to_le_bytes());
    exif.extend_from_slice(&6u16.to_le_bytes());
    exif.extend_from_slice(&0u16.to_le_bytes());
    exif.extend_from_slice(&0u32.to_le_bytes());
    exif.extend_from_slice(b"private-marker\0");
    exif
}

// Only the service is fake: the production SDK serializes and sends an actual HTTP request.
fn probe_file(photo: &Path, group: &str, fit: f64, ruler: f64, refine: bool) -> (Value, Vec<u8>) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("offline-only")
        .retry(RetryPolicy::none())
        .build_blocking()
        .unwrap();
    let group = group.to_owned();
    let handle = thread::spawn(move || {
        let mut first_image = String::new();
        let mut uploaded_bytes = Vec::new();
        for step in 0..if refine { 2 } else { 1 } {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            assert_eq!(req.url(), "/v1/systemone");
            assert!(req.headers().iter().any(
                |h| h.field.equiv("TypeSafe-Danger-Zone-Images") && h.value.as_str() == "true"
            ));
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            assert_eq!(body["model"], "jev-1.14.0");
            let asset = body["state"]["photo"].as_str().unwrap();
            let data = body["assets"][asset]["data_base64"].as_str().unwrap();
            let bytes = STANDARD.decode(data).unwrap();
            assert!(bytes.starts_with(&[255, 216]));
            assert!(!bytes.windows(14).any(|s| s == b"private-marker"));
            let label = if step == 0 {
                group.as_str()
            } else {
                "Pullover"
            };
            let questions = &body["questions"];
            let options = questions["label"]["criteria"].as_object().unwrap();
            assert!(options.contains_key(label));
            assert_eq!(questions["fits"]["type"], "noul");
            let probabilities = options
                .keys()
                .map(|k| (k.clone(), json!(if k == label { 1.0 } else { 0.0 })))
                .collect::<serde_json::Map<_, _>>();
            let mut answers = json!({"label":{"type":"choice","choice":label,"probabilities":probabilities,"confidence":1},"fits":{"type":"noul","noul":fit}});
            if step == 0 {
                first_image = data.to_owned();
                uploaded_bytes = bytes;
                assert!(options.contains_key("Weste"));
                for (id, p) in [("ruler", ruler), ("garment", 0.98)] {
                    let present = format!("{id}_present");
                    assert_eq!(questions[id]["type"], "box");
                    assert_eq!(questions[&present]["type"], "noul");
                    answers[present] = json!({"type":"noul","noul":p});
                    answers[id] = json!({"type":"box","confidence":0.75,"box":{"left":0.1,"right":0.8,"top":0.1,"bottom":0.2}});
                }
            } else {
                assert_eq!(data, first_image);
                assert_eq!(questions.as_object().unwrap().len(), 2);
                assert!(!options.contains_key("Jeans"));
            }
            req.respond(tiny_http::Response::from_string(json!({"model":"jev-1.14.0","usage":{"input_tokens":20,"output_tokens":10},"answers":answers}).to_string())).unwrap();
        }
        uploaded_bytes
    });
    let result = analyze(&client, photo);
    let uploaded = handle.join().unwrap();
    (serde_json::to_value(result.unwrap()).unwrap(), uploaded)
}

fn probe(group: &str, fit: f64, ruler: f64, refine: bool) -> Value {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&dir).unwrap();
    let mut image = tempfile::Builder::new()
        .suffix(".ppm")
        .tempfile_in(dir)
        .unwrap();
    use std::io::Write;
    image
        .write_all(b"P6\n# private-marker\n1920 720\n255\n")
        .unwrap();
    image.write_all(&vec![128; 1920 * 720 * 3]).unwrap();
    probe_file(image.path(), group, fit, ruler, refine).0
}

#[test]
fn provider_body_is_not_exposed_in_errors() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = typesafe::Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("test-only")
        .build_blocking()
        .unwrap();
    let handle = std::thread::spawn(move || {
        let request = server.recv().unwrap();
        request
            .respond(
                tiny_http::Response::from_string("sensitive-provider-body").with_status_code(403),
            )
            .unwrap();
    });
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("overview.jpg");
    image::RgbImage::new(300, 300).save(&photo).unwrap();
    let err = analyze(&client, &photo).unwrap_err();
    handle.join().unwrap();
    assert!(err.to_string().contains("403"));
    assert!(!err.to_string().contains("sensitive-provider-body"));
}

#[test]
fn absent_ruler_and_uncertain_category_suppress_forced_answers() {
    let v = probe("Hose", 0.4, 0.03, false);
    assert!(v["category"].is_null());
    assert!(v["ruler_box"].is_null());
    assert!(
        v["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("ruler_not_detected"))
    );
}
#[test]
fn leaf_needs_only_one_call() {
    let v = probe("Weste", 0.95, 0.95, false);
    assert_eq!(v["category"], "Weste");
    assert!(v["subtype"].is_null());
    assert_eq!(v["image_size"], json!([1920, 720]));
    assert_eq!(v["ruler_box"], json!([192, 72, 1536, 144]));
    assert!(
        v["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("no_safe_top_crop"))
    );
}
#[test]
fn confirmed_parent_only_queries_its_own_subtypes() {
    let v = probe("Oberteil", 0.95, 0.5, true);
    assert_eq!(v["subtype"], "Pullover");
    assert!(v["ruler_box"].is_null());
}

#[test]
fn exif_rotated_jpeg_reports_oriented_dimensions_and_strips_exif() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&dir).unwrap();
    let file = tempfile::Builder::new()
        .suffix(".jpg")
        .tempfile_in(dir)
        .unwrap();

    // Raw 720x1920 JPEG with Rotate90 becomes 1920x720 upright:
    // raw left half (x < 360) is red -> becomes top half after Rotate90.
    // raw right half (x >= 360) is green -> becomes bottom half after Rotate90.
    let raw = RgbImage::from_fn(720, 1920, |x, _| {
        if x < 360 {
            Rgb([255, 0, 0])
        } else {
            Rgb([0, 255, 0])
        }
    });
    let mut encoder = JpegEncoder::new_with_quality(File::create(file.path()).unwrap(), 90);
    encoder
        .set_exif_metadata(exif_rotate90_with_marker())
        .unwrap();
    encoder.encode_image(&raw).unwrap();

    let (v, uploaded_bytes) = probe_file(file.path(), "Weste", 0.95, 0.95, false);
    assert_eq!(v["image_size"], json!([1920, 720]));
    assert_eq!(v["ruler_box"], json!([192, 72, 1536, 144]));

    let mut decoder = ImageReader::new(Cursor::new(&uploaded_bytes))
        .with_guessed_format()
        .unwrap()
        .into_decoder()
        .unwrap();
    assert_eq!(decoder.orientation().unwrap(), Orientation::NoTransforms);
    assert!(decoder.exif_metadata().unwrap().is_none());

    let uploaded = DynamicImage::from_decoder(decoder).unwrap().to_rgb8();
    assert_eq!(uploaded.dimensions(), (1568, 588));
    let top = uploaded.get_pixel(784, 100);
    let bottom = uploaded.get_pixel(784, 488);
    assert!(
        top[0] > 200 && top[1] < 50,
        "expected red top pixel, got {top:?}"
    );
    assert!(
        bottom[1] > 200 && bottom[0] < 50,
        "expected green bottom pixel, got {bottom:?}"
    );
}

#[test]
fn medium_image_is_not_upscaled_and_tiny_image_is_rejected() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&dir).unwrap();

    let medium = tempfile::Builder::new()
        .suffix(".png")
        .tempfile_in(&dir)
        .unwrap();
    RgbImage::from_pixel(400, 300, Rgb([120, 130, 140]))
        .save(medium.path())
        .unwrap();
    let (v, uploaded_bytes) = probe_file(medium.path(), "Weste", 0.95, 0.95, false);
    assert_eq!(v["image_size"], json!([400, 300]));
    let uploaded = ImageReader::new(Cursor::new(&uploaded_bytes))
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap();
    assert_eq!((uploaded.width(), uploaded.height()), (400, 300));

    let tiny = tempfile::Builder::new()
        .suffix(".png")
        .tempfile_in(&dir)
        .unwrap();
    RgbImage::from_pixel(200, 200, Rgb([120, 130, 140]))
        .save(tiny.path())
        .unwrap();
    let client = Client::builder()
        .base_url("http://127.0.0.1:9")
        .api_key("offline-only")
        .retry(RetryPolicy::none())
        .build_blocking()
        .unwrap();
    assert!(analyze(&client, tiny.path()).is_err());
}
