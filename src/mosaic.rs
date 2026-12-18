use crate::{cog, config::TileGridConfig};
use image::{DynamicImage, ExtendedColorType, ImageEncoder, ImageFormat, RgbaImage};
use indicatif::{HumanBytes, ProgressBar, ProgressStyle};
use memmap2::MmapMut;
use reqwest::blocking::Client;
use reqwest::header::CONTENT_TYPE;
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
};

/// Reconstructs a raster from the same cached WMS tiles used by EUMETView.
///
/// The tile grid is deliberately supplied by configuration so other layers
/// and projections can be added without changing the downloader.
pub fn download_mosaic(
    url: &str,
    version: &str,
    crs: &str,
    layers: &[String],
    time: &str,
    format: &str,
    grid: &TileGridConfig,
    level: u8,
    output: &Path,
    output_dir: &Path,
    request_id: &str,
    keep_temp_images: bool,
    storage: &str,
    max_retries: u32,
    backoff_increment_seconds: u64,
) -> Result<(), Box<dyn Error>> {
    if grid.tile_size == 0 {
        return Err("tile grid tile_size must be greater than zero".into());
    }
    if level > grid.max_level {
        return Err(format!(
            "tile level {level} is not available; configured maximum is {}",
            grid.max_level
        )
        .into());
    }
    let resolution = grid.initial_resolution / 2_f64.powi(i32::from(level));
    let tile_span = resolution * f64::from(grid.tile_size);
    let columns = ((grid.extent[2] - grid.origin[0]) / tile_span).ceil() as u32;
    let rows = ((grid.extent[3] - grid.origin[1]) / tile_span).ceil() as u32;
    let width = columns
        .checked_mul(grid.tile_size)
        .ok_or("tile mosaic width is too large")?;
    let height = rows
        .checked_mul(grid.tile_size)
        .ok_or("tile mosaic height is too large")?;
    if width > grid.max_width || height > grid.max_height {
        return Err(format!(
            "tile mosaic would be {width}x{height}; the configured maximum is {}x{}; choose a lower --tile-level or increase max_width/max_height in the tile-grid configuration",
            grid.max_width, grid.max_height
        )
        .into());
    }
    log::info!(
        "reconstructing {width}x{height} image from {columns}x{rows} WMS tiles at level {level} ({resolution:.3} map units/pixel)"
    );
    let tile_format = tile_request_format(format);
    if tile_format != format {
        log::info!(
            "requesting intermediate WMS tiles as {tile_format}; final output will be GeoTIFF/COG"
        );
    }

    let temp_dir = output_dir.join("temp-imgs").join(request_id);
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }
    fs::create_dir_all(&temp_dir)?;
    log::info!("storing intermediate tiles in {}", temp_dir.display());
    let _temp_tiles = TempTileDirectory {
        path: temp_dir.clone(),
        keep: keep_temp_images,
    };
    let mut raster = if storage == "disk" {
        if !matches!(format, "image/png" | "image/geotiff" | "image/tiff") {
            return Err("disk mosaic storage supports PNG and GeoTIFF output only".into());
        }
        let raster_path = temp_dir.join("assembled.rgba");
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&raster_path)?;
        file.set_len(u64::from(width) * u64::from(height) * 4)?;
        let map = unsafe { MmapMut::map_mut(&file)? };
        Raster::Disk { map }
    } else {
        Raster::Memory(RgbaImage::new(width, height))
    };
    let total = u64::from(columns) * u64::from(rows);
    let mut downloaded = 0_u64;
    let started = std::time::Instant::now();
    let progress = ProgressBar::new(total);
    progress.set_style(
        ProgressStyle::with_template("tiles [{bar:40.cyan/blue}] {pos}/{len} ({elapsed}) {msg}")
            .expect("valid tile progress bar template")
            .progress_chars("##-"),
    );
    progress.set_message("0 B/s".to_owned());
    progress.enable_steady_tick(std::time::Duration::from_millis(100));
    let mut transferred = 0_u64;
    let mut downloaded_tiles = Vec::with_capacity(total as usize);
    let (task_sender, task_receiver) = mpsc::channel::<(u32, u32)>();
    let task_receiver = Arc::new(Mutex::new(task_receiver));
    let (result_sender, result_receiver) = mpsc::channel();
    let workers = usize::from(
        std::thread::available_parallelism()
            .map(|count| count.get().min(8))
            .unwrap_or(4),
    );
    let client = Client::new();
    let layer_parameter = layers.join(",");
    let origin = grid.origin;
    let tile_size = grid.tile_size;
    let mut handles = Vec::new();
    for _ in 0..workers {
        let task_receiver = Arc::clone(&task_receiver);
        let result_sender = result_sender.clone();
        let client = client.clone();
        let url = url.to_owned();
        let version = version.to_owned();
        let crs = crs.to_owned();
        let format = tile_format.to_owned();
        let time = time.to_owned();
        let layer_parameter = layer_parameter.clone();
        let temp_dir = temp_dir.clone();
        let max_retries = max_retries;
        let backoff_increment_seconds = backoff_increment_seconds;
        handles.push(thread::spawn(move || {
            loop {
                let task = task_receiver
                    .lock()
                    .expect("tile task mutex poisoned")
                    .recv();
                let Ok((column, row)) = task else { break };
                let minx = origin[0] + f64::from(column) * tile_span;
                let miny = origin[1] + f64::from(row) * tile_span;
                let maxx = minx + tile_span;
                let maxy = miny + tile_span;
                let tile_path = temp_dir.join(format!("tile-{row:04}-{column:04}.img"));
                let result = fetch_tile_with_retries(
                    &client,
                    &url,
                    &version,
                    &crs,
                    &layer_parameter,
                    time.as_str(),
                    &format,
                    tile_size,
                    [minx, miny, maxx, maxy],
                    &tile_path,
                    column,
                    row,
                    max_retries,
                    backoff_increment_seconds,
                );
                if result_sender.send((column, row, result)).is_err() {
                    break;
                }
            }
        }));
    }
    drop(result_sender);
    for row in 0..rows {
        for column in 0..columns {
            task_sender.send((column, row))?;
        }
    }
    drop(task_sender);
    let mut first_error: Option<String> = None;
    for (column, row, result) in result_receiver {
        match result {
            Ok((tile_path, tile_bytes)) => {
                downloaded_tiles.push((column, row, tile_path));
                downloaded += 1;
                transferred += tile_bytes;
                progress.set_position(downloaded);
                let elapsed = started.elapsed().as_secs_f64().max(0.001);
                progress.set_message(format!(
                    "{}/s",
                    HumanBytes((transferred as f64 / elapsed) as u64)
                ));
            }
            Err(error) => {
                let message = format!("failed to download WMS tile {column},{row}: {error}");
                if first_error.is_none() {
                    first_error = Some(message);
                }
            }
        }
    }
    for handle in handles {
        handle
            .join()
            .map_err(|_| "WMS tile worker thread panicked")?;
    }
    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    let rate = HumanBytes((transferred as f64 / elapsed) as u64);
    progress.finish_with_message(format!(
        "{downloaded} tiles downloaded in {elapsed:.1}s ({rate}/s)"
    ));
    if let Some(error) = first_error {
        return Err(error.into());
    }

    log::info!("assembling {downloaded} downloaded tiles into an image");
    let assembly_started = std::time::Instant::now();
    for (column, row, tile_path) in downloaded_tiles {
        let tile = image::load_from_memory(&fs::read(&tile_path)?)?.to_rgba8();
        fs::remove_file(&tile_path)?;
        let destination_y = (rows - 1 - row) * grid.tile_size;
        match &mut raster {
            Raster::Memory(canvas) => image::imageops::overlay(
                canvas,
                &tile,
                i64::from(column * grid.tile_size),
                i64::from(destination_y),
            ),
            Raster::Disk { map } => {
                let row_bytes = usize::try_from(width).unwrap() * 4;
                let tile_row_bytes = usize::try_from(grid.tile_size).unwrap() * 4;
                for tile_row in 0..grid.tile_size {
                    let destination = (usize::try_from(destination_y + tile_row).unwrap()
                        * row_bytes)
                        + usize::try_from(column * grid.tile_size).unwrap() * 4;
                    let source = usize::try_from(tile_row).unwrap() * tile_row_bytes;
                    map[destination..destination + tile_row_bytes]
                        .copy_from_slice(&tile.as_raw()[source..source + tile_row_bytes]);
                }
            }
        }
    }

    match raster {
        Raster::Memory(canvas) => {
            if matches!(format, "image/geotiff" | "image/tiff") {
                cog::write_rgba(output, width, height, canvas.as_raw())?;
            } else {
                let image = DynamicImage::ImageRgba8(canvas);
                let image_format = match format {
                "image/png" => ImageFormat::Png,
                "image/jpeg" => ImageFormat::Jpeg,
                "image/geotiff" | "image/tiff" => ImageFormat::Tiff,
                other => {
                    return Err(format!(
                        "tile mosaics support PNG, JPEG, and GeoTIFF output; configured format is {other}"
                    )
                    .into())
                }
            };
                let image = if image_format == ImageFormat::Jpeg {
                    DynamicImage::ImageRgb8(image.to_rgb8())
                } else {
                    image
                };
                image.save_with_format(output, image_format)?;
            }
        }
        Raster::Disk { map } => match format {
            "image/png" => image::codecs::png::PngEncoder::new(std::fs::File::create(output)?)
                .write_image(&map, width, height, ExtendedColorType::Rgba8)?,
            "image/geotiff" | "image/tiff" => {
                cog::write_rgba(output, width, height, &map)?;
            }
            _ => unreachable!("disk formats validated above"),
        },
    }
    log::info!(
        "assembled image from {downloaded} tiles in {:.1}s",
        assembly_started.elapsed().as_secs_f64()
    );
    fs::metadata(output)?;
    Ok(())
}

enum Raster {
    Memory(RgbaImage),
    Disk { map: MmapMut },
}

fn tile_request_format(output_format: &str) -> &str {
    if matches!(output_format, "image/geotiff" | "image/tiff") {
        "image/png"
    } else {
        output_format
    }
}

fn fetch_tile(
    client: &Client,
    url: &str,
    version: &str,
    crs: &str,
    layers: &str,
    time: &str,
    format: &str,
    tile_size: u32,
    bbox: [f64; 4],
    tile_path: &Path,
) -> Result<(PathBuf, u64), Box<dyn Error + Send + Sync>> {
    let response = client
        .get(url)
        .query(&[
            ("SERVICE", "WMS".to_owned()),
            ("REQUEST", "GetMap".to_owned()),
            ("VERSION", version.to_owned()),
            ("LAYERS", layers.to_owned()),
            ("STYLES", String::new()),
            ("CRS", crs.to_owned()),
            (
                "BBOX",
                format!("{},{},{},{}", bbox[0], bbox[1], bbox[2], bbox[3]),
            ),
            ("WIDTH", tile_size.to_string()),
            ("HEIGHT", tile_size.to_string()),
            ("FORMAT", format.to_owned()),
            ("TRANSPARENT", "true".to_owned()),
            ("tiled", "true".to_owned()),
            ("TIME", time.to_owned()),
        ])
        .send()?
        .error_for_status()?;
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = response.bytes()?.to_vec();
    if content_type.contains("xml") || bytes.starts_with(b"<?xml") {
        return Err(format!(
            "EUMETView returned an XML error: {}",
            String::from_utf8_lossy(&bytes)
        )
        .into());
    }
    let tile = image::load_from_memory(&bytes)?.to_rgba8();
    if tile.width() != tile_size || tile.height() != tile_size {
        return Err(format!(
            "WMS tile has size {}x{}, expected {}x{}",
            tile.width(),
            tile.height(),
            tile_size,
            tile_size
        )
        .into());
    }
    let byte_count = bytes.len() as u64;
    fs::write(tile_path, bytes)?;
    Ok((tile_path.to_owned(), byte_count))
}

fn fetch_tile_with_retries(
    client: &Client,
    url: &str,
    version: &str,
    crs: &str,
    layers: &str,
    time: &str,
    format: &str,
    tile_size: u32,
    bbox: [f64; 4],
    tile_path: &Path,
    column: u32,
    row: u32,
    max_retries: u32,
    backoff_increment_seconds: u64,
) -> Result<(PathBuf, u64), Box<dyn Error + Send + Sync>> {
    for attempt in 0..=max_retries {
        match fetch_tile(
            client, url, version, crs, layers, time, format, tile_size, bbox, tile_path,
        ) {
            Ok(result) => return Ok(result),
            Err(error) if attempt < max_retries => {
                let retry_number = attempt + 1;
                let delay_seconds = backoff_increment_seconds * u64::from(retry_number);
                log::warn!(
                    "tile {column},{row} failed (attempt {}/{}) : {error}; retrying in {delay_seconds}s",
                    attempt + 1,
                    max_retries + 1,
                );
                if delay_seconds > 0 {
                    thread::sleep(std::time::Duration::from_secs(delay_seconds));
                }
            }
            Err(error) => {
                return Err(format!("after {} attempt(s): {error}", max_retries + 1).into());
            }
        }
    }
    unreachable!("tile retry loop always returns")
}

#[cfg(test)]
mod tests {
    use super::tile_request_format;

    #[test]
    fn geotiff_mosaics_use_png_source_tiles() {
        assert_eq!(tile_request_format("image/geotiff"), "image/png");
        assert_eq!(tile_request_format("image/tiff"), "image/png");
    }

    #[test]
    fn other_mosaic_formats_are_requested_unchanged() {
        assert_eq!(tile_request_format("image/png"), "image/png");
        assert_eq!(tile_request_format("image/jpeg"), "image/jpeg");
    }
}

struct TempTileDirectory {
    path: PathBuf,
    keep: bool,
}

impl Drop for TempTileDirectory {
    fn drop(&mut self) {
        if self.keep {
            log::info!("keeping temporary tile directory {}", self.path.display());
        } else if let Err(error) = fs::remove_dir_all(&self.path) {
            if self.path.exists() {
                log::warn!(
                    "could not remove temporary tile directory {}: {error}",
                    self.path.display()
                );
            }
        } else {
            log::info!("removed temporary tile directory {}", self.path.display());
        }
    }
}
