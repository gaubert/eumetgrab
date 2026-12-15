mod config;
mod table;
mod wms;

use clap::{Args, Parser, Subcommand};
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
    #[arg(long)] start: String,
    #[arg(long)] end: String,
    /// Image dimensions, for example 1920x1080.
    #[arg(long)] size: String,
    /// WMS bounding box: MINX,MINY,MAXX,MAXY.
    #[arg(long)] bbox: String,
    /// Output directory for downloaded PNG images.
    #[arg(long, default_value = ".")] output_dir: PathBuf,
}

#[derive(Debug, Args)]
struct CapabilitiesArgs {
    /// Output format.
    #[arg(long, default_value = "text", value_parser = ["text", "json"])]
    format: String,
}

fn main() {
    if let Err(error) = run() { eprintln!("error: {error}"); std::process::exit(1); }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let (config, path, created) = config::Config::load_or_create(cli.config)?;
    if created { eprintln!("Created {}; add the EUMETView WMS URLs before use.", path.display()); }
    match cli.command {
        Command::Capabilities(args) => {
            if config.wms.get_capabilities_url.is_empty() { return Err(format!("set wms.get_capabilities_url in {}", path.display()).into()); }
            let capabilities = wms::get_capabilities(&config.wms.get_capabilities_url, &config.wms.version)?;
            if args.format == "json" { println!("{}", serde_json::to_string_pretty(&capabilities)?); }
            else {
                table::print_capabilities_table(&capabilities.layers);
                println!("\nProjections: {}", capabilities.projections.join(", "));
                println!("Image formats: {}", capabilities.image_formats.join(", "));
            }
        },
        Command::Download(args) => {
            let driving = args.driving_layer.as_deref().unwrap_or(args.layers.first().map(String::as_str).unwrap_or(""));
            if args.layers.is_empty() { return Err("at least one layer is required".into()); }
            if !args.layers.iter().any(|layer| layer == driving) { return Err(format!("driving layer '{driving}' must be included in --layers").into()); }
            println!("Download configuration:\n  layers: {}\n  driving layer: {}\n  period: {} to {}\n  size: {}\n  bbox: {}\n  output directory: {}\n  config: {}", args.layers.join(", "), driving, args.start, args.end, args.size, args.bbox, args.output_dir.display(), path.display());
            println!("WMS download implementation is next.");
        }
    }
    Ok(())
}
