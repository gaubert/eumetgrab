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

fn direct_text<'a, 'input>(node: roxmltree::Node<'a, 'input>, tag: &str) -> Option<String> {
    node.children().find(|child| child.has_tag_name(tag)).and_then(|child| child.text()).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}
