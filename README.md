# eumetgrab

Command-line Rust client for downloading images from EUMETView.

## Contents

- [Installation](#installation)
- [Configuration and caching](#configuration-and-caching)
- [Usage guide](USAGE.md)
- [Portable executables](#portable-executables)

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

## Configuration and caching

The CLI supports WMS capabilities queries, WMS image downloads, and
native-resolution downloads through EUMETView WPS.

On the first run, `eumetgrab` creates the parent directory and a complete
default configuration file. The file contains the EUMETView WMS and WPS URLs,
the WMS version and CRS, the enabled image-format mappings, download retry
settings, watch-mode timing, and the named bounding-box regions. The default
locations are:

- Linux: `${XDG_CONFIG_HOME:-~/.config}/eumetgrab/config.toml`
- macOS: `~/Library/Application Support/eumetgrab/config.toml`
- Windows: `%APPDATA%\\eumetgrab\\config.toml`

The generated file already contains the public EUMETView endpoints, so no
manual URL setup is required for the standard service. A custom file can be
selected with `--config PATH`; if that path does not exist, it is created with
the same defaults. The main service and format settings look like this:

```toml
[wms]
get_capabilities_url = "https://view.eumetsat.int/geoserver/ows"
get_map_url = "https://view.eumetsat.int/geoserver/wms"
version = "1.3.0"
crs = "EPSG:900003"

[wms.formats]
jpeg = "image/jpeg"
geotiff = "image/geotiff"
png = "image/png"
svg = "image/svg+xml"
```

The format names on the left are used with `--format`; the MIME types on the
right are sent in the OGC WMS/WPS request. Add a new mapping under
`[wms.formats]` before using a new format name. The complete generated example,
including all region definitions, is also available in
[`config.example.toml`](config.example.toml).

### GetCapabilities cache

GetCapabilities is the large XML document describing layers, time ranges,
projections, and formats. To avoid downloading and parsing it for every
command, eumetgrab stores it locally. The cache filename is derived from the
capabilities URL and WMS version, so different services get separate cache
files. A cached response is used only while it is younger than
`getcapabilities_cache_seconds`; otherwise a fresh response is requested and
the cache is replaced.

It is enabled for 60 seconds by default. The cache directory defaults to the
platform temporary directory followed by `eumetgrab` (for example
`/tmp/eumetgrab` on Linux):

```toml
[wms]
enable_getcapabilities_cache = true
getcapabilities_cache_seconds = 60
getcapabilities_cache_dir = "/tmp/eumetgrab"
```

To force a fresh capabilities request every time, disable it:

```toml
[wms]
enable_getcapabilities_cache = false
```

The cache is only an optimization. If it cannot be read or written, the
service is queried again; it does not affect the downloaded image files.

### Download cache and metadata

Downloaded images and full-resolution ZIP archives are cached in the output
directory. The hidden file `.download_db.metadata` records the request hash,
request parameters, output filename, and file size. Before downloading,
eumetgrab checks that the output file exists, its recorded request is the same,
and its current size matches the recorded size. Matching files are skipped.
Use `--force` to bypass this check and download again.

The metadata file is stored in the output directory by default. Its location
can be changed in the configuration, without a command-line option:

```toml
[download]
metadata_dir = "/var/tmp/eumetgrab-metadata"
```

This metadata cache is separate from the GetCapabilities XML cache. Removing
`.download_db.metadata` does not remove image files, but eumetgrab will no
longer be able to verify them as cached downloads until they are registered
again. Removing the image file itself causes it to be downloaded again.

Download retries are configured separately:

```toml
[download]
max_retries = 3
backoff_increment_seconds = 10
keep_temp_images = false
mosaic_storage = "memory"
# metadata_dir = "/tmp/eumetgrab-download-metadata"
```

After the first failure, retries wait 10 seconds, then 20 seconds, then 30 seconds. The same settings apply independently to each tile in a tile mosaic. Set `max_retries = 0` to disable retries. The hidden `.download_db.metadata` file is stored in the output directory by default; set `metadata_dir` in the configuration file to store it elsewhere.

For tile mosaics, intermediate tiles are deleted after assembly by default. Set
`keep_temp_images = true` under `[download]` to retain them in
`<output-dir>/temp-imgs/<request-hash>/` for inspection or troubleshooting.
Set `mosaic_storage = "disk"` to use a disk-backed raster instead of keeping
the complete assembled raster in memory. Disk mode currently supports PNG and
GeoTIFF output.

For an optional WMS tile-mosaic mode, configure a tile grid under
`[wms.tile_grids."PROJECTION"]`. The default configuration includes the three
EUMETView geostationary grids (`EPSG:900003`, `EPSG:900004`, and
`EPSG:900005`). This mode uses the public `geoserver/wms` endpoint with
`tiled=true`; it does not call the internal GeoWebCache endpoint directly.
See the [usage guide](USAGE.md#wms-tile-mosaic) for an example.

Use `--config PATH` to select another configuration file.

## Usage guide

The detailed command examples are maintained on the dedicated
[Usage guide](USAGE.md), covering capabilities inspection, WMS downloads,
named regions, time ranges, continuous watch mode, and full-resolution WPS
downloads.

The examples below assume that the release executable has been installed in a
directory on `PATH`. If it has not, replace `eumetgrab` with the path to the
executable, for example `./eumetgrab`.

### Inspect capabilities

Request the service capabilities and display the available dynamic layers and
basemaps:

```console
eumetgrab get-capabilities
```

The command is also available as the compatibility alias `capabilities`:

```console
eumetgrab capabilities
```

To inspect only selected layers, pass a comma-separated list. This produces a
detailed view including the time range, refresh increment, supported
projections, and configured image formats:

```console
eumetgrab get-capabilities \
  --layers msg_fes:ir039,msg_fes:rgb_natural
```

JSON output is useful for scripts and automation:

```console
eumetgrab get-capabilities --format json > capabilities.json
```

Capabilities are cached for the configured cache lifetime (60 seconds by
default). Use `enable_getcapabilities_cache = false` in the configuration when
you need to force a fresh request.

### Download the latest image

With only a layer, `download` requests its latest available image and saves it
as a PNG in `./eumetview-images`:

```console
eumetgrab download --layers msg_fes:ir039
```

Specify the image dimensions, output directory, format, and a WMS bounding box:

```console
eumetgrab download \
  --layers msg_fes:rgb_natural \
  --size 1920x1080 \
  --bbox 45,11.25,56.25,22.5 \
  --format jpeg \
  --output-dir ./images
```

The bounding box uses standard WMS order: `MINX,MINY,MAXX,MAXY`. A named
configured region can be used instead of numeric coordinates. For example:

```console
eumetgrab download \
  --layers msg_fes:rgb_natural \
  --bbox france
```

The configuration contains approximate rectangular regions for the EUMETSAT
member states. Region names are case-insensitive; numeric WMS bounding boxes
remain available for any area.

### Download several layers and a time range

Layers are comma-separated and rendered from top to bottom. The first layer is
the default driving layer, so its available timestamps determine how many
images are requested:

```console
eumetgrab download \
  --layers msg_fes:rgb_natural,msg_fes:ir108,msg_fes:ir039 \
  --driving-layer msg_fes:rgb_natural \
  --start 2026-12-15T10:00 \
  --end 2026-12-15T12:00 \
  --bbox france \
  --size 1024x768
```

If only `--start` is provided, downloading continues through the current UTC
time. If neither `--start` nor `--end` is provided, only the latest image is
requested. The timestamp parser accepts compact forms such as
`20261215T100000`, `2026-12-15T10h00`, and `20261215`; a date without a time
starts at `00:00:00` UTC.

Existing files are reused when their recorded request and file size match. Use
`--force` to download them again. The command reports the selected time range,
expected image count, progress, transfer rate, and the final number downloaded.

### Continuously download new imagery

`watch` keeps running and checks for newly published WMS images. Its polling is
based on the driving layer's refresh interval, so a 10-minute product is not
polled every few seconds. It downloads each newly available timestamp and
skips files already recorded in the download metadata database:

```console
eumetgrab watch \
  --layers msg_fes:rgb_natural \
  --bbox france \
  --size 1920x1080 \
  --format jpeg \
  --output-dir ./eumetview-images
```

Use `--start` to define the first timestamp to consider, then let watch mode
continue indefinitely until `Ctrl+C`:

```console
eumetgrab watch \
  --layers msg_fes:rgb_natural,msg_fes:ir108 \
  --driving-layer msg_fes:rgb_natural \
  --start 2026-12-15T00:00 \
  --bbox france
```

The lead time and fallback retry interval are configurable:

```toml
[watch]
lead_seconds = 30
retry_seconds = 10
```

Watch mode currently supports WMS downloads. It does not accept `--end` and
does not support `--full-res`, because full-resolution products are submitted
as individual asynchronous WPS jobs.

### Download native/full resolution with WPS

Use `--full-res` when the WMS `--size` image is not sufficient and the native
product is required. This submits EUMETView's asynchronous WPS
`gs:Download` process and downloads the resulting ZIP archive. Exactly one
layer must be supplied; `--size` and `--bbox` do not apply:

```console
eumetgrab download \
  --layers mtg_fd:rgb_geocolour \
  --full-res \
  --format geotiff \
  --output-dir ./full-resolution
```

To request a particular timestamp, provide a period containing that timestamp:

```console
eumetgrab download \
  --layers msg_fes:ir039 \
  --full-res \
  --format geotiff \
  --start 2026-12-15T16:00 \
  --end 2026-12-15T16:00
```

The command shows the WPS execution status (`ProcessAccepted`,
`ProcessStarted` with percentage when available, and `ProcessSucceeded` or
`ProcessFailed`), the countdown until the next status check, and a progress
bar plus transfer rate for the result archive. Full-resolution results may be
large and can take longer because EUMETView must prepare the product before it
can be downloaded. The same metadata-based cache prevents a matching ZIP from
being downloaded again unless `--force` is used.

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

Downloads display a progress bar with transferred bytes and ETA when the server provides a response size. If the size is unknown, the CLI displays a looping progress bar with downloaded bytes and the current transfer rate. The completed transfer reports its average download rate.

Tile mosaics display a separate tile progress bar with the number of completed
tiles and the aggregate tile transfer rate. On completion, the command reports
the number of tiles downloaded, elapsed seconds, and average transfer rate.

Output filenames include a 16-character request hash derived from the ordered layers, timestamp, bounding box, size, format, CRS, and download mode. The hidden `.download_db.metadata` file records those parameters for all present outputs; if a hash collision is detected, the command stops instead of overwriting the existing result. Stale records are cleaned after each download operation.

For a native-resolution product, use `--full-res`. WPS downloads operate on one layer at a time, so exactly one layer must be provided. The WPS service returns a ZIP containing the native-resolution product and an SLD file; `--size` and `--bbox` do not apply in this mode. Standalone GeoTIFF files produced by WMS and tile-mosaic downloads are tiled, Deflate-compressed Cloud Optimized GeoTIFFs with internal overviews; the WPS result remains the service-provided ZIP archive:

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
