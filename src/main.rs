use clap::Parser;
use std::str::FromStr;

#[derive(Debug, Parser)]
#[command(name = "eumetgrab", version, about = "Download imagery from EUMETView")]
struct Cli {
    /// Comma-separated EUMETView layer identifiers, ordered from top to bottom.
    #[arg(long, required = true, value_delimiter = ',', num_args = 1..)]
    layers: Vec<String>,

    /// Layer whose available timestamps determine the images to download.
    /// Defaults to the first layer in --layers.
    #[arg(long)]
    driving_layer: Option<String>,

    /// Start of the requested time period, for example 2026-01-01T00:00:00Z.
    #[arg(long)]
    start: String,

    /// End of the requested time period, for example 2026-01-01T01:00:00Z.
    #[arg(long)]
    end: String,

    /// Output image dimensions as WIDTHxHEIGHT, for example 1920x1080.
    #[arg(long, value_parser = parse_size)]
    size: ImageSize,

    /// WMS bounding box as MINX,MINY,MAXX,MAXY in decimal degrees.
    #[arg(long, value_parser = parse_bbox)]
    bbox: BoundingBox,

    /// Directory where downloaded images will be written.
    #[arg(long, default_value = ".")]
    output_dir: String,
}

#[derive(Debug, Clone)]
struct ImageSize {
    width: u32,
    height: u32,
}

#[derive(Debug, Clone)]
struct BoundingBox {
    west: f64,
    south: f64,
    east: f64,
    north: f64,
}

fn parse_size(value: &str) -> Result<ImageSize, String> {
    let (width, height) = value
        .split_once('x')
        .ok_or_else(|| "size must use WIDTHxHEIGHT, for example 1920x1080".to_owned())?;
    let width = width.parse().map_err(|_| "width must be a positive integer".to_owned())?;
    let height = height.parse().map_err(|_| "height must be a positive integer".to_owned())?;

    if width == 0 || height == 0 {
        return Err("width and height must be greater than zero".to_owned());
    }

    Ok(ImageSize { width, height })
}

fn parse_bbox(value: &str) -> Result<BoundingBox, String> {
    let values: Vec<f64> = value
        .split(',')
        .map(f64::from_str)
        .collect::<Result<_, _>>()
        .map_err(|_| "bbox must use WMS order MINX,MINY,MAXX,MAXY in decimal degrees".to_owned())?;

    let [west, south, east, north] = values.as_slice() else {
        return Err("bbox must contain exactly four values".to_owned());
    };

    if !(-180.0..=180.0).contains(west)
        || !(-180.0..=180.0).contains(east)
        || !(-90.0..=90.0).contains(south)
        || !(-90.0..=90.0).contains(north)
        || west >= east
        || south >= north
    {
        return Err("bbox must be MINX,MINY,MAXX,MAXY within valid geographic ranges".to_owned());
    }

    Ok(BoundingBox {
        west: *west,
        south: *south,
        east: *east,
        north: *north,
    })
}

fn main() {
    let cli = Cli::parse();
    let driving_layer = cli
        .driving_layer
        .as_deref()
        .unwrap_or_else(|| cli.layers.first().map(String::as_str).unwrap_or_default());

    if !cli.layers.iter().any(|layer| layer == driving_layer) {
        eprintln!(
            "error: driving layer '{driving_layer}' must be included in --layers"
        );
        std::process::exit(2);
    }

    println!("EUMETView download configuration:");
    println!("  layers (top to bottom): {}", cli.layers.join(", "));
    println!("  driving layer: {}", driving_layer);
    println!("  period: {} to {}", cli.start, cli.end);
    println!("  size: {}x{}", cli.size.width, cli.size.height);
    println!(
        "  bbox: {},{},{},{}",
        cli.bbox.west, cli.bbox.south, cli.bbox.east, cli.bbox.north
    );
    println!("  output directory: {}", cli.output_dir);
    println!("Downloading is not implemented yet.");
}
