use reqwest::blocking::Client;
use roxmltree::Document;
use serde::Serialize;
use std::error::Error;

#[derive(Debug, Serialize)]
pub struct LayerInfo { pub name: String, pub title: String, pub time_extent: Option<String> }

pub fn get_capabilities(url: &str, version: &str) -> Result<Vec<LayerInfo>, Box<dyn Error>> {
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
    Ok(result)
}

fn direct_text<'a, 'input>(node: roxmltree::Node<'a, 'input>, tag: &str) -> Option<String> {
    node.children().find(|child| child.has_tag_name(tag)).and_then(|child| child.text()).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}
