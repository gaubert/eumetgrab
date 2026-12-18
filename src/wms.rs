use crate::{cog, progress};
use chrono::{DateTime, Duration, FixedOffset, SecondsFormat};
use reqwest::blocking::Client;
use reqwest::header::CONTENT_TYPE;
use roxmltree::Document;
use serde::Serialize;
use std::{
    collections::hash_map::DefaultHasher,
    error::Error,
    fs,
    hash::{Hash, Hasher},
    path::Path,
    time::Duration as StdDuration,
};

#[derive(Debug, Clone, Serialize)]
pub struct LayerInfo {
    pub name: String,
    pub title: String,
    pub time_extent: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Capabilities {
    pub layers: Vec<LayerInfo>,
    pub projections: Vec<String>,
    pub image_formats: Vec<String>,
}

pub fn get_capabilities(
    url: &str,
    version: &str,
    cache_dir: &Path,
    cache_enabled: bool,
    cache_seconds: u64,
) -> Result<Capabilities, Box<dyn Error>> {
    let cache_path = cache_path(url, version, cache_dir);
    let xml = if cache_enabled {
        if let Some(xml) = read_valid_cache(&cache_path, cache_seconds) {
            log::info!("using cached WMS capabilities: {}", cache_path.display());
            xml
        } else {
            fetch_capabilities(url, version, &cache_path, true)?
        }
    } else {
        log::info!("WMS capabilities cache disabled");
        fetch_capabilities(url, version, &cache_path, false)?
    };
    parse_capabilities(&xml)
}

fn fetch_capabilities(
    url: &str,
    version: &str,
    cache_path: &Path,
    write_cache: bool,
) -> Result<String, Box<dyn Error>> {
    log::info!("requesting WMS capabilities from {url}");
    let xml = Client::new()
        .get(url)
        .query(&[
            ("SERVICE", "WMS"),
            ("REQUEST", "GetCapabilities"),
            ("VERSION", version),
        ])
        .send()?
        .error_for_status()?
        .text()?;
    if write_cache {
        if let Some(parent) = cache_path.parent() {
            if let Err(error) = fs::create_dir_all(parent) {
                log::warn!(
                    "could not create capabilities cache directory {}: {error}",
                    parent.display()
                );
            } else if let Err(error) = fs::write(cache_path, &xml) {
                log::warn!(
                    "could not write capabilities cache {}: {error}",
                    cache_path.display()
                );
            } else {
                log::info!("cached WMS capabilities at {}", cache_path.display());
            }
        }
    }
    Ok(xml)
}

fn parse_capabilities(xml: &str) -> Result<Capabilities, Box<dyn Error>> {
    let document = Document::parse(&xml)?;
    let mut result = Vec::new();
    for layer in document
        .descendants()
        .filter(|node| node.has_tag_name("Layer"))
    {
        let name = direct_text(layer, "Name");
        if let Some(name) = name {
            let title = direct_text(layer, "Title").unwrap_or_default();
            let time_extent = layer
                .children()
                .find(|node| {
                    node.has_tag_name("Dimension") && node.attribute("name") == Some("time")
                })
                .and_then(|node| node.text())
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned);
            result.push(LayerInfo {
                name,
                title,
                time_extent,
            });
        }
    }
    result.sort_by(|left, right| left.name.cmp(&right.name));

    let mut projections = document
        .descendants()
        .filter(|node| node.has_tag_name("CRS") || node.has_tag_name("SRS"))
        .filter_map(|node| node.text())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    projections.sort();
    projections.dedup();

    let mut image_formats = document
        .descendants()
        .find(|node| node.has_tag_name("GetMap"))
        .into_iter()
        .flat_map(|node| node.children())
        .filter(|node| node.has_tag_name("Format"))
        .filter_map(|node| node.text())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    image_formats.sort();
    image_formats.dedup();

    Ok(Capabilities {
        layers: result,
        projections,
        image_formats,
    })
}

fn cache_path(url: &str, version: &str, cache_dir: &Path) -> std::path::PathBuf {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    version.hash(&mut hasher);
    cache_dir.join(format!("get-capabilities-{:016x}.xml", hasher.finish()))
}

fn read_valid_cache(path: &Path, max_age_seconds: u64) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    let age = modified.elapsed().ok()?;
    if age > StdDuration::from_secs(max_age_seconds) {
        log::info!("WMS capabilities cache expired: {}", path.display());
        return None;
    }
    fs::read_to_string(path).ok()
}

pub fn download_map(
    url: &str,
    version: &str,
    crs: &str,
    layers: &[String],
    bbox: [f64; 4],
    size: [u32; 2],
    time: &str,
    format: &str,
    output: &Path,
) -> Result<(), Box<dyn Error>> {
    let parameters = [
        ("SERVICE", "WMS".to_owned()),
        ("REQUEST", "GetMap".to_owned()),
        ("VERSION", version.to_owned()),
        ("LAYERS", layers.join(",")),
        ("STYLES", String::new()),
        ("CRS", crs.to_owned()),
        ("BBOX", format_bbox_parameter(version, crs, bbox)),
        ("WIDTH", size[0].to_string()),
        ("HEIGHT", size[1].to_string()),
        ("FORMAT", format.to_owned()),
        ("TRANSPARENT", "true".to_owned()),
        ("tiled", "true".to_owned()),
        ("TIME", time.to_owned()),
    ];
    let response = Client::new()
        .get(url)
        .query(&parameters)
        .send()?
        .error_for_status()?;
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = progress::read_response(response, &format!("Downloading {}", output.display()))?;
    validate_image_response(&bytes, &content_type, format)?;
    if matches!(format, "image/geotiff" | "image/tiff") {
        let image = image::load_from_memory(&bytes)?.to_rgba8();
        cog::write_rgba(output, image.width(), image.height(), image.as_raw())?;
    } else {
        fs::write(output, bytes)?;
    }
    Ok(())
}

/// Formats a CLI-style west,south,east,north bbox for a WMS request.
/// WMS 1.3.0 uses latitude,longitude axis order for EPSG:4326.
pub fn format_bbox_parameter(version: &str, crs: &str, bbox: [f64; 4]) -> String {
    if version == "1.3.0" && crs.eq_ignore_ascii_case("EPSG:4326") {
        format!("{},{},{},{}", bbox[1], bbox[0], bbox[3], bbox[2])
    } else {
        format!("{},{},{},{}", bbox[0], bbox[1], bbox[2], bbox[3])
    }
}

fn validate_image_response(
    bytes: &[u8],
    content_type: &str,
    requested_format: &str,
) -> Result<(), Box<dyn Error>> {
    let content_type = content_type
        .split(';')
        .next()
        .unwrap_or(content_type)
        .trim();
    if content_type.contains("xml") || looks_like_xml(bytes) {
        return Err(format!(
            "EUMETView returned an error instead of an image: {}",
            xml_error_message(bytes)
        )
        .into());
    }

    let valid = match content_type {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
        "image/tiff" | "image/geotiff" => {
            bytes.starts_with(b"II\x2a\x00") || bytes.starts_with(b"MM\x00\x2a")
        }
        "image/svg+xml" => is_svg(bytes),
        _ => match requested_format {
            "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
            "image/tiff" | "image/geotiff" => {
                bytes.starts_with(b"II\x2a\x00") || bytes.starts_with(b"MM\x00\x2a")
            }
            "image/svg+xml" => is_svg(bytes),
            _ => !bytes.is_empty(),
        },
    };
    if !valid {
        return Err(format!(
            "EUMETView returned an invalid image response (content type: '{}')",
            if content_type.is_empty() {
                "unknown"
            } else {
                content_type
            }
        )
        .into());
    }
    Ok(())
}

fn looks_like_xml(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.trim_start().starts_with('<')
}

fn is_svg(bytes: &[u8]) -> bool {
    Document::parse(&String::from_utf8_lossy(bytes))
        .map(|document| document.descendants().any(|node| node.has_tag_name("svg")))
        .unwrap_or(false)
}

fn xml_error_message(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    if let Ok(document) = Document::parse(&text) {
        for tag in ["ServiceException", "ExceptionText", "Exception"] {
            if let Some(message) = document
                .descendants()
                .find(|node| node.has_tag_name(tag))
                .and_then(|node| node.text())
                .map(str::trim)
                .filter(|message| !message.is_empty())
            {
                return message.to_owned();
            }
        }
    }
    "the server returned an XML error response".into()
}

pub fn timestamps_for_extent(
    extent: &str,
    start: &str,
    end: &str,
) -> Result<Vec<String>, Box<dyn Error>> {
    let requested_start = parse_timestamp(start)
        .map_err(|error| format!("invalid --start value '{start}': {error}"))?;
    let requested_end =
        parse_timestamp(end).map_err(|error| format!("invalid --end value '{end}': {error}"))?;
    if requested_start > requested_end {
        return Err("--start must not be later than --end".into());
    }
    if !extent.contains('/') {
        let mut timestamps = extent
            .split(',')
            .map(str::trim)
            .filter_map(|value| {
                parse_timestamp(value)
                    .ok()
                    .map(|timestamp| (timestamp, value.to_owned()))
            })
            .filter(|(timestamp, _)| *timestamp >= requested_start && *timestamp <= requested_end)
            .collect::<Vec<_>>();
        timestamps.sort_by_key(|(timestamp, _)| *timestamp);
        return Ok(timestamps.into_iter().map(|(_, value)| value).collect());
    }
    let parts: Vec<_> = extent.split('/').collect();
    if parts.len() != 3 {
        return Err(format!("unsupported WMS time extent: {extent}").into());
    }
    let mut current = parse_timestamp(parts[0])?;
    let available_end = parse_timestamp(parts[1])?;
    let step = parse_iso_duration(parts[2])?;
    if step <= Duration::zero() {
        return Err("WMS time increment must be positive".into());
    }
    let end = requested_end.min(available_end);
    let mut timestamps = Vec::new();
    while current <= end {
        if current >= requested_start {
            timestamps.push(current.to_rfc3339_opts(SecondsFormat::Secs, true));
        }
        current += step;
    }
    Ok(timestamps)
}

fn parse_timestamp(value: &str) -> Result<DateTime<FixedOffset>, Box<dyn Error>> {
    let normalized = normalize_timestamp(value);
    DateTime::parse_from_rfc3339(&normalized).map_err(|error| {
        format!(
            "expected YYYY-MM-DD or YYYYMMDD with optional time (HH, HHMM, HHMMSS, HH:MM, HHhMM, HHhMMm, or HHhMMmSS), optionally followed by a timezone (normalized value '{normalized}'): {error}"
        )
        .into()
    })
}

pub fn normalize_timestamp(value: &str) -> String {
    let value = value.trim();
    let Some((date, time)) = value.split_once('T') else {
        return format!("{}T00:00:00Z", normalize_date(value));
    };
    let date = normalize_date(date);
    let (clock, timezone) = split_timezone(time);
    let clock = normalize_clock(clock);
    format!("{date}T{clock}{timezone}")
}

pub fn increment_seconds(extent: &str) -> Option<u64> {
    let parts: Vec<_> = extent.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    u64::try_from(parse_iso_duration(parts[2]).ok()?.num_seconds()).ok()
}

fn normalize_date(value: &str) -> String {
    if value.len() == 8 && value.chars().all(|character| character.is_ascii_digit()) {
        format!("{}-{}-{}", &value[..4], &value[4..6], &value[6..8])
    } else {
        value.to_owned()
    }
}

fn split_timezone(value: &str) -> (&str, &str) {
    if value.ends_with('Z') {
        (&value[..value.len() - 1], "Z")
    } else if let Some(index) = value[1..].find(['+', '-']) {
        let index = index + 1;
        (&value[..index], &value[index..])
    } else {
        (value, "Z")
    }
}

fn normalize_clock(value: &str) -> String {
    let clock = value
        .replace(['h', 'H', 'm', 'M', 's', 'S'], ":")
        .trim_end_matches(':')
        .to_owned();
    if clock.chars().all(|character| character.is_ascii_digit()) {
        match clock.len() {
            2 => return format!("{clock}:00:00"),
            4 => return format!("{}:{}:00", &clock[..2], &clock[2..]),
            6 => return format!("{}:{}:{}", &clock[..2], &clock[2..4], &clock[4..]),
            _ => {}
        }
    }
    let components: Vec<_> = clock.split(':').collect();
    match components.len() {
        1 => format!("{}:00:00", components[0]),
        2 => format!("{}:{}:00", components[0], components[1]),
        _ => clock,
    }
}

fn parse_iso_duration(value: &str) -> Result<Duration, Box<dyn Error>> {
    let value = value
        .strip_prefix('P')
        .ok_or("WMS time increment must be an ISO 8601 duration")?;
    let mut in_time = false;
    let mut number = String::new();
    let mut duration = Duration::zero();
    for character in value.chars() {
        if character == 'T' {
            in_time = true;
            continue;
        }
        if character.is_ascii_digit() {
            number.push(character);
            continue;
        }
        if number.is_empty() {
            return Err("invalid ISO 8601 duration".into());
        }
        let amount: i64 = number.parse()?;
        duration = match (character, in_time) {
            ('D', false) => duration + Duration::days(amount),
            ('H', true) => duration + Duration::hours(amount),
            ('M', true) => duration + Duration::minutes(amount),
            ('S', true) => duration + Duration::seconds(amount),
            _ => return Err(format!("unsupported ISO 8601 duration unit: {character}").into()),
        };
        number.clear();
    }
    if !number.is_empty() {
        return Err("invalid ISO 8601 duration".into());
    }
    Ok(duration)
}

fn direct_text<'a, 'input>(node: roxmltree::Node<'a, 'input>, tag: &str) -> Option<String> {
    node.children()
        .find(|child| child.has_tag_name(tag))
        .and_then(|child| child.text())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_epsg4326_axis_order_for_wms_130() {
        assert_eq!(
            format_bbox_parameter("1.3.0", "EPSG:4326", [-10.0, 35.0, 30.0, 60.0]),
            "35,-10,60,30"
        );
    }

    #[test]
    fn keeps_normal_axis_order_for_other_crs() {
        assert_eq!(
            format_bbox_parameter("1.3.0", "EPSG:3857", [-10.0, 35.0, 30.0, 60.0]),
            "-10,35,30,60"
        );
    }

    #[test]
    fn rejects_xml_service_errors() {
        let response = br#"<?xml version="1.0"?><ServiceExceptionReport><ServiceException>Invalid TIME value</ServiceException></ServiceExceptionReport>"#;
        let error = validate_image_response(response, "text/xml", "image/png").unwrap_err();
        assert!(error.to_string().contains("Invalid TIME value"));
    }

    #[test]
    fn normalizes_short_utc_timestamps() {
        assert_eq!(normalize_timestamp("2026-10-05"), "2026-10-05T00:00:00Z");
        assert_eq!(normalize_timestamp("2026-10-05T10"), "2026-10-05T10:00:00Z");
        assert_eq!(
            normalize_timestamp("2026-10-05T1030"),
            "2026-10-05T10:30:00Z"
        );
        assert_eq!(
            normalize_timestamp("2026-10-05T10:30"),
            "2026-10-05T10:30:00Z"
        );
        assert_eq!(
            normalize_timestamp("2026-10-05T10:30:00Z"),
            "2026-10-05T10:30:00Z"
        );
        assert_eq!(normalize_timestamp("20261005"), "2026-10-05T00:00:00Z");
        assert_eq!(
            normalize_timestamp("20261005T16h00"),
            "2026-10-05T16:00:00Z"
        );
        assert_eq!(
            normalize_timestamp("20261005T16h00m"),
            "2026-10-05T16:00:00Z"
        );
        assert_eq!(
            normalize_timestamp("20261005T16h00m00"),
            "2026-10-05T16:00:00Z"
        );
        assert_eq!(
            normalize_timestamp("20261005T160000"),
            "2026-10-05T16:00:00Z"
        );
    }

    #[test]
    fn accepts_png_signature() {
        let response = b"\x89PNG\r\n\x1a\nimage-data";
        assert!(validate_image_response(response, "image/png", "image/png").is_ok());
    }

    #[test]
    fn rejects_invalid_png_signature() {
        let error = validate_image_response(b"not-an-image", "image/png", "image/png").unwrap_err();
        assert!(error.to_string().contains("invalid image response"));
    }
}
