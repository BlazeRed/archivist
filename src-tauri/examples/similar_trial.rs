//! Trial of the similar-photo rules on real photos, to choose the limits by eye.
//!   cargo run --release --example similar_trial -- <photo folder> <new output folder>
//! Reads the photos, writes only thumbnails and `report.html` into the output folder.
use std::fmt::Write;
use std::path::Path;
use archivist_lib::{commands, exif, similar, thumbnail};
use rayon::prelude::*;

const BURST_SECS: i64 = 10;
const MAX_BITS: u32 = 16;
const PAIRS_PER_STEP: usize = 40;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, out] = args.as_slice() else { panic!("usage: similar_trial <photo folder> <new output folder>") };
    let out = Path::new(out);
    std::fs::create_dir(out).expect("the output folder must not exist yet");

    let files: Vec<_> = commands::scan_source(folder).expect("scan").images
        .into_iter()
        .filter(|f| commands::classify_media(Path::new(&f.path)) == Some("image"))
        .collect();
    let photos: Vec<(String, String, similar::Shot)> = files
        .par_iter()
        .enumerate()
        .filter_map(|(i, file)| {
            let path = Path::new(&file.path);
            let thumb = format!("{i}.jpg");
            thumbnail::generate_thumbnail(path, &out.join(&thumb), &thumbnail::ThumbnailSize::medium()).ok()?;
            let fingerprint = similar::fingerprint(&image::open(out.join(&thumb)).ok()?)?;
            let date = exif::extract_date(path);
            let time = date.datetime()
                .filter(|_| date.date_source_label() != Some("mtime"))
                .map(|d| d.timestamp())
                .filter(|t| t % 86_400 != 0);
            Some((file.filename.clone(), thumb, similar::Shot { fingerprint, time }))
        })
        .collect();

    // pairs[is_burst][bits]
    let mut pairs = vec![vec![Vec::new(); MAX_BITS as usize + 1]; 2];
    for (i, a) in photos.iter().enumerate() {
        for b in &photos[i + 1..] {
            let bits = similar::distance(a.2, b.2);
            if bits > MAX_BITS { continue; }
            let burst = matches!((a.2.time, b.2.time), (Some(x), Some(y)) if (x - y).abs() <= BURST_SECS);
            pairs[usize::from(burst)][bits as usize].push((a, b));
        }
    }

    let mut html = String::from("<meta charset=utf-8><style>body{font:14px sans-serif}div{display:inline-block;margin:6px;padding:4px;border:1px solid #999}img{height:150px}p{margin:2px;font-size:11px}</style>");
    for (title, steps) in [("Shots within 10 seconds", &pairs[1]), ("Any other pair", &pairs[0])] {
        writeln!(html, "<h1>{title}</h1>").unwrap();
        for (bits, found) in steps.iter().enumerate() {
            println!("{title}: {bits} bits different, {} pairs", found.len());
            writeln!(html, "<h2>{bits} bits different: {} pairs</h2>", found.len()).unwrap();
            for (a, b) in found.iter().step_by((found.len() / PAIRS_PER_STEP).max(1)).take(PAIRS_PER_STEP) {
                writeln!(html, "<div><img src={}> <img src={}><p>{}<p>{}</div>", a.1, b.1, a.0, b.0).unwrap();
            }
        }
    }
    std::fs::write(out.join("report.html"), html).expect("write report");
    println!("{} photos compared of {}. Open {}", photos.len(), files.len(), out.join("report.html").display());
}
