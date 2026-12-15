# eumetgrab

Command-line Rust client for downloading images from EUMETView.

## Current status

The initial CLI accepts the parameters needed to construct an EUMETView image request. The network download implementation will be added once the target EUMETView endpoint and authentication/request format are confirmed.

## Usage

```console
cargo run -- \
  --layers base-map roads labels \
  --start 2026-01-01T00:00:00Z \
  --end 2026-01-01T01:00:00Z \
  --size 1920x1080 \
  --bbox -10.0,35.0,30.0,60.0 \
  --output-dir ./images
```

The bounding box is specified as `WEST,SOUTH,EAST,NORTH` in decimal degrees.
Layers are listed from top to bottom; the first layer is rendered above the others.
Downloaded images will be saved in the directory given by `--output-dir`.
