use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, thread, time::Duration};
use typesafe::{Client, RetryPolicy};
use vinted_draft::analysis::analyze;

// Only the service is fake: the production SDK serializes and sends an actual HTTP request.
fn probe(group: &str, fit: f64, ruler: f64, refine: bool) -> Value {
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
    });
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
    let result = analyze(&client, image.path());
    handle.join().unwrap();
    serde_json::to_value(result.unwrap()).unwrap()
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
