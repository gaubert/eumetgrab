# eumetgrab architecture

## Purpose

`eumetgrab` is a cross-platform Rust command-line client for EUMETView WMS. It discovers available layers and their temporal metadata, then downloads map images for a selected set of layers and a requested geographic and temporal range.

## User-facing structure

The CLI has two subcommands:

- `eumetgrab get-capabilities` queries WMS GetCapabilities and displays available layers. `capabilities` remains an alias.
- `eumetgrab download` accepts the layer stack, driving layer, time range, image size, bounding box, and output directory.
- `eumetgrab watch` continuously retrieves newly available WMS images using the driving layer's refresh interval.

Layers are supplied in rendering order, from top to bottom. The driving layer defaults to the first layer and determines the timestamps to retrieve.

## Source layout

```text
src/
├── main.rs    CLI definition, command dispatch, validation, application startup
├── config.rs  Per-user TOML configuration and platform-specific config paths
├── progress.rs Shared byte progress bars for response downloads
├── wms.rs     HTTP requests and WMS capabilities parsing
├── mosaic.rs  Parallel WMS tile fetching and raster mosaic assembly
├── wps.rs     Asynchronous native-resolution WPS downloads
└── table.rs   Human-readable capabilities table formatting
```

### `main.rs`

Defines the Clap command model and dispatches commands. It loads configuration before executing a command, validates layer relationships such as `--driving-layer` being present in `--layers`, and reports application errors to stderr.

The command layer should remain responsible for orchestration and validation, not XML parsing, HTTP details, or terminal formatting.

### `config.rs`

Loads a TOML configuration file from the operating system's user configuration directory:

- Linux: `$XDG_CONFIG_HOME/eumetgrab/config.toml` or `~/.config/eumetgrab/config.toml`
- Windows: `%APPDATA%\\eumetgrab\\config.toml`
- macOS: the platform configuration directory returned by the `dirs` crate

If the file does not exist, it is created with the public EUMETView WMS endpoint. `--config` can override the default path.

The configuration contains service-level WMS settings:

```toml
[wms]
get_capabilities_url = "https://view.eumetsat.int/geoserver/ows"
get_map_url = "https://view.eumetsat.int/geoserver/wms"
version = "1.3.0"
crs = "EPSG:4326"
enable_getcapabilities_cache = true
getcapabilities_cache_seconds = 60
getcapabilities_cache_dir = "/tmp/eumetgrab"

[wms.formats]
jpeg = "image/jpeg"
geotiff = "image/geotiff"
png = "image/png"
svg = "image/svg+xml"
```

The CLI exposes the default format names `jpeg`, `geotiff`, `png`, and `svg`. The mapping is configuration-driven: adding another safe format key and MIME value enables that key through `--format`. Configured values are passed unchanged as the OGC WMS `FORMAT` parameter.

Native-resolution downloads use the configured WPS service:

```toml
[wps]
url = "https://view.eumetsat.int/geoserver/wps"
timeout_seconds = 1800

[download]
max_retries = 3
backoff_increment_seconds = 10
# metadata_dir = "/tmp/eumetgrab-download-metadata"
```

`Config` also contains named `bbox_regions`, with approximate `[MINX, MINY, MAXX, MAXY]` WGS84 extents for the 30 EUMETSAT member states. `main.rs` resolves a case-insensitive region name before falling back to parsing a numeric WMS bbox.

Optional tile mosaics use configured projection-specific WMS tile grids:

```toml
[wms.tile_grids."EPSG:900003"]
extent = [-5440000.0, -5440000.0, 5440000.0, 5440000.0]
origin = [-5440000.0, -5440000.0]
initial_resolution = 21250.0
tile_size = 512
max_level = 5
native_level = 5
max_width = 16384
max_height = 16384
```

The grid is deliberately data-driven. Adding another projection or service
requires configuration rather than a new code path. `native_level` is the
default practical level; `max_level` prevents requests beyond the configured
tile matrix. `max_width` and `max_height` prevent accidentally allocating an
unbounded full-disk raster.

`download.mosaic_storage` selects the assembly backend. `memory` uses an
in-memory raster and supports all configured raster output formats. `disk`
uses a memory-mapped temporary RGBA raster under the request directory and
supports PNG and GeoTIFF output, keeping the large assembled pixel buffer off
the process heap.

### `wms.rs`

Owns communication with the WMS service. It should provide small, testable operations for:

1. Building and sending GetCapabilities requests.
2. Parsing and alphabetizing layer names, titles, and time dimensions.
3. Collecting offered CRS/projection identifiers.
4. Collecting offered GetMap image formats.
5. Expanding a driving-layer time extent into individual timestamps.
6. Building and sending GetMap requests.

GetMap responses are validated before they are written. Known image formats are checked using their file signatures, while XML responses are treated as service errors; WMS `ServiceException`/`ExceptionText` content is extracted and returned to the command line.

The HTTP client uses `reqwest` with Rustls so the executable does not depend on a separately installed OpenSSL runtime.

### `progress.rs`

Streams HTTP responses in chunks while updating an `indicatif` progress bar. It supports both known response lengths, which show bytes and ETA, and unknown lengths, which use a looping bar with downloaded bytes and the current rate. WMS responses are collected for validation before being saved; WPS ZIP responses are streamed directly to disk. Tile mosaics use a separate tile-count progress bar and aggregate the downloaded tile bytes to display their transfer rate.

### `table.rs`

Converts parsed capability metadata into a terminal table. It is intentionally separate from WMS parsing and CLI code. The formatter:

- Keeps complete layer identifiers visible.
- Groups static layers under a `Basemaps` section.
- Adapts the title column to the terminal width.
- Uses Unicode display width rather than byte length.
- Keeps JSON output available for complete, machine-readable metadata.

## Capabilities flow

```text
CLI
 │
 ▼
Config loader ──► WMS URL/version/CRS
 │
 ▼
WMS GetCapabilities
 │
 ▼
XML parser ──► LayerInfo records
 │                    │
 ├── JSON formatter   └── terminal table formatter
```

`Capabilities` is the boundary between the network/XML layer and presentation. It contains alphabetized `LayerInfo` records plus the service's offered projections and image formats. This keeps changes to the WMS document format isolated from the CLI output.

## Download flow

The download pipeline is:

```text
GetCapabilities
      │
      ▼
Find driving layer and its time dimension
      │
      ▼
Select the latest timestamp, or expand the driving layer's time extent between `--start` and `--end`
      │
      ▼
Issue one GetMap request per selected timestamp
      │
      ▼
Save the returned image in --output-dir
```

Each GetMap request should use the complete ordered layer list, the configured CRS, the WMS bounding box, the requested image dimensions, and the driving-layer timestamp.

The watch pipeline reuses the same download operation. It compares the latest advertised driving-layer timestamp with the last processed timestamp, waits until shortly before the next expected interval, and uses a shorter retry delay when the service has not published the expected image yet.

WMS GetMap requests include `tiled=true` and use the dedicated `/geoserver/wms` endpoint so compatible requests can be served from EUMETView's tile cache. GetCapabilities continues to use `/geoserver/ows`.

`download --tile-mosaic` takes the same WMS endpoint and assembles the
configured 512×512 tile grid with parallel requests. It is intentionally
separate from both the ordinary bounded GetMap path and the asynchronous WPS
path, making it easy to remove or extend independently. It supports raster
PNG, JPEG, and GeoTIFF outputs. GeoTIFF output uses a shared COG writer with
256×256 tiles, Deflate compression, and internal overviews. SVG remains a
single vector response and is not assembled as a tile mosaic. Each tile uses
the configured download retry count and linear backoff before the mosaic is
failed. Intermediate
tile responses are written under
`<output-dir>/temp-imgs/<request-hash>/`, consumed during assembly, and removed
by a cleanup guard on both success and failure.

### `wps.rs`

`wps.rs` implements the native-resolution path used by `download --full-res`:

1. Submit `gs:Download` with one layer, a CQL time filter, `image/tiff`, and the UI-compatible `compression=auto` parameter.
2. Read the asynchronous `statusLocation` from the WPS response.
3. Poll `GetExecutionStatus` every five seconds until the process succeeds or fails, showing the latest execution status and a dynamic countdown to the next check.
4. Read the result reference and request it with `filename` and `content-disposition=attachment` query parameters.
5. Stream the ZIP to the output directory.

No `targetSizeX` or `targetSizeY` values are sent, which leaves the product at its native resolution. WPS downloads are intentionally limited to one layer because `gs:Download` accepts a single `layerName`; WMS remains responsible for composited multi-layer images and explicit bounding boxes.

The command-level retry wrapper applies to both WMS and WPS downloads. It makes `max_retries` additional attempts after the initial request and sleeps for `backoff_increment_seconds * retry_number` between attempts.

The default output directory is `./eumetview-images/`, which is ignored by Git. Output filenames are deterministic and include the layer and timestamp; full-resolution WPS outputs additionally use the `fullres.zip` suffix.

Each output also contains a 16-character SHA-256-derived request hash. The hidden `.download_db.metadata` file stores the canonical request parameters and recorded file size for all present outputs, allowing the downloader to detect an unlikely hash collision and verify an existing result before skipping it. Stale records are removed after each download operation.

## Portability and releases

The release workflow in `.github/workflows/release.yml` builds:

- Linux x86_64 using a static musl target
- Windows x86_64 using a statically linked MSVC CRT
- macOS x86_64
- macOS arm64

Release artifacts are packaged per operating system and architecture. Users download the artifact matching their platform and run the executable without installing Rust or OpenSSL.

The CI workflow in `.github/workflows/ci.yml` runs the same `cargo test --locked` suite and release build on Ubuntu, macOS, and Windows for pushes to `main`, pull requests, and version tags.

## Extension points

Future changes should preferably extend these boundaries:

- Add CLI options and validation in `main.rs`.
- Add service behavior in `wms.rs`.
- Add configuration fields and defaults in `config.rs`.
- Add terminal or machine-readable presentation in separate formatter modules.
- Add integration tests around recorded WMS capabilities documents and mock GetMap responses.
