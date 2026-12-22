use super::*;
use std::{
    sync::{Mutex, mpsc},
    time::Duration,
};

#[test]
fn prepares_two_photos_while_consuming_cached_first_and_preserves_input_order() {
    let (tx, rx) = mpsc::channel();
    let photos: Vec<_> = (0..5).map(|i| PathBuf::from(i.to_string())).collect();
    let mut seen = Vec::new();
    ordered_photos(
        &photos,
        Some(0),
        |path| {
            let n = path.to_str().unwrap().parse::<usize>().unwrap();
            tx.send(n).unwrap();
            Ok(n)
        },
        |path, n| {
            if n == 0 {
                let mut in_flight = [
                    rx.recv_timeout(Duration::from_secs(3))?,
                    rx.recv_timeout(Duration::from_secs(3))?,
                ];
                in_flight.sort();
                assert_eq!(in_flight, [1, 2]);
            }
            assert_eq!(path, photos[n]);
            seen.push(n);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(seen, [0, 1, 2, 3, 4]);
}

#[test]
fn failure_never_submits_later_images_or_queues_the_whole_listing() {
    let photos: Vec<_> = (0..12).map(|i| PathBuf::from(i.to_string())).collect();
    let prepared = Mutex::new(Vec::new());
    let mut sent = Vec::new();
    let result = ordered_photos(
        &photos,
        None,
        |path| {
            prepared.lock().unwrap().push(path.to_owned());
            if path == photos[1] {
                return Err("invalid photo".into());
            }
            Ok(())
        },
        |path, ()| {
            sent.push(path.to_owned());
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err().to_string(), "invalid photo");
    assert_eq!(sent, photos[..1]);
    assert!(prepared.lock().unwrap().len() <= 3);
}
