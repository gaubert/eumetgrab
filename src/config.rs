use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

const DEFAULT_WMS_URL: &str = "https://view.eumetsat.int/geoserver/ows";

#[derive(Debug, Deserialize, Serialize)]
pub struct Config { pub wms: WmsConfig }

#[derive(Debug, Deserialize, Serialize)]
pub struct WmsConfig {
    pub get_capabilities_url: String,
    pub get_map_url: String,
    #[serde(default = "default_version")] pub version: String,
    #[serde(default = "default_crs")] pub crs: String,
    #[serde(default)] pub formats: FormatConfig,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct FormatConfig {
    #[serde(default = "default_jpeg")] pub jpeg: String,
    #[serde(default = "default_geotiff")] pub geotiff: String,
    #[serde(default = "default_png")] pub png: String,
    #[serde(default = "default_svg")] pub svg: String,
}

impl Default for FormatConfig {
    fn default() -> Self { Self { jpeg: default_jpeg(), geotiff: default_geotiff(), png: default_png(), svg: default_svg() } }
}

impl FormatConfig {
    pub fn ogc_mime_type(&self, format: &str) -> Option<&str> {
        match format { "jpeg" => Some(&self.jpeg), "geotiff" => Some(&self.geotiff), "png" => Some(&self.png), "svg" => Some(&self.svg), _ => None }
    }
}

fn default_version() -> String { "1.3.0".into() }
fn default_crs() -> String { "EPSG:4326".into() }
fn default_jpeg() -> String { "image/jpeg".into() }
fn default_geotiff() -> String { "image/geotiff".into() }
fn default_png() -> String { "image/png".into() }
fn default_svg() -> String { "image/svg+xml".into() }

impl Default for Config {
    fn default() -> Self { Self { wms: WmsConfig { get_capabilities_url: DEFAULT_WMS_URL.into(), get_map_url: DEFAULT_WMS_URL.into(), version: default_version(), crs: default_crs(), formats: FormatConfig::default() } } }
}

impl Config {
    pub fn load_or_create(path: Option<PathBuf>) -> Result<(Self, PathBuf, bool), ConfigError> {
        let path = path.unwrap_or(default_path()?);
        if path.exists() {
            let text = fs::read_to_string(&path).map_err(ConfigError::Read)?;
            return Ok((toml::from_str(&text).map_err(ConfigError::Parse)?, path, false));
        }
        if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(ConfigError::CreateDirectory)?; }
        let config = Self::default();
        let text = toml::to_string_pretty(&config).map_err(ConfigError::Serialize)?;
        fs::write(&path, text).map_err(ConfigError::Write)?;
        Ok((config, path, true))
    }
}

fn default_path() -> Result<PathBuf, ConfigError> { dirs::config_dir().map(|p| p.join("eumetgrab").join("config.toml")).ok_or(ConfigError::NoConfigDirectory) }

#[derive(Debug)]
pub enum ConfigError { NoConfigDirectory, CreateDirectory(io::Error), Read(io::Error), Write(io::Error), Parse(toml::de::Error), Serialize(toml::ser::Error) }
impl std::fmt::Display for ConfigError { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { match self { Self::NoConfigDirectory => write!(f, "could not determine user config directory"), Self::CreateDirectory(e) => write!(f, "could not create config directory: {e}"), Self::Read(e) => write!(f, "could not read config: {e}"), Self::Write(e) => write!(f, "could not write config: {e}"), Self::Parse(e) => write!(f, "could not parse config: {e}"), Self::Serialize(e) => write!(f, "could not serialize config: {e}") } } }
impl std::error::Error for ConfigError {}
