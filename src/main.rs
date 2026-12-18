mod cog;
mod config;
mod mosaic;
mod progress;
mod table;
mod wms;
mod wps;

use clap::{Args, Parser, Subcommand};
use log::info;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

const METADATA_FILENAME: &str = ".download_db.metadata";

#[derive(Debug, Default, Deserialize, Serialize)]
struct DownloadMetadata {
    files: BTreeMap<String, FileMetadata>,
}

#[derive(Debug, Deserialize, Serialize)]
struct FileMetadata {
    hash: String,
    request: String,
    #[serde(default)]
    output: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Parser)]
#[command(name = "eumetgrab", version, about = "Download imagery from EUMETView")]
#[command(subcommand_required = true, arg_required_else_help = true)]
struct Cli {
    /// Override the per-user configuration file.
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Download images for all available times in a period.
    Download(DownloadArgs),
    /// Continuously download newly available WMS images.
    Watch(WatchArgs),
    /// Query and display WMS layer capabilities.
    #[command(name = "get-capabilities", visible_alias = "capabilities")]
    Capabilities(CapabilitiesArgs),
}

#[derive(Clone, Debug, Args)]
struct DownloadArgs {
    /// Layers ordered from top to bottom, separated by commas.
    #[arg(long, value_delimiter = ',', num_args = 1..)]
    layers: Vec<String>,
    /// Layer whose timestamps drive the download. Defaults to the first layer.
    #[arg(long)]
    driving_layer: Option<String>,
    /// Beginning of the requested period. If --end is omitted, the current UTC time is used.
    #[arg(long)]
    start: Option<String>,
    /// End of the requested period. Requires --start.
    #[arg(long)]
    end: Option<String>,
    /// Image dimensions, for example 1920x1080.
    #[arg(long, default_value = "1024x1024")]
    size: String,
    /// WMS bounding box: MINX,MINY,MAXX,MAXY.
    #[arg(long)]
    bbox: Option<String>,
    /// CRS/projection for normal WMS requests. Defaults to the configured CRS.
    #[arg(long = "crs", alias = "projection")]
    crs: Option<String>,
    /// Output directory for downloaded images.
    #[arg(long, default_value = "./eumetview-images")]
    output_dir: PathBuf,
    /// Configured image format, for example jpeg, geotiff, png, or svg.
    #[arg(long, default_value = "png")]
    format: String,
    /// Download the native-resolution product through the WPS service as a ZIP archive.
    /// This mode requires exactly one layer and does not use --size or --bbox.
    #[arg(long)]
    full_res: bool,
    /// Reconstruct an image from cached 512x512 WMS tiles.
    #[arg(long, conflicts_with = "full_res")]
    tile_mosaic: bool,
    /// Projection of the configured WMS tile grid.
    #[arg(long, default_value = "EPSG:900003")]
    tile_projection: String,
    /// Tile-grid level. Defaults to the configured native level.
    #[arg(long)]
    tile_level: Option<u8>,
    /// Redownload files that already exist in the output directory.
    #[arg(long)]
    force: bool,
}

#[derive(Debug, Args)]
struct WatchArgs {
    #[command(flatten)]
    download: DownloadArgs,
}

#[derive(Debug, Args)]
struct CapabilitiesArgs {
    /// Output format.
    #[arg(long, default_value = "text", value_parser = ["text", "json"])]
    format: String,
    /// Optional comma-separated layer names for a detailed layer view.
    #[arg(long, value_delimiter = ',')]
    layers: Option<Vec<String>>,
}

fn main() {
    if let Err(error) = run() {
        log::error!("{error}");
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();
    let (config, path, created) = config::Config::load_or_create(cli.config)?;
    if created {
        eprintln!(
            "Created {}; add the EUMETView WMS URLs before use.",
            path.display()
        );
    }
    match cli.command {
        Command::Capabilities(args) => {
            if config.wms.get_capabilities_url.is_empty() {
                return Err(format!("set wms.get_capabilities_url in {}", path.display()).into());
            }
            let capabilities = wms::get_capabilities(
                &config.wms.get_capabilities_url,
                &config.wms.version,
                &config.wms.getcapabilities_cache_dir,
                config.wms.enable_getcapabilities_cache,
                config.wms.getcapabilities_cache_seconds,
            )?;
            let layers = select_layers(&capabilities.layers, args.layers.as_deref())?;
            let selected_capabilities = wms::Capabilities {
                layers,
                projections: capabilities.projections.clone(),
                image_formats: capabilities.image_formats.clone(),
            };
            if args.format == "json" {
                println!("{}", serde_json::to_string_pretty(&selected_capabilities)?);
            } else {
                if args.layers.is_some() {
                    table::print_layer_details(&selected_capabilities.layers);
                } else {
                    table::print_capabilities_table(
                        &selected_capabilities.layers,
                        &selected_capabilities.projections,
                        &config.wms.formats,
                    );
                }
            }
        }
        Command::Download(args) => download(&config, &path, args)?,
        Command::Watch(args) => watch(&config, &path, args.download)?,
    }
    Ok(())
}

fn select_layers(
    all_layers: &[wms::LayerInfo],
    requested: Option<&[String]>,
) -> Result<Vec<wms::LayerInfo>, Box<dyn std::error::Error>> {
    let Some(requested) = requested else {
        return Ok(all_layers.to_vec());
    };
    requested
        .iter()
        .map(|name| {
            all_layers
                .iter()
                .find(|layer| &layer.name == name)
                .cloned()
                .ok_or_else(|| format!("layer '{name}' was not found in capabilities").into())
        })
        .collect()
}

fn download(
    config: &config::Config,
    config_path: &PathBuf,
    args: DownloadArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    if args.layers.is_empty() {
        return Err("at least one layer is required".into());
    }
    if (args.full_res || args.tile_mosaic) && args.layers.len() != 1 {
        return Err("--full-res and --tile-mosaic currently require exactly one layer".into());
    }
    let driving = args.driving_layer.as_deref().unwrap_or(&args.layers[0]);
    if !args.layers.iter().any(|layer| layer == driving) {
        return Err(format!("driving layer '{driving}' must be included in --layers").into());
    }
    if args.start.is_none() && args.end.is_some() {
        return Err("--end requires --start".into());
    }
    let size = parse_size(&args.size)?;
    let request_crs = args.crs.as_deref().unwrap_or(&config.wms.crs);
    let bbox_label = args.bbox.as_deref().unwrap_or("default");
    let bbox = match args.bbox.as_deref() {
        Some(value) => config
            .bbox_regions
            .get(&value.to_ascii_lowercase())
            .copied()
            .map_or_else(|| parse_bbox(value), Ok)?,
        None if request_crs == "EPSG:900003" => config
            .wms
            .tile_grids
            .get(request_crs)
            .map(|grid| grid.extent)
            .ok_or("default GEOS projection has no configured tile-grid extent")?,
        None => [-180.0, -90.0, 180.0, 90.0],
    };
    let ogc_format = config.wms.formats.get(&args.format).ok_or_else(|| {
        format!(
            "format '{}' is not configured; add it under [wms.formats] in {}",
            args.format,
            config_path.display()
        )
    })?;
    let tile_grid = if args.tile_mosaic {
        Some(config.wms.tile_grids.get(&args.tile_projection).ok_or_else(|| {
            format!(
                "tile projection '{}' is not configured under [wms.tile_grids]; add its extent, origin, resolution, tile_size, max_level, and native_level",
                args.tile_projection
            )
        })?)
    } else {
        None
    };
    if args.tile_mosaic && args.format == "svg" {
        return Err("--tile-mosaic cannot assemble SVG tiles; use png, jpeg, or geotiff".into());
    }
    if args.tile_mosaic && !matches!(config.download.mosaic_storage.as_str(), "memory" | "disk") {
        return Err(format!(
            "invalid download.mosaic_storage '{}'; use 'memory' or 'disk'",
            config.download.mosaic_storage
        )
        .into());
    }
    if !args
        .format
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_')
    {
        return Err(
            "image format names may contain only ASCII letters, numbers, '-' and '_'".into(),
        );
    }
    info!(
        "loading WMS capabilities from {}",
        config.wms.get_capabilities_url
    );
    let capabilities = wms::get_capabilities(
        &config.wms.get_capabilities_url,
        &config.wms.version,
        &config.wms.getcapabilities_cache_dir,
        config.wms.enable_getcapabilities_cache,
        config.wms.getcapabilities_cache_seconds,
    )?;
    let driving_info = capabilities
        .layers
        .iter()
        .find(|layer| layer.name == driving)
        .ok_or_else(|| format!("driving layer '{driving}' was not found in capabilities"))?;
    let extent = driving_info
        .time_extent
        .as_deref()
        .ok_or("driving layer has no time dimension")?;
    let end = args
        .end
        .clone()
        .or_else(|| args.start.as_ref().map(|_| current_time()));
    if args.start.is_some() && args.end.is_none() {
        info!(
            "no --end provided; using current UTC time: {}",
            end.as_deref().unwrap()
        );
    }
    let timestamps = match (args.start.as_deref(), end.as_deref()) {
        (Some(start), Some(end)) => wms::timestamps_for_extent(extent, start, end)?,
        (None, None) => vec![latest_time(extent)],
        _ => unreachable!(),
    };
    if timestamps.is_empty() {
        return Err("no images are available for the requested period".into());
    }
    info!("driving layer: {driving}");
    info!("selected {} timestamp(s)", timestamps.len());
    info!(
        "download time range: {} to {}",
        timestamps.first().expect("timestamps cannot be empty"),
        timestamps.last().expect("timestamps cannot be empty")
    );
    info!("expected images: {}", timestamps.len());
    info!("layers, top to bottom: {}", args.layers.join(", "));
    if args.full_res {
        info!("download mode: full native resolution through WPS");
        info!("WPS endpoint: {}", config.wps.url);
        info!(
            "WPS output format: {}",
            wps::output_format_for_wps(ogc_format)
        );
    } else if args.tile_mosaic {
        let grid = tile_grid.expect("tile grid validated above");
        info!(
            "download mode: WMS tile mosaic; projection: {}; level: {}",
            args.tile_projection,
            args.tile_level.unwrap_or(grid.native_level)
        );
        info!(
            "tile grid extent: {},{},{},{}; tile size: {}",
            grid.extent[0], grid.extent[1], grid.extent[2], grid.extent[3], grid.tile_size
        );
    } else {
        info!(
            "request CRS: {}; size: {}x{}; bbox: {}; format: {} ({})",
            request_crs, size[0], size[1], bbox_label, args.format, ogc_format
        );
    }
    info!("using configuration: {}", config_path.display());
    std::fs::create_dir_all(&args.output_dir)?;
    info!(
        "created or verified output directory: {}",
        args.output_dir.display()
    );
    let metadata_dir = config
        .download
        .metadata_dir
        .clone()
        .unwrap_or_else(|| args.output_dir.clone());
    fs::create_dir_all(&metadata_dir).map_err(|error| {
        format!(
            "could not create download metadata directory {}: {error}",
            metadata_dir.display()
        )
    })?;
    info!(
        "using download metadata directory: {}",
        metadata_dir.display()
    );
    let metadata_path = metadata_dir.join(METADATA_FILENAME);
    let mut metadata = load_metadata(&metadata_path)?;
    let mut downloaded_count = 0;
    let mut existing_count = 0;
    for (index, time) in timestamps.iter().enumerate() {
        let filename = if args.full_res {
            format!(
                "{}_{}_fullres.zip",
                safe_name(driving),
                filename_timestamp(time)
            )
        } else if args.tile_mosaic {
            format!(
                "{}_{}_tilemosaic.{}",
                safe_name(driving),
                filename_timestamp(time),
                args.format
            )
        } else {
            format!(
                "{}_{}.{}",
                safe_name(driving),
                filename_timestamp(time),
                args.format
            )
        };
        let output = args.output_dir.join(filename);
        let request_key = request_key(&args, request_crs, ogc_format, driving, time, bbox, size);
        let request_hash = short_hash(&request_key);
        let output = add_request_hash(output, &request_hash);
        if let Some(filename) = output.file_name().and_then(|name| name.to_str()) {
            if let Some(stored) = metadata.files.get(filename) {
                if stored.hash != request_hash || stored.request != request_key {
                    return Err(format!(
                        "request hash collision for {}; metadata describes a different request",
                        output.display()
                    )
                    .into());
                }
            }
        }
        if output.exists() && !args.force {
            let current_size = fs::metadata(&output)?.len();
            let size_matches = metadata
                .files
                .get(
                    output
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default(),
                )
                .and_then(|entry| entry.size)
                .is_some_and(|size| size == current_size);
            if size_matches {
                existing_count += 1;
                info!("skipping existing image: {}", output.display());
                register_metadata(&mut metadata, &output, &request_hash, &request_key);
                save_metadata(&metadata_path, &mut metadata)?;
                continue;
            }
            info!(
                "existing image has changed size; redownloading: {}",
                output.display()
            );
        }
        if output.exists() && args.force {
            if let Some(filename) = output.file_name().and_then(|name| name.to_str()) {
                if !metadata.files.contains_key(filename) {
                    info!(
                        "overwriting existing image without metadata: {}",
                        output.display()
                    );
                }
            }
        }
        info!(
            "requesting image {}/{} at {time}",
            index + 1,
            timestamps.len()
        );
        if args.full_res {
            retry_download(&config.download, &output, || {
                wps::download_full_resolution(
                    &config.wps.url,
                    driving,
                    time,
                    wps::output_format_for_wps(ogc_format),
                    Duration::from_secs(config.wps.timeout_seconds),
                    &output,
                )
            })?;
        } else if args.tile_mosaic {
            let grid = tile_grid.expect("tile grid validated above");
            let level = args.tile_level.unwrap_or(grid.native_level);
            mosaic::download_mosaic(
                &config.wms.get_map_url,
                &config.wms.version,
                &args.tile_projection,
                &args.layers,
                time,
                ogc_format,
                grid,
                level,
                &output,
                &args.output_dir,
                &request_hash,
                config.download.keep_temp_images,
                &config.download.mosaic_storage,
                config.download.max_retries,
                config.download.backoff_increment_seconds,
            )?;
        } else {
            retry_download(&config.download, &output, || {
                wms::download_map(
                    &config.wms.get_map_url,
                    &config.wms.version,
                    request_crs,
                    &args.layers,
                    bbox,
                    size,
                    time,
                    ogc_format,
                    &output,
                )
            })?;
        }
        info!("saved image to {}", output.display());
        register_metadata(&mut metadata, &output, &request_hash, &request_key);
        save_metadata(&metadata_path, &mut metadata)?;
        downloaded_count += 1;
    }
    info!(
        "download complete: {}/{} images available ({} downloaded, {} already existed); available in {}",
        downloaded_count + existing_count,
        timestamps.len(),
        downloaded_count,
        existing_count,
        args.output_dir.display()
    );
    Ok(())
}

fn watch(
    config: &config::Config,
    config_path: &PathBuf,
    args: DownloadArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    if args.full_res {
        return Err("watch currently supports WMS downloads only; full-resolution WPS jobs must be requested explicitly".into());
    }
    if args.end.is_some() {
        return Err("watch accepts --start as an optional initial time, but not --end".into());
    }
    if args.layers.is_empty() {
        return Err("at least one layer is required".into());
    }
    let driving = args.driving_layer.as_deref().unwrap_or(&args.layers[0]);
    if !args.layers.iter().any(|layer| layer == driving) {
        return Err(format!("driving layer '{driving}' must be included in --layers").into());
    }
    let mut last_downloaded: Option<String> = None;
    info!("watch mode started; press Ctrl+C to stop");
    loop {
        let capabilities = wms::get_capabilities(
            &config.wms.get_capabilities_url,
            &config.wms.version,
            &config.wms.getcapabilities_cache_dir,
            config.wms.enable_getcapabilities_cache,
            config.wms.getcapabilities_cache_seconds,
        )?;
        let driving_info = capabilities
            .layers
            .iter()
            .find(|layer| layer.name == driving)
            .ok_or_else(|| format!("driving layer '{driving}' was not found in capabilities"))?;
        let extent = driving_info
            .time_extent
            .as_deref()
            .ok_or("driving layer has no time dimension")?;
        let latest = latest_time(extent);
        if last_downloaded.as_ref() != Some(&latest) {
            let mut request = args.clone();
            if let Some(previous) = &last_downloaded {
                request.start = Some(previous.clone());
                request.end = Some(latest.clone());
            } else if request.start.is_some() {
                request.end = Some(latest.clone());
            }
            info!("watch: new imagery available through {latest}");
            download(config, config_path, request)?;
            last_downloaded = Some(latest);
            continue;
        }
        let interval = wms::increment_seconds(extent).unwrap_or(config.watch.retry_seconds);
        let wait = interval
            .saturating_sub(config.watch.lead_seconds)
            .max(config.watch.retry_seconds);
        info!("watch: latest image is {latest}; next check in {wait}s");
        thread::sleep(Duration::from_secs(wait));
    }
}

fn retry_download<F>(
    config: &config::DownloadConfig,
    output: &PathBuf,
    mut download: F,
) -> Result<(), Box<dyn std::error::Error>>
where
    F: FnMut() -> Result<(), Box<dyn std::error::Error>>,
{
    for attempt in 0..=config.max_retries {
        match download() {
            Ok(()) => return Ok(()),
            Err(error) if attempt < config.max_retries => {
                let retry_number = attempt + 1;
                let delay_seconds = config.backoff_increment_seconds * retry_number as u64;
                log::warn!(
                    "download failed for {} (attempt {}/{}): {error}; retrying in {delay_seconds}s",
                    output.display(),
                    attempt + 1,
                    config.max_retries + 1,
                );
                thread::sleep(Duration::from_secs(delay_seconds));
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("retry loop always returns")
}

fn latest_time(extent: &str) -> String {
    let value = extent
        .split('/')
        .nth(1)
        .unwrap_or(extent)
        .split(',')
        .max()
        .unwrap_or(extent)
        .trim()
        .to_owned();
    wms::normalize_timestamp(&value)
}

fn current_time() -> String {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn filename_timestamp(value: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|timestamp| {
            timestamp
                .with_timezone(&chrono::Utc)
                .format("%Y%m%dT%H%M%SZ")
                .to_string()
        })
        .unwrap_or_else(|_| value.replace(['-', ':', '.', '+'], ""))
}

fn request_key(
    args: &DownloadArgs,
    crs: &str,
    format: &str,
    driving: &str,
    time: &str,
    bbox: [f64; 4],
    size: [u32; 2],
) -> String {
    let mode = if args.full_res {
        "full-res"
    } else if args.tile_mosaic {
        "tile-mosaic"
    } else {
        "wms"
    };
    format!(
        "mode={mode}\nlayers={}\ndriving={driving}\ntime={time}\nbbox={:.12},{:.12},{:.12},{:.12}\nsize={}x{}\nformat={format}\ncrs={crs}\ntile_projection={}\ntile_level={}\n",
        args.layers.join(","),
        bbox[0],
        bbox[1],
        bbox[2],
        bbox[3],
        size[0],
        size[1],
        args.tile_projection,
        args.tile_level
            .map_or_else(|| "default".into(), |level| level.to_string())
    )
}

fn short_hash(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn add_request_hash(path: PathBuf, hash: &str) -> PathBuf {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    path.with_file_name(format!("{stem}_{hash}.{extension}"))
}

fn load_metadata(path: &Path) -> Result<DownloadMetadata, Box<dyn std::error::Error>> {
    if !path.exists() {
        return Ok(DownloadMetadata::default());
    }
    let text = fs::read_to_string(path).map_err(|error| {
        format!(
            "could not open download metadata file {}: {error}",
            path.display()
        )
    })?;
    serde_json::from_str(&text).map_err(|error| {
        format!(
            "could not parse download metadata file {}: {error}",
            path.display()
        )
        .into()
    })
}

fn register_metadata(metadata: &mut DownloadMetadata, output: &Path, hash: &str, request: &str) {
    if let Some(filename) = output.file_name().and_then(|name| name.to_str()) {
        metadata.files.insert(
            filename.to_owned(),
            FileMetadata {
                hash: hash.to_owned(),
                request: request.to_owned(),
                output: output.to_string_lossy().into_owned(),
                size: fs::metadata(output).ok().map(|metadata| metadata.len()),
            },
        );
    }
}

fn save_metadata(
    path: &Path,
    metadata: &mut DownloadMetadata,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(directory) = path.parent() {
        metadata.files.retain(|filename, entry| {
            let output = if entry.output.is_empty() {
                directory.join(filename)
            } else {
                PathBuf::from(&entry.output)
            };
            output.is_file()
        });
    }
    let text = serde_json::to_string_pretty(metadata)?;
    fs::write(path, text).map_err(|error| {
        format!(
            "could not create or update download metadata file {}: {error}",
            path.display()
        )
    })?;
    Ok(())
}

fn safe_name(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn parse_size(value: &str) -> Result<[u32; 2], Box<dyn std::error::Error>> {
    let (width, height) = value.split_once('x').ok_or("size must be WIDTHxHEIGHT")?;
    let size = [width.parse()?, height.parse()?];
    if size.contains(&0) {
        return Err("image dimensions must be greater than zero".into());
    }
    Ok(size)
}

fn parse_bbox(value: &str) -> Result<[f64; 4], Box<dyn std::error::Error>> {
    let values = value
        .split(',')
        .map(str::trim)
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()?;
    values
        .try_into()
        .map_err(|_| "bbox must contain MINX,MINY,MAXX,MAXY".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_image_size() {
        assert_eq!(parse_size("1920x1080").unwrap(), [1920, 1080]);
    }

    #[test]
    fn rejects_malformed_image_size() {
        assert!(parse_size("1920").is_err());
        assert!(parse_size("0x1080").is_err());
    }

    #[test]
    fn parses_wms_bbox() {
        assert_eq!(
            parse_bbox("-10,35,30,60").unwrap(),
            [-10.0, 35.0, 30.0, 60.0]
        );
    }

    #[test]
    fn rejects_malformed_wms_bbox() {
        assert!(parse_bbox("-10,35,30").is_err());
        assert!(parse_bbox("west,south,east,north").is_err());
    }

    #[test]
    fn selects_latest_time_from_wms_extent() {
        assert_eq!(
            latest_time("2020-01-01T00:00:00Z/2026-01-01T00:00:00Z/PT15M"),
            "2026-01-01T00:00:00Z"
        );
        assert_eq!(
            latest_time("2025-01-01T00:00:00Z,2025-01-01T00:15:00Z"),
            "2025-01-01T00:15:00Z"
        );
    }

    #[test]
    fn current_time_is_rfc3339() {
        assert!(chrono::DateTime::parse_from_rfc3339(&current_time()).is_ok());
    }

    #[test]
    fn formats_filename_timestamp_as_compact_utc() {
        assert_eq!(
            filename_timestamp("2026-12-15T16:00:00Z"),
            "20261215T160000Z"
        );
        assert_eq!(
            filename_timestamp("2026-12-15T17:00:00+01:00"),
            "20261215T160000Z"
        );
    }

    #[test]
    fn request_hash_is_16_characters() {
        assert_eq!(short_hash("request").len(), 16);
    }

    #[test]
    fn creates_safe_output_names() {
        assert_eq!(safe_name("msg_fes:h60b"), "msg_fes_h60b");
    }

    #[test]
    fn retries_until_download_succeeds() {
        let config = config::DownloadConfig {
            max_retries: 2,
            backoff_increment_seconds: 0,
            metadata_dir: None,
            keep_temp_images: false,
            mosaic_storage: "memory".into(),
        };
        let mut attempts = 0;
        let result = retry_download(&config, &PathBuf::from("image.png"), || {
            attempts += 1;
            if attempts < 3 {
                Err("temporary failure".into())
            } else {
                Ok(())
            }
        });
        assert!(result.is_ok());
        assert_eq!(attempts, 3);
    }
}
