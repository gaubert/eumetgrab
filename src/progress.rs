use indicatif::{HumanBytes, ProgressBar, ProgressStyle};
use reqwest::blocking::Response;
use std::{
    error::Error,
    fs::File,
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};

pub fn read_response(mut response: Response, label: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let length = response.content_length();
    let progress = progress_bar(length, label);
    let started = Instant::now();
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = response.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..count]);
        progress.inc(count as u64);
        update_unknown_progress(&progress, length, label, bytes.len() as u64, started);
    }
    finish(&progress, label, bytes.len() as u64, started);
    Ok(bytes)
}

pub fn save_response(
    mut response: Response,
    output: &Path,
    label: &str,
) -> Result<(), Box<dyn Error>> {
    let length = response.content_length();
    let progress = progress_bar(length, label);
    let started = Instant::now();
    let mut total = 0_u64;
    let mut file = File::create(output)?;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = response.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        file.write_all(&buffer[..count])?;
        progress.inc(count as u64);
        total += count as u64;
        update_unknown_progress(&progress, length, label, total, started);
    }
    file.flush()?;
    finish(&progress, label, total, started);
    Ok(())
}

fn progress_bar(length: Option<u64>, label: &str) -> ProgressBar {
    let progress = match length {
        Some(length) => ProgressBar::new(length),
        // A WPS result is often chunked and has no Content-Length. Use a
        // looping bar in that case so the download is visibly progressing.
        None => ProgressBar::new(100),
    };
    let style = match length {
        Some(_) => {
            ProgressStyle::with_template("{msg} [{bar:40.cyan/blue}] {bytes}/{total_bytes} ({eta})")
                .expect("valid progress bar template")
                .progress_chars("##-")
        }
        None => ProgressStyle::with_template("{msg} [{bar:40.cyan/blue}] ({elapsed})")
            .expect("valid progress spinner template"),
    };
    progress.set_style(style);
    progress.set_message(label.to_owned());
    progress.enable_steady_tick(Duration::from_millis(100));
    progress
}

fn update_unknown_progress(
    progress: &ProgressBar,
    length: Option<u64>,
    label: &str,
    bytes: u64,
    started: Instant,
) {
    if length.is_none() {
        let position = (bytes / (64 * 1024)) % 100;
        let seconds = started.elapsed().as_secs_f64().max(0.001);
        let rate = HumanBytes((bytes as f64 / seconds) as u64);
        progress.set_position(position);
        progress.set_message(format!(
            "{label}: {} downloaded at {rate}/s",
            HumanBytes(bytes)
        ));
    }
}

fn finish(progress: &ProgressBar, label: &str, bytes: u64, started: Instant) {
    let seconds = started.elapsed().as_secs_f64().max(0.001);
    let rate = HumanBytes((bytes as f64 / seconds) as u64);
    progress.finish_with_message(format!("{label} complete ({rate}/s)"));
}
