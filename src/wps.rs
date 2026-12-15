use crate::progress;
use indicatif::ProgressBar;
use reqwest::blocking::Client;
use roxmltree::Document;
use std::{error::Error, path::Path, thread, time::Duration};

const POLL_INTERVAL_SECONDS: u64 = 5;

/// Download a native-resolution product through EUMETView's asynchronous WPS process.
pub fn download_full_resolution(
    url: &str,
    layer: &str,
    time: &str,
    output_format: &str,
    timeout: Duration,
    output: &Path,
) -> Result<(), Box<dyn Error>> {
    let client = Client::builder().timeout(timeout).build()?;
    let request = execute_request(layer, time, output_format);
    log::info!("submitting WPS full-resolution request for {layer} at {time}");
    let response = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/xml")
        .body(request)
        .send()?
        .error_for_status()?
        .text()?;
    let status_url = execute_status_url(&response)?;
    log::info!("WPS request accepted; polling execution status");
    let result_url = poll_until_complete(&client, &status_url, timeout)?;
    log::info!("WPS request completed; downloading result archive");
    let response = client
        .get(&result_url)
        .query(&[
            (
                "filename",
                output
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("eumetview-full-resolution.zip"),
            ),
            ("content-disposition", "attachment"),
        ])
        .send()?
        .error_for_status()?;
    progress::save_response(
        response,
        output,
        &format!("Downloading {}", output.display()),
    )?;
    Ok(())
}

fn execute_request(layer: &str, time: &str, output_format: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<wps:Execute version="1.0.0" service="WPS"
 xmlns="http://www.opengis.net/wps/1.0.0"
 xmlns:wps="http://www.opengis.net/wps/1.0.0"
 xmlns:ows="http://www.opengis.net/ows/1.1">
 <ows:Identifier>gs:Download</ows:Identifier>
 <wps:DataInputs>
  <wps:Input><ows:Identifier>layerName</ows:Identifier><wps:Data><wps:LiteralData>{}</wps:LiteralData></wps:Data></wps:Input>
  <wps:Input><ows:Identifier>filter</ows:Identifier><wps:Data><wps:ComplexData mimeType="text/plain; subtype=cql">time = {}</wps:ComplexData></wps:Data></wps:Input>
  <wps:Input><ows:Identifier>outputFormat</ows:Identifier><wps:Data><wps:LiteralData>{}</wps:LiteralData></wps:Data></wps:Input>
  <wps:Input><ows:Identifier>writeParameters</ows:Identifier><wps:Data><wps:ComplexData xmlns:dwn="http://geoserver.org/wps/download"><dwn:Parameters><dwn:Parameter key="compression">auto</dwn:Parameter></dwn:Parameters></wps:ComplexData></wps:Data></wps:Input>
 </wps:DataInputs>
 <wps:ResponseForm><wps:ResponseDocument storeExecuteResponse="true" status="true"><wps:Output asReference="true" mimeType="application/zip"><ows:Identifier>result</ows:Identifier></wps:Output></wps:ResponseDocument></wps:ResponseForm>
</wps:Execute>"#,
        xml_escape(layer),
        xml_escape(time),
        xml_escape(output_format)
    )
}

fn execute_status_url(xml: &str) -> Result<String, Box<dyn Error>> {
    let document = Document::parse(xml)?;
    document
        .root()
        .descendants()
        .find(|node| node.has_tag_name("ExecuteResponse"))
        .and_then(|node| node.attribute("statusLocation"))
        .map(str::to_owned)
        .ok_or_else(|| "WPS response did not contain a status location".into())
}

fn poll_until_complete(
    client: &Client,
    status_url: &str,
    timeout: Duration,
) -> Result<String, Box<dyn Error>> {
    let started = std::time::Instant::now();
    let status_bar = ProgressBar::new_spinner();
    status_bar.enable_steady_tick(Duration::from_millis(100));
    loop {
        if started.elapsed() > timeout {
            return Err("WPS request timed out while waiting for completion".into());
        }
        let xml = client.get(status_url).send()?.error_for_status()?.text()?;
        let document = Document::parse(&xml)?;
        if let Some(failed) = document
            .descendants()
            .find(|node| node.has_tag_name("ProcessFailed"))
        {
            let detail = failed.text().unwrap_or("unknown WPS failure").trim();
            status_bar.finish_with_message(format!("current status: ProcessFailed - {detail}"));
            return Err(format!("WPS download failed: {detail}").into());
        }
        if document
            .descendants()
            .any(|node| node.has_tag_name("ProcessSucceeded"))
        {
            status_bar.finish_with_message("current status: ProcessSucceeded - ready to download");
            let result = document
                .descendants()
                .find(|node| node.has_tag_name("Reference"))
                .and_then(|node| node.attribute("href"))
                .ok_or("WPS succeeded but did not return a result URL")?;
            return Ok(result.to_owned());
        }
        let status = execution_status(&document);
        for remaining in (1..=POLL_INTERVAL_SECONDS).rev() {
            status_bar.set_message(format!(
                "current status: {status} - next check in ({remaining}s)"
            ));
            thread::sleep(Duration::from_secs(1));
        }
    }
}

fn execution_status(document: &Document<'_>) -> String {
    if let Some(started) = document
        .descendants()
        .find(|node| node.has_tag_name("ProcessStarted"))
    {
        let percent = started.attribute("percentCompleted").unwrap_or("?");
        return format!("ProcessStarted {percent}% completed");
    }
    if document
        .descendants()
        .any(|node| node.has_tag_name("ProcessAccepted"))
    {
        "ProcessAccepted".into()
    } else {
        "ProcessAccepted".into()
    }
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn output_format_for_wps(configured_format: &str) -> &str {
    if configured_format.eq_ignore_ascii_case("image/geotiff") {
        "image/tiff"
    } else {
        configured_format
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_ui_compatible_request_without_target_size() {
        let request = execute_request(
            "mtg_fd:rgb_geocolour",
            "2026-12-15T15:00:00.000Z",
            "image/tiff",
        );
        assert!(request.contains("<ows:Identifier>gs:Download</ows:Identifier>"));
        assert!(request.contains("<wps:LiteralData>image/tiff</wps:LiteralData>"));
        assert!(!request.contains("targetSizeX"));
        assert!(!request.contains("targetSizeY"));
    }

    #[test]
    fn extracts_status_location() {
        let xml = r#"<wps:ExecuteResponse xmlns:wps="http://www.opengis.net/wps/1.0.0" statusLocation="https://example.test/status"/>"#;
        assert_eq!(
            execute_status_url(xml).unwrap(),
            "https://example.test/status"
        );
    }

    #[test]
    fn maps_geotiff_to_wps_tiff_mime_type() {
        assert_eq!(output_format_for_wps("image/geotiff"), "image/tiff");
        assert_eq!(output_format_for_wps("image/jpeg"), "image/jpeg");
    }
}
