# eumetgrab

Command-line Rust client for downloading images from EUMETView.

## Current status

The CLI structure and first-run configuration are in place. WMS capabilities and image download requests are the next implementation step.

On the first run, `eumetgrab` creates a per-user configuration file:

- Linux: `${XDG_CONFIG_HOME:-~/.config}/eumetgrab/config.toml`
- Windows: `%APPDATA%\\eumetgrab\\config.toml`

Fill in the WMS endpoints before using the service:

```toml
[wms]
get_capabilities_url = "https://example.invalid/wms"
get_map_url = "https://example.invalid/wms"
version = "1.3.0"
crs = "EPSG:4326"
```

The default public endpoint is `https://view.eumetsat.int/geoserver/ows`; a ready-to-copy version is in [`config.example.toml`](config.example.toml).

Use `--config PATH` to select another configuration file.

## Usage

```console
 cargo run -- download \
  --layers base-map,roads,labels \
  --driving-layer roads \
  --start 2026-01-01T00:00:00Z \
  --end 2026-01-01T01:00:00Z \
  --size 1920x1080 \
  --bbox -10.0,35.0,30.0,60.0 \
  --output-dir ./images
```

Inspect the configured service with:

```console
cargo run -- capabilities
cargo run -- capabilities --format json
```

Layers are comma-separated and listed from top to bottom; the first layer is rendered above the others.
The bounding box uses WMS order: `MINX,MINY,MAXX,MAXY` in decimal degrees.
The driving layer determines the available timestamps and therefore the number of images downloaded. If omitted, the first layer is used. Its temporal increment is discovered from the service and displayed in both human-readable and ISO 8601 form, for example `every 10 min (PT10M)`.
Downloaded images will be saved in the directory given by `--output-dir`.

Run `cargo run -- --help`, `cargo run -- download --help`, or
`cargo run -- capabilities --help` for the complete CLI reference.

## Portable executables

Tagged releases build self-contained executables for:

| Platform | Artifact |
| --- | --- |
| Linux x86_64 | static musl binary |
| Windows x86_64 | statically linked MSVC binary |
| macOS Intel | native x86_64 binary |
| macOS Apple Silicon | native arm64 binary |

Download the artifact matching the operating system and CPU architecture, extract it, and run `eumetgrab` directly. No Rust installation or runtime libraries are required.
