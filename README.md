# eumetgrab

Command-line Rust client for downloading images from EUMETView.

## Current status

The CLI supports WMS capabilities queries and downloading the latest image from a selected layer.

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

[wms.formats]
jpeg = "image/jpeg"
geotiff = "image/geotiff"
png = "image/png"
svg = "image/svg+xml"
```

The default public endpoint is `https://view.eumetsat.int/geoserver/ows`; a ready-to-copy version is in [`config.example.toml`](config.example.toml).

Use `--config PATH` to select another configuration file.

## Usage

```console
cargo run -- download --layers msg_fes:h60b
```

With no additional options, the latest available image is downloaded as a 1024×768 PNG to `./eumetview-images`.

The request can be customized with `--size`, `--bbox`, `--output-dir`, `--driving-layer`, and `--format`. To download every available image in a period, provide both `--start` and `--end`:

```console
cargo run -- download \
  --layers msg_fes:h60b \
  --start 2026-12-15T10:00:00Z \
  --end 2026-12-15T12:00:00Z
```

The driving layer's WMS increment determines the timestamps requested. The default configured formats and OGC MIME types are:

| CLI format | WMS `FORMAT` value |
| --- | --- |
| `jpeg` | `image/jpeg` |
| `geotiff` | `image/geotiff` |
| `png` | `image/png` |
| `svg` | `image/svg+xml` |

Formats are configuration-driven. To add another WMS format, add a key and MIME type under `[wms.formats]`; for example, `webp = "image/webp"`, then use `--format webp`.


Inspect the configured service with:

```console
cargo run -- get-capabilities
cargo run -- get-capabilities --format json
cargo run -- get-capabilities --layers msg_fes:h60b,msg_fes:rgb_natural
```

Providing `--layers` prints a detailed view for each requested layer. The `capabilities` command remains a compatibility alias for `get-capabilities`.

Layers are comma-separated and listed from top to bottom; the first layer is rendered above the others.
The bounding box uses WMS order: `MINX,MINY,MAXX,MAXY` in decimal degrees.
The driving layer determines the available timestamps and therefore the number of images downloaded. If omitted, the first layer is used. Its temporal increment is discovered from the service and displayed in both human-readable and ISO 8601 form, for example `every 10 min (PT10M)`.
Downloaded images are saved in the directory given by `--output-dir`; the default `eumetview-images/` directory is ignored by Git.

Run `cargo run -- --help`, `cargo run -- download --help`, or
`cargo run -- get-capabilities --help` or `cargo run -- capabilities --help` for the complete CLI reference.

## Portable executables

Tagged releases build self-contained executables for:

| Platform | Artifact |
| --- | --- |
| Linux x86_64 | static musl binary |
| Windows x86_64 | statically linked MSVC binary |
| macOS Intel | native x86_64 binary |
| macOS Apple Silicon | native arm64 binary |

Download the artifact matching the operating system and CPU architecture, extract it, and run `eumetgrab` directly. No Rust installation or runtime libraries are required.

Every push to `main`, pull request, and version tag runs the same Rust test suite on Linux, macOS, and Windows through GitHub Actions. Cargo dependencies and build outputs are cached per platform; optimized release builds run in the release workflow for version tags.
