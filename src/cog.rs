use geotiff_writer::{CogBuilder, Compression, GeoTiffBuilder, Resampling};
use ndarray::ArrayView3;
use std::{error::Error, path::Path};

/// Writes a tiled, compressed Cloud Optimized GeoTIFF with internal overviews.
pub fn write_rgba(
    path: &Path,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), Box<dyn Error>> {
    let expected = usize::try_from(width)?
        .checked_mul(usize::try_from(height)?)
        .and_then(|size| size.checked_mul(4))
        .ok_or("COG dimensions are too large")?;
    if pixels.len() != expected {
        return Err(format!(
            "COG pixel buffer has {} bytes; expected {expected}",
            pixels.len()
        )
        .into());
    }
    let data = ArrayView3::from_shape(
        (usize::try_from(height)?, usize::try_from(width)?, 4),
        pixels,
    )?;
    let overview_levels = [2_u32, 4, 8]
        .into_iter()
        .filter(|level| width / level >= 256 && height / level >= 256)
        .collect();
    CogBuilder::new(
        GeoTiffBuilder::new(width, height)
            .bands(4)
            .tile_size(256, 256)
            .compression(Compression::Deflate),
    )
    .overview_levels(overview_levels)
    .resampling(Resampling::Average)
    .write_3d(path, data)?;
    Ok(())
}
