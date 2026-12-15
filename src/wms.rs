use chrono::{DateTime, Duration, FixedOffset, SecondsFormat};
use reqwest::blocking::Client;
use roxmltree::Document;
use serde::Serialize;
use std::{error::Error, fs, path::Path};

#[derive(Debug, Clone, Serialize)]
pub struct LayerInfo { pub name: String, pub title: String, pub time_extent: Option<String> }

#[derive(Debug, Clone, Serialize)]
pub struct Capabilities {
    pub layers: Vec<LayerInfo>,
    pub projections: Vec<String>,
    pub image_formats: Vec<String>,
}

pub fn get_capabilities(url: &str, version: &str) -> Result<Capabilities, Box<dyn Error>> {
    let xml = Client::new().get(url)
        .query(&[("SERVICE", "WMS"), ("REQUEST", "GetCapabilities"), ("VERSION", version)])
        .send()?.error_for_status()?.text()?;
    let document = Document::parse(&xml)?;
    let mut result = Vec::new();
    for layer in document.descendants().filter(|node| node.has_tag_name("Layer")) {
        let name = direct_text(layer, "Name");
        if let Some(name) = name {
            let title = direct_text(layer, "Title").unwrap_or_default();
            let time_extent = layer.children()
                .find(|node| node.has_tag_name("Dimension") && node.attribute("name") == Some("time"))
                .and_then(|node| node.text()).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
            result.push(LayerInfo { name, title, time_extent });
        }
    }
    result.sort_by(|left, right| left.name.cmp(&right.name));

    let mut projections = document.descendants()
        .filter(|node| node.has_tag_name("CRS") || node.has_tag_name("SRS"))
        .filter_map(|node| node.text()).map(str::trim).filter(|value| !value.is_empty())
        .map(str::to_owned).collect::<Vec<_>>();
    projections.sort();
    projections.dedup();

    let mut image_formats = document.descendants()
        .find(|node| node.has_tag_name("GetMap"))
        .into_iter().flat_map(|node| node.children())
        .filter(|node| node.has_tag_name("Format"))
        .filter_map(|node| node.text()).map(str::trim).filter(|value| !value.is_empty())
        .map(str::to_owned).collect::<Vec<_>>();
    image_formats.sort();
    image_formats.dedup();

    Ok(Capabilities { layers: result, projections, image_formats })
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
        ("BBOX", format!("{},{},{},{}", bbox[0], bbox[1], bbox[2], bbox[3])),
        ("WIDTH", size[0].to_string()),
        ("HEIGHT", size[1].to_string()),
        ("FORMAT", format.to_owned()),
        ("TRANSPARENT", "TRUE".to_owned()),
        ("TIME", time.to_owned()),
    ];
    let response = Client::new().get(url).query(&parameters).send()?.error_for_status()?;
    fs::write(output, response.bytes()?)?;
    Ok(())
}

pub fn timestamps_for_extent(extent: &str, start: &str, end: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let requested_start = parse_timestamp(start)?;
    let requested_end = parse_timestamp(end)?;
    if requested_start > requested_end { return Err("--start must not be later than --end".into()); }
    if !extent.contains('/') {
        let mut timestamps = extent.split(',').map(str::trim)
            .filter_map(|value| parse_timestamp(value).ok().map(|timestamp| (timestamp, value.to_owned())))
            .filter(|(timestamp, _)| *timestamp >= requested_start && *timestamp <= requested_end)
            .collect::<Vec<_>>();
        timestamps.sort_by_key(|(timestamp, _)| *timestamp);
        return Ok(timestamps.into_iter().map(|(_, value)| value).collect());
    }
    let parts: Vec<_> = extent.split('/').collect();
    if parts.len() != 3 { return Err(format!("unsupported WMS time extent: {extent}").into()); }
    let mut current = parse_timestamp(parts[0])?;
    let available_end = parse_timestamp(parts[1])?;
    let step = parse_iso_duration(parts[2])?;
    if step <= Duration::zero() { return Err("WMS time increment must be positive".into()); }
    let end = requested_end.min(available_end);
    let mut timestamps = Vec::new();
    while current <= end {
        if current >= requested_start { timestamps.push(current.to_rfc3339_opts(SecondsFormat::Millis, true)); }
        current += step;
    }
    Ok(timestamps)
}

fn parse_timestamp(value: &str) -> Result<DateTime<FixedOffset>, Box<dyn Error>> { Ok(DateTime::parse_from_rfc3339(value)?) }

fn parse_iso_duration(value: &str) -> Result<Duration, Box<dyn Error>> {
    let value = value.strip_prefix('P').ok_or("WMS time increment must be an ISO 8601 duration")?;
    let mut in_time = false;
    let mut number = String::new();
    let mut duration = Duration::zero();
    for character in value.chars() {
        if character == 'T' { in_time = true; continue; }
        if character.is_ascii_digit() { number.push(character); continue; }
        if number.is_empty() { return Err("invalid ISO 8601 duration".into()); }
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
    if !number.is_empty() { return Err("invalid ISO 8601 duration".into()); }
    Ok(duration)
}

fn direct_text<'a, 'input>(node: roxmltree::Node<'a, 'input>, tag: &str) -> Option<String> {
    node.children().find(|child| child.has_tag_name(tag)).and_then(|child| child.text()).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}
