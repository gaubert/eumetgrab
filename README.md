# eumetgrab

Command-line Rust client for downloading images from EUMETView.

## Current status

The initial CLI accepts the parameters needed to construct an EUMETView image request. The network download implementation will be added once the target EUMETView endpoint and authentication/request format are confirmed.

## Usage

```console
cargo run -- \
  --layers base-map,roads,labels \
  --driving-layer roads \
  --start 2026-01-01T00:00:00Z \
  --end 2026-01-01T01:00:00Z \
  --size 1920x1080 \
  --bbox -10.0,35.0,30.0,60.0 \
  --output-dir ./images
```

Layers are comma-separated and listed from top to bottom; the first layer is rendered above the others.
The bounding box uses WMS order: `MINX,MINY,MAXX,MAXY` in decimal degrees.
The driving layer determines the available timestamps and therefore the number of images downloaded. If omitted, the first layer is used. Its temporal increment is discovered from the service and displayed in both human-readable and ISO 8601 form, for example `every 10 min (PT10M)`.
Downloaded images will be saved in the directory given by `--output-dir`.
