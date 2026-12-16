# eumetgrab

Command-line Rust client for downloading images from EUMETView.

## Installation

### Prebuilt executable

The recommended installation method is to download the release archive matching your operating system and CPU architecture from the GitHub Releases page:

| Platform | Archive | Executable |
| --- | --- | --- |
| Linux x86_64 | `eumetgrab-linux-x86_64.tar.gz` | `eumetgrab` |
| Windows x86_64 | `eumetgrab-windows-x86_64.zip` | `eumetgrab.exe` |
| macOS Intel | `eumetgrab-macos-x86_64.tar.gz` | `eumetgrab` |
| macOS Apple Silicon | `eumetgrab-macos-arm64.tar.gz` | `eumetgrab` |

No Rust installation or runtime libraries are required for these release binaries.

On Linux or macOS:

```console
tar -xzf eumetgrab-<platform>.tar.gz
chmod +x eumetgrab
./eumetgrab --help
```

To make it available as `eumetgrab` from any directory, copy it to a directory in your `PATH`, such as `~/.local/bin`:

```console
mkdir -p ~/.local/bin
cp eumetgrab ~/.local/bin/
eumetgrab --help
```

On Windows, extract the ZIP and run `eumetgrab.exe`. Add its directory to the user `PATH` if it should be available from every PowerShell or Command Prompt window.

### Build from source

Building from source requires:

- Rust stable with Cargo. Edition 2024 requires a recent stable toolchain.
- Git, if cloning the repository.
- A native C compiler and linker.

Linux Debian/Ubuntu:

```console
sudo apt update
sudo apt install build-essential pkg-config
```

Windows:

- Install the Rust toolchain using `rustup`.
- Install Visual Studio Build Tools with the **Desktop development with C++** workload, including the Windows SDK.

macOS:

```console
xcode-select --install
```

Then build the executable:

```console
git clone https://github.com/gaubert/eumetgrab.git
cd eumetgrab
cargo build --release
```

The executable is created at `target/release/eumetgrab` on Linux/macOS or `target\release\eumetgrab.exe` on Windows. Copy it to a directory in your `PATH` and invoke it as `eumetgrab`.

For the static Linux release target used by CI, install the musl toolchain and build:

```console
sudo apt install musl-tools
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```

The resulting binary is `target/x86_64-unknown-linux-musl/release/eumetgrab`.

## Current status

The CLI supports WMS capabilities queries, WMS image downloads, and native-resolution downloads through EUMETView WPS.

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

The default public endpoints are `https://view.eumetsat.int/geoserver/ows` for capabilities and `https://view.eumetsat.int/geoserver/wms` for cacheable map requests; a ready-to-copy version is in [`config.example.toml`](config.example.toml).

GetCapabilities responses are cached for 60 seconds by default in `/tmp/eumetgrab` on Linux. Configure this under `[wms]`:

```toml
enable_getcapabilities_cache = true
getcapabilities_cache_seconds = 60
getcapabilities_cache_dir = "/tmp/eumetgrab"
```

Set `enable_getcapabilities_cache = false` to force a fresh capabilities request every time. The cache directory defaults to the platform temporary directory followed by `eumetgrab` when omitted.

Download retries are configured separately:

```toml
[download]
max_retries = 3
backoff_increment_seconds = 10
# metadata_dir = "/tmp/eumetgrab-download-metadata"
```

After the first failure, retries wait 10 seconds, then 20 seconds, then 30 seconds. Set `max_retries = 0` to disable retries. The hidden `.download_db.metadata` file is stored in the output directory by default; set `metadata_dir` in the configuration file to store it elsewhere.

Use `--config PATH` to select another configuration file.

## Usage

```console
eumetgrab download --layers msg_fes:h60b
```

With no additional options, the latest available image is downloaded as a 1024×768 PNG to `./eumetview-images`.

The request can be customized with `--size`, `--bbox`, `--output-dir`, `--driving-layer`, and `--format`. To download every available image from a start time through the present, provide `--start`; provide `--end` as well to use an explicit end time:

```console
eumetgrab download \
  --layers msg_fes:h60b \
  --start 2026-12-15T10:00:00Z \
  --end 2026-12-15T12:00:00Z
```

With only `--start`, the current UTC time is used as the end of the range. `--end` without `--start` is rejected.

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
eumetgrab get-capabilities
eumetgrab get-capabilities --format json
eumetgrab get-capabilities --layers msg_fes:h60b,msg_fes:rgb_natural
```

Providing `--layers` prints a detailed view for each requested layer. The `capabilities` command remains a compatibility alias for `get-capabilities`.

Layers are comma-separated and listed from top to bottom; the first layer is rendered above the others.
The bounding box uses WMS order: `MINX,MINY,MAXX,MAXY` in decimal degrees.
Named configured regions can also be used with `--bbox`, for example `--bbox france` or `--bbox norway`. The default regions are approximate rectangular geographic extents for the 30 EUMETSAT member states; numeric bboxes remain supported.
The driving layer determines the available timestamps and therefore the number of images downloaded. If omitted, the first layer is used. Its temporal increment is discovered from the service and displayed in both human-readable and ISO 8601 form, for example `every 10 min (PT10M)`.

For continuous WMS retrieval, use `watch`. It schedules checks from the driving layer's refresh interval, checks shortly before the next expected timestamp, and switches to the configured retry interval if publication is delayed:

```console
eumetgrab watch \
  --layers msg_fes:rgb_natural \
  --bbox france
```

Configure the scheduling values under `[watch]`:

```toml
[watch]
lead_seconds = 30
retry_seconds = 10
```

The watcher downloads every newly available timestamp and uses the download metadata database to avoid duplicates. Stop it with `Ctrl+C`.
Downloaded images are saved in the directory given by `--output-dir`; the default `eumetview-images/` directory is ignored by Git.

Downloads display a progress bar with transferred bytes and ETA when the server provides a response size. If the size is unknown, the CLI displays an indeterminate spinner instead. The completed transfer reports its average download rate.

Output filenames include a 16-character request hash derived from the ordered layers, timestamp, bounding box, size, format, CRS, and download mode. The hidden `.download_db.metadata` file records those parameters for all present outputs; if a hash collision is detected, the command stops instead of overwriting the existing result. Stale records are cleaned after each download operation.

For a native-resolution product, use `--full-res`. WPS downloads operate on one layer at a time, so exactly one layer must be provided. The WPS service returns a ZIP containing the native-resolution product and an SLD file; `--size` and `--bbox` do not apply in this mode:

```console
eumetgrab download \
  --layers mtg_fd:rgb_geocolour \
  --full-res \
  --format geotiff
```

The WPS URL and polling timeout are configured under `[wps]`. The configured `geotiff` MIME type (`image/geotiff`) is translated to the WPS value `image/tiff`, as required by EUMETView. Full-resolution downloads can be very large; `eumetgrab` submits the request asynchronously, displays the execution status with a five-second next-check countdown, and then downloads the result URL with the generated filename and attachment disposition used by the EUMETView UI. A matching existing result is reused when its recorded file size is unchanged; use `--force` to download it again.

Run `eumetgrab --help`, `eumetgrab download --help`,
`eumetgrab watch --help`, `eumetgrab get-capabilities --help`, or
`eumetgrab capabilities --help` for the complete CLI reference.

### Development mode

When working from a source checkout, prefix the same commands with `cargo run --`, for example `cargo run -- get-capabilities`. This builds and runs the development checkout and is not required for an installed executable.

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
