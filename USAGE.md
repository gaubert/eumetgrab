# eumetgrab usage guide

This page contains practical examples for the installed `eumetgrab`
executable. If it is not on your `PATH`, replace `eumetgrab` below with its
path, such as `./eumetgrab`.

## Contents

- [Inspect capabilities](#inspect-capabilities)
- [Download the latest image](#download-the-latest-image)
- [Download several layers and a time range](#download-several-layers-and-a-time-range)
- [Continuously download new imagery](#continuously-download-new-imagery)
- [Download native/full resolution with WPS](#download-nativefull-resolution-with-wps)
- [WMS tile mosaic](#wms-tile-mosaic)
- [Useful options](#useful-options)

## Inspect capabilities

Display the available dynamic layers and basemaps:

```console
eumetgrab get-capabilities
```

`capabilities` is also accepted as a compatibility alias:

```console
eumetgrab capabilities
```

Inspect selected layers in detail. The output includes the time range,
refresh increment, supported projections, and configured image formats:

```console
eumetgrab get-capabilities \
  --layers msg_fes:ir039,msg_fes:rgb_natural
```

For scripts, request JSON output:

```console
eumetgrab get-capabilities --format json > capabilities.json
```

The capabilities document is cached for 60 seconds by default. See
[Configuration and caching](README.md#configuration-and-caching) to change or
disable this behavior.

## Download the latest image

With only a layer, `download` requests its latest available image and saves a
1024×768 PNG in `./eumetview-images`:

```console
eumetgrab download --layers msg_fes:ir039
```

Customize dimensions, output directory, format, and WMS bounding box:

```console
eumetgrab download \
  --layers msg_fes:rgb_natural \
  --size 1920x1080 \
  --bbox 45,11.25,56.25,22.5 \
  --format jpeg \
  --output-dir ./images
```

The bounding box uses WMS order: `MINX,MINY,MAXX,MAXY`. Named configured
regions can be used instead of numeric coordinates:

```console
eumetgrab download \
  --layers msg_fes:rgb_natural \
  --bbox france
```

The default configuration contains approximate rectangular regions for the
EUMETSAT member states. Region names are case-insensitive, and numeric boxes
remain available for any area.

## Download several layers and a time range

Layers are comma-separated and rendered from top to bottom. The first layer is
the default driving layer, so its available timestamps determine the number of
images requested. A different layer can be selected explicitly:

```console
eumetgrab download \
  --layers msg_fes:rgb_natural,msg_fes:ir108,msg_fes:ir039 \
  --driving-layer msg_fes:rgb_natural \
  --start 2026-12-15T10:00 \
  --end 2026-12-15T12:00 \
  --bbox france \
  --size 1024x768
```

If only `--start` is provided, the range ends at the current UTC time. If
neither `--start` nor `--end` is provided, only the latest image is requested.
Accepted timestamp forms include `20261215T100000`, `2026-12-15T10h00`, and
`20261215`; a date without a time starts at `00:00:00` UTC.

The command reports the selected time range, expected image count, progress,
transfer rate, and final number downloaded. Existing matching files are
reused; use `--force` to download them again.

For `--tile-mosaic`, the progress bar counts completed WMS tiles and shows the
aggregate transfer rate. The completed mosaic reports the total tile count,
elapsed time, and average tile transfer rate.

## Continuously download new imagery

`watch` runs continuously and checks for newly published WMS images. Its
polling is based on the driving layer's refresh interval, so a 10-minute
product is not polled every few seconds:

```console
eumetgrab watch \
  --layers msg_fes:rgb_natural \
  --bbox france \
  --size 1920x1080 \
  --format jpeg \
  --output-dir ./eumetview-images
```

Use `--start` to define the first timestamp to consider. Stop watch mode with
`Ctrl+C`:

```console
eumetgrab watch \
  --layers msg_fes:rgb_natural,msg_fes:ir108 \
  --driving-layer msg_fes:rgb_natural \
  --start 2026-12-15T00:00 \
  --bbox france
```

The scheduling values can be adjusted in the configuration:

```toml
[watch]
lead_seconds = 30
retry_seconds = 10
```

Watch mode supports WMS downloads only. It does not accept `--end` or
`--full-res`; full-resolution products are submitted as individual WPS jobs.

Normal WMS downloads use the configured CRS, which defaults to native GEOS
(`EPSG:900003`). Override it for one request with `--crs` or its
`--projection` alias, for example `--crs EPSG:4326`. The bounding box must be
expressed in the selected CRS. `--tile-projection` is separate and applies only
to `--tile-mosaic`; it requires a corresponding `[wms.tile_grids]` entry.

## Download native/full resolution with WPS

Use `--full-res` when a WMS image with a selected `--size` is not sufficient
and the native-resolution product is required. This submits EUMETView's
asynchronous WPS `gs:Download` process and downloads the resulting ZIP archive.
Exactly one layer must be supplied; `--size` and `--bbox` do not apply:

```console
eumetgrab download \
  --layers mtg_fd:rgb_geocolour \
  --full-res \
  --format geotiff \
  --output-dir ./full-resolution
```

To request one particular timestamp, use a period whose start and end are the
same:

```console
eumetgrab download \
  --layers msg_fes:ir039 \
  --full-res \
  --format geotiff \
  --start 2026-12-15T16:00 \
  --end 2026-12-15T16:00
```

The command displays WPS states such as `ProcessAccepted`, `ProcessStarted`
with a percentage when available, and `ProcessSucceeded` or `ProcessFailed`.
It also shows the countdown to the next status check, followed by a progress
bar and transfer rate for the result archive.

Full-resolution results may be large and can take time to prepare. The
download cache prevents a matching ZIP from being downloaded again unless
`--force` is used.

## WMS tile mosaic

As an optional alternative to WPS, `--tile-mosaic` requests the image as a
mosaic of the cached 512×512 WMS tiles used by the EUMETView viewer. It uses
the configured `geoserver/wms` endpoint with `tiled=true`, not the internal
GeoWebCache URL. The mode is generic: layers and tile grids are supplied by
configuration, so additional projections can be added without changing the
code.

For the FCI GeoColour full disk, use the geostationary projection grid:

```console
eumetgrab download \
  --layers mtg_fd:rgb_geocolour \
  --tile-mosaic \
  --tile-projection EPSG:900003 \
  --format png \
  --start 2026-12-16T16:50 \
  --end 2026-12-16T16:50 \
  --output-dir ./tile-mosaics
```

The configured `native_level` is used by default. `--tile-level` can override
it for testing or for a different source. Higher levels request smaller map
units per pixel, but the deepest level is not necessarily native satellite
resolution: it can substantially oversample the source and create an
impractically large full-disk image. The default geostationary grid uses level
5 and produces a `16384×16384` mosaic. Level 6 and above are rejected by the
default tile-grid configuration. The maximum width, height, and level can be
changed in the tile-grid configuration. Tile-mosaic downloads do not use the
configured retry count because an invalid mosaic size is a deterministic local
error.

Tile mosaics currently support configured PNG, JPEG, and GeoTIFF output. GeoTIFF
outputs from WMS and tile mosaics use the shared COG writer with 256×256 tiles,
Deflate compression, and internal overviews. SVG
is rejected because it cannot be assembled as a raster tile mosaic. The normal
download cache and `--force` behavior apply. During assembly, intermediate
tiles are stored temporarily in `<output-dir>/temp-imgs/<request-hash>/` so
large tile sets do not require all downloaded tile responses to remain in
memory. The request directory is removed automatically after success or
failure; only the final image and metadata remain. To retain the tiles, set
`keep_temp_images = true` in the `[download]` section of the configuration.
Set `mosaic_storage = "disk"` there to use a disk-backed raster and reduce
RAM usage for large mosaics. Disk mode currently supports PNG and GeoTIFF;
the default `mosaic_storage = "memory"` supports all raster formats supported
by the tile-mosaic mode.

## Useful options

Show all command-line options:

```console
eumetgrab --help
eumetgrab download --help
eumetgrab watch --help
eumetgrab get-capabilities --help
```

Use an alternate configuration file with:

```console
eumetgrab --config /path/to/config.toml get-capabilities
```

When working from a source checkout, use `cargo run --` before the same
commands. That is development mode; installed users should invoke
`eumetgrab` directly.
