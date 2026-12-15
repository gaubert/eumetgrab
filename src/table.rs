use crate::wms::LayerInfo;
use std::collections::BTreeMap;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn print_capabilities_table(
    layers: &[LayerInfo],
    projections: &[String],
    formats: &BTreeMap<String, String>,
) {
    let raw_rows: Vec<[String; 4]> = layers
        .iter()
        .map(|layer| {
            let increment = layer
                .time_extent
                .as_deref()
                .and_then(|extent| extent.split('/').nth(2))
                .map(|value| format!("every {} ({value})", human_increment(value)))
                .unwrap_or_else(|| "—".into());
            [
                layer.name.clone(),
                layer.title.clone(),
                compact_time_range(layer.time_extent.as_deref().unwrap_or("static")),
                increment,
            ]
        })
        .collect();
    let widths = table_widths(&raw_rows);
    let rows: Vec<[String; 4]> = raw_rows
        .iter()
        .map(|row| {
            [
                fit_cell(&row[0], widths[0]),
                fit_cell(&row[1], widths[1]),
                fit_cell(&row[2], widths[2]),
                fit_cell(&row[3], widths[3]),
            ]
        })
        .collect();
    let headers = ["Layer", "Title", "Time range", "Increment"].map(str::to_owned);
    let segments = widths
        .iter()
        .map(|width| "─".repeat(width + 2))
        .collect::<Vec<_>>();
    println!("┌{}┐", segments.join("┬"));
    print_table_row(&headers, &widths);
    println!("├{}┤", segments.join("┼"));
    let (dynamic_rows, basemap_rows): (Vec<_>, Vec<_>) =
        rows.into_iter().partition(|row| row[2] != "static");
    for row in &dynamic_rows {
        print_table_row(row, &widths);
    }
    if !basemap_rows.is_empty() {
        println!("├{}┤", segments.join("┼"));
        let section = [
            "Basemaps".to_owned(),
            String::new(),
            String::new(),
            String::new(),
        ];
        print_table_row(&section, &widths);
        println!("├{}┤", segments.join("┼"));
        for row in &basemap_rows {
            print_table_row(row, &widths);
        }
    }
    print_full_separator(&widths);
    print_full_width_line("Projections", &widths);
    print_full_separator(&widths);
    print_metadata_values(projections, &widths);
    print_full_separator(&widths);
    let format_values = formats
        .iter()
        .map(|(name, mime)| format!("{name} ({mime})"))
        .collect::<Vec<_>>();
    print_full_width_line("Formats", &widths);
    print_full_separator(&widths);
    print_metadata_values(&format_values, &widths);
    print_full_separator_bottom(&widths);
}

pub fn print_layer_details(layers: &[LayerInfo]) {
    for (index, layer) in layers.iter().enumerate() {
        if index > 0 {
            println!();
        }
        println!("Layer: {}", layer.name);
        println!("  Title: {}", layer.title);
        match layer.time_extent.as_deref() {
            Some(extent) => {
                println!("  Time range: {}", compact_time_range(extent));
                if let Some(increment) = extent.split('/').nth(2) {
                    println!(
                        "  Increment: every {} ({increment})",
                        human_increment(increment)
                    );
                }
            }
            None => println!("  Type: static / basemap"),
        }
    }
}

fn table_widths(rows: &[[String; 4]]) -> Vec<usize> {
    let terminal_width = terminal_size::terminal_size()
        .map(|(terminal_size::Width(width), _)| width as usize)
        .or_else(|| {
            std::env::var("COLUMNS")
                .ok()
                .and_then(|value| value.parse().ok())
        })
        .unwrap_or(120);
    let available = terminal_width.saturating_sub(13).max(4);
    let layer = rows
        .iter()
        .map(|row| UnicodeWidthStr::width(row[0].as_str()))
        .max()
        .unwrap_or(5);
    let time = rows
        .iter()
        .map(|row| UnicodeWidthStr::width(row[2].as_str()))
        .max()
        .unwrap_or(10);
    let increment = rows
        .iter()
        .map(|row| UnicodeWidthStr::width(row[3].as_str()))
        .max()
        .unwrap_or(10);
    let title = available
        .saturating_sub(layer + time + increment)
        .clamp(10, 48);
    vec![layer, title, time, increment]
}

fn print_table_row(row: &[String; 4], widths: &[usize]) {
    println!(
        "│ {} │",
        (0..4)
            .map(|column| {
                let padding =
                    widths[column].saturating_sub(UnicodeWidthStr::width(row[column].as_str()));
                format!("{}{}", row[column], " ".repeat(padding))
            })
            .collect::<Vec<_>>()
            .join(" │ ")
    );
}

fn print_full_separator(widths: &[usize]) {
    println!("├{}┤", "─".repeat(widths.iter().sum::<usize>() + 11));
}

fn print_full_separator_bottom(widths: &[usize]) {
    println!("└{}┘", "─".repeat(widths.iter().sum::<usize>() + 11));
}

fn print_metadata_values(values: &[String], widths: &[usize]) {
    let content_width = widths.iter().sum::<usize>() + 9;
    let value = format!("  {}", values.join(", "));
    for line in wrap_text(&value, content_width) {
        print_full_width_line(&line, widths);
    }
}

fn print_full_width_line(value: &str, widths: &[usize]) {
    let content_width = widths.iter().sum::<usize>() + 9;
    let value = fit_cell(value, content_width);
    let padding = content_width.saturating_sub(UnicodeWidthStr::width(value.as_str()));
    println!("│ {}{} │", value, " ".repeat(padding));
}

fn wrap_text(value: &str, max_width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut width = 0;
    for word in value.split_whitespace() {
        let word_width = UnicodeWidthStr::width(word);
        let separator_width = usize::from(!line.is_empty());
        if width + separator_width + word_width > max_width && !line.is_empty() {
            lines.push(line);
            line = String::new();
            width = 0;
        }
        if !line.is_empty() {
            line.push(' ');
            width += 1;
        }
        line.push_str(word);
        width += word_width;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn fit_cell(value: &str, max_width: usize) -> String {
    if UnicodeWidthStr::width(value) <= max_width {
        return value.to_owned();
    }
    let mut result = String::new();
    let mut width = 0;
    for character in value.chars() {
        let character_width = UnicodeWidthChar::width(character).unwrap_or(0);
        if width + character_width + 1 > max_width {
            break;
        }
        result.push(character);
        width += character_width;
    }
    result.push('…');
    result
}

fn human_increment(value: &str) -> String {
    let value = value
        .strip_prefix("PT")
        .or_else(|| value.strip_prefix("P"))
        .unwrap_or(value);
    let mut result = String::new();
    for character in value.chars() {
        match character {
            'H' => result.push_str(" h "),
            'M' => result.push_str(" min "),
            'S' => result.push_str(" s "),
            'D' => result.push_str(" d "),
            _ => result.push(character),
        }
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn compact_time_range(value: &str) -> String {
    let parts: Vec<_> = value.split('/').collect();
    if parts.len() != 3 {
        return value.to_owned();
    }
    format!("{} → {}", compact_time(parts[0]), compact_time(parts[1]))
}

fn compact_time(value: &str) -> String {
    value.replace('T', " ").replace(".000Z", "Z")
}
