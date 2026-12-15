use reqwest::blocking::Client;
use roxmltree::Document;
use serde::Serialize;
use std::error::Error;

#[derive(Debug, Serialize)]
pub struct LayerInfo { pub name: String, pub title: String, pub time_extent: Option<String> }

#[derive(Debug, Serialize)]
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

fn direct_text<'a, 'input>(node: roxmltree::Node<'a, 'input>, tag: &str) -> Option<String> {
    node.children().find(|child| child.has_tag_name(tag)).and_then(|child| child.text()).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}
