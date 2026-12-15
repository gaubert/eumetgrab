mod config;
mod wms;

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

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
            let layers = wms::get_capabilities(&config.wms.get_capabilities_url, &config.wms.version)?;
            if args.format == "json" { println!("{}", serde_json::to_string_pretty(&layers)?); }
            else { print_capabilities_table(&layers); }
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

fn print_capabilities_table(layers: &[wms::LayerInfo]) {
    let widths = table_widths();
    let rows: Vec<[String; 4]> = layers.iter().map(|layer| {
        let increment = layer.time_extent.as_deref()
            .and_then(|extent| extent.split('/').nth(2))
            .map(|value| format!("every {} ({value})", human_increment(value)))
            .unwrap_or_else(|| "—".into());
        [
            fit_cell(&layer.name, widths[0]),
            fit_cell(&layer.title, widths[1]),
            fit_cell(&compact_time_range(layer.time_extent.as_deref().unwrap_or("static")), widths[2]),
            fit_cell(&increment, widths[3]),
        ]
    }).collect();
    let headers = ["Layer", "Title", "Time range", "Increment"].map(str::to_owned);
    let segments = widths.iter().map(|width| "─".repeat(width + 2)).collect::<Vec<_>>();
    let top = segments.join("─┬─");
    let middle = segments.join("─┼─");
    let bottom = segments.join("─┴─");
    println!("┌─{}─┐", top);
    print_table_row(&headers, &widths);
    println!("├─{}─┤", middle);
    for row in rows { print_table_row(&row, &widths); }
    println!("└─{}─┘", bottom);
}

fn table_widths() -> Vec<usize> {
    let terminal_width = terminal_size::terminal_size()
        .map(|(terminal_size::Width(width), _)| width as usize)
        .or_else(|| std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok()))
        .unwrap_or(120);
    let available = terminal_width.saturating_sub(13).max(4);
    let layer = available * 20 / 100;
    let title = available * 36 / 100;
    let time = available * 26 / 100;
    let increment = available - layer - title - time;
    vec![layer, title, time, increment]
}

fn print_table_row(row: &[String; 4], widths: &[usize]) {
    println!("│ {} │", (0..4).map(|column| {
        let padding = widths[column].saturating_sub(UnicodeWidthStr::width(row[column].as_str()));
        format!("{}{}", row[column], " ".repeat(padding))
    }).collect::<Vec<_>>().join(" │ "));
}

fn fit_cell(value: &str, max_width: usize) -> String {
    if UnicodeWidthStr::width(value) <= max_width { return value.to_owned(); }
    let mut result = String::new();
    let mut width = 0;
    for character in value.chars() {
        let character_width = UnicodeWidthChar::width(character).unwrap_or(0);
        if width + character_width + 1 > max_width { break; }
        result.push(character);
        width += character_width;
    }
    result.push('…');
    result
}

fn human_increment(value: &str) -> String {
    let value = value.strip_prefix("PT").or_else(|| value.strip_prefix("P")).unwrap_or(value);
    let mut result = String::new();
    for character in value.chars() {
        match character {
            'H' => result.push_str(" h "),
            'M' => result.push_str(" min "),
            'S' => result.push_str(" s "),
            'D' => result.push_str(" d "),
            _ => result.push(character),
        }
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn compact_time_range(value: &str) -> String {
    let parts: Vec<_> = value.split('/').collect();
    if parts.len() != 3 { return value.to_owned(); }
    format!("{} → {}", compact_time(parts[0]), compact_time(parts[1]))
}

fn compact_time(value: &str) -> String {
    value.replace('T', " ").replace(".000Z", "Z")
}
