mod config;
mod table;
mod wms;
mod wps;

use clap::{Args, Parser, Subcommand};
use log::info;
use std::path::PathBuf;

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
    /// Query and display WMS layer capabilities.
    #[command(name = "get-capabilities", visible_alias = "capabilities")]
    Capabilities(CapabilitiesArgs),
}

#[derive(Debug, Args)]
struct DownloadArgs {
    /// Layers ordered from top to bottom, separated by commas.
    #[arg(long, value_delimiter = ',', num_args = 1..)]
    layers: Vec<String>,
    /// Layer whose timestamps drive the download. Defaults to the first layer.
    #[arg(long)]
    driving_layer: Option<String>,
    /// Beginning of the requested period. Omit with --end to download the latest image.
    #[arg(long)]
    start: Option<String>,
    /// End of the requested period. Omit with --start to download the latest image.
    #[arg(long)]
    end: Option<String>,
    /// Image dimensions, for example 1920x1080.
    #[arg(long, default_value = "1024x768")]
    size: String,
    /// WMS bounding box: MINX,MINY,MAXX,MAXY.
    #[arg(long, default_value = "-180,-90,180,90")]
    bbox: String,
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
    if args.full_res && args.layers.len() != 1 {
        return Err("--full-res requires exactly one layer; WPS downloads a single native-resolution product".into());
    }
    let driving = args.driving_layer.as_deref().unwrap_or(&args.layers[0]);
    if !args.layers.iter().any(|layer| layer == driving) {
        return Err(format!("driving layer '{driving}' must be included in --layers").into());
    }
    if args.start.is_some() != args.end.is_some() {
        return Err("--start and --end must be provided together".into());
    }
    let size = parse_size(&args.size)?;
    let bbox = parse_bbox(&args.bbox)?;
    let ogc_format = config.wms.formats.get(&args.format).ok_or_else(|| {
        format!(
            "format '{}' is not configured; add it under [wms.formats] in {}",
            args.format,
            config_path.display()
        )
    })?;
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
    let timestamps = match (args.start.as_deref(), args.end.as_deref()) {
        (Some(start), Some(end)) => wms::timestamps_for_extent(extent, start, end)?,
        (None, None) => vec![latest_time(extent)],
        _ => unreachable!(),
    };
    if timestamps.is_empty() {
        return Err("no images are available for the requested period".into());
    }
    info!("driving layer: {driving}");
    info!("selected {} timestamp(s)", timestamps.len());
    info!("layers, top to bottom: {}", args.layers.join(", "));
    if args.full_res {
        info!("download mode: full native resolution through WPS");
        info!("WPS endpoint: {}", config.wps.url);
        info!(
            "WPS output format: {}",
            wps::output_format_for_wps(ogc_format)
        );
    } else {
        info!(
            "request size: {}x{}; bbox: {}; format: {} ({})",
            size[0], size[1], args.bbox, args.format, ogc_format
        );
    }
    info!("using configuration: {}", config_path.display());
    std::fs::create_dir_all(&args.output_dir)?;
    info!(
        "created or verified output directory: {}",
        args.output_dir.display()
    );
    for (index, time) in timestamps.iter().enumerate() {
        let filename = if args.full_res {
            format!(
                "{}_{}_fullres_{:05}.zip",
                safe_name(driving),
                time.replace([':', '.', '+'], "-"),
                index + 1
            )
        } else {
            format!(
                "{}_{}_{:05}.{}",
                safe_name(driving),
                time.replace([':', '.', '+'], "-"),
                index + 1,
                args.format
            )
        };
        let output = args.output_dir.join(filename);
        info!(
            "requesting image {}/{} at {time}",
            index + 1,
            timestamps.len()
        );
        if args.full_res {
            wps::download_full_resolution(
                &config.wps.url,
                driving,
                time,
                wps::output_format_for_wps(ogc_format),
                std::time::Duration::from_secs(config.wps.timeout_seconds),
                &output,
            )?;
        } else {
            wms::download_map(
                &config.wms.get_map_url,
                &config.wms.version,
                &config.wms.crs,
                &args.layers,
                bbox,
                size,
                time,
                ogc_format,
                &output,
            )?;
        }
        info!("saved image to {}", output.display());
    }
    Ok(())
}

fn latest_time(extent: &str) -> String {
    extent
        .split('/')
        .nth(1)
        .unwrap_or(extent)
        .split(',')
        .max()
        .unwrap_or(extent)
        .trim()
        .to_owned()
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
    fn creates_safe_output_names() {
        assert_eq!(safe_name("msg_fes:h60b"), "msg_fes_h60b");
    }
}
