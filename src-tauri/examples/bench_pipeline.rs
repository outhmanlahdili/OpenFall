use openfall_lib::capture::{capture_raw_screen, get_screen_dimensions};
use openfall_lib::uia::capture_foreground_elements;
use std::time::{Duration, Instant};

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values[values.len() / 2]
}

fn fmt_ms(d: Duration) -> String {
    format!("{:.2} ms", d.as_secs_f64() * 1000.0)
}

fn main() {
    let profile = if cfg!(debug_assertions) {
        "DEBUG"
    } else {
        "RELEASE"
    };
    let (w, h) = get_screen_dimensions();
    println!("=== OpenFall Pipeline Benchmark ({profile}) ===");
    println!("Screen: {w}x{h}");

    // Warmup
    let warm_raw = capture_raw_screen(None, 1024, 0.02).expect("warmup capture failed");
    let warm_uia = capture_foreground_elements(w, h, 96).expect("warmup uia failed");
    let _ = warm_raw
        .finalize_jpeg(&warm_uia, Some((500, 500)))
        .expect("warmup finalize failed");

    let mut cap_1024 = Vec::new();
    let mut jpg_1024 = Vec::new();
    let mut bytes_1024 = 0usize;
    for _ in 0..5 {
        let t0 = Instant::now();
        let raw = capture_raw_screen(None, 1024, 0.02).expect("capture 1024 failed");
        let t1 = Instant::now();
        let frame = raw
            .finalize_jpeg(&warm_uia, Some((500, 500)))
            .expect("finalize 1024 failed");
        let t2 = Instant::now();
        bytes_1024 = frame.jpeg_bytes.len();
        cap_1024.push(t1 - t0);
        jpg_1024.push(t2 - t1);
    }

    let mut cap_1440 = Vec::new();
    let mut jpg_1440 = Vec::new();
    let mut bytes_1440 = 0usize;
    for _ in 0..5 {
        let t0 = Instant::now();
        let raw = capture_raw_screen(None, 1440, 0.02).expect("capture 1440 failed");
        let t1 = Instant::now();
        let frame = raw
            .finalize_jpeg(&warm_uia, Some((500, 500)))
            .expect("finalize 1440 failed");
        let t2 = Instant::now();
        bytes_1440 = frame.jpeg_bytes.len();
        cap_1440.push(t1 - t0);
        jpg_1440.push(t2 - t1);
    }

    let mut cap_1280 = Vec::new();
    let mut jpg_1280 = Vec::new();
    let mut bytes_1280 = 0usize;
    for _ in 0..5 {
        let t0 = Instant::now();
        let raw = capture_raw_screen(None, 1280, 0.02).expect("capture 1280 failed");
        let t1 = Instant::now();
        let frame = raw
            .finalize_jpeg(&warm_uia, Some((500, 500)))
            .expect("finalize 1280 failed");
        let t2 = Instant::now();
        bytes_1280 = frame.jpeg_bytes.len();
        cap_1280.push(t1 - t0);
        jpg_1280.push(t2 - t1);
    }

    let t0 = Instant::now();
    let cold_uia = capture_foreground_elements(w, h, 96).expect("uia cold failed");
    let uia_cold = t0.elapsed();

    let mut uia_warm = Vec::new();
    let mut uia_count = cold_uia.len();
    for _ in 0..5 {
        let t = Instant::now();
        let els = capture_foreground_elements(w, h, 96).expect("uia warm failed");
        uia_warm.push(t.elapsed());
        uia_count = els.len();
    }

    let mut seq_total = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        let raw = capture_raw_screen(None, 1280, 0.02).expect("seq capture failed");
        let els = capture_foreground_elements(w, h, 96).expect("seq uia failed");
        let _ = raw
            .finalize_jpeg(&els, Some((500, 500)))
            .expect("seq finalize failed");
        seq_total.push(t.elapsed());
    }

    let mut par_total = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        let (raw, els) = std::thread::scope(|s| {
            let uia_handle = s.spawn(|| capture_foreground_elements(w, h, 96));
            let raw = capture_raw_screen(None, 1280, 0.02);
            let els = uia_handle.join().expect("uia thread panicked");
            (raw, els)
        });
        let raw = raw.expect("par capture failed");
        let els = els.expect("par uia failed");
        let _ = raw
            .finalize_jpeg(&els, Some((500, 500)))
            .expect("par finalize failed");
        par_total.push(t.elapsed());
    }

    println!("capture_raw_screen(1024):   {}", fmt_ms(median(cap_1024)));
    println!(
        "finalize_jpeg(1024):        {} ({} bytes)",
        fmt_ms(median(jpg_1024)),
        bytes_1024
    );
    println!("capture_raw_screen(1280):   {}", fmt_ms(median(cap_1280)));
    println!(
        "finalize_jpeg(1280):        {} ({} bytes)",
        fmt_ms(median(jpg_1280)),
        bytes_1280
    );
    println!("capture_raw_screen(1440):   {}", fmt_ms(median(cap_1440)));
    println!(
        "finalize_jpeg(1440):        {} ({} bytes)",
        fmt_ms(median(jpg_1440)),
        bytes_1440
    );
    println!("uia_cold(96):               {} ({} elements)", fmt_ms(uia_cold), cold_uia.len());
    println!("uia_warm(96):               {} ({} elements)", fmt_ms(median(uia_warm)), uia_count);
    println!("observe_sequential(1280):   {}", fmt_ms(median(seq_total)));
    println!("observe_concurrent(1280):   {}", fmt_ms(median(par_total)));
    println!(
        "foreground_title:           {:?}",
        capture_raw_screen(None, 1024, 0.02)
            .map(|r| r.foreground_title.clone())
            .unwrap_or_default()
    );
}
