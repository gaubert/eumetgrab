use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

const DEFAULT_WMS_URL: &str = "https://view.eumetsat.int/geoserver/ows";
const DEFAULT_WMS_MAP_URL: &str = "https://view.eumetsat.int/geoserver/wms";
const DEFAULT_WPS_URL: &str = "https://view.eumetsat.int/geoserver/wps";

#[derive(Debug, Deserialize, Serialize)]
pub struct Config {
    pub wms: WmsConfig,
    #[serde(default = "default_wps_config")]
    pub wps: WpsConfig,
    #[serde(default = "default_download_config")]
    pub download: DownloadConfig,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WmsConfig {
    pub get_capabilities_url: String,
    pub get_map_url: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default = "default_crs")]
    pub crs: String,
    #[serde(default = "default_formats")]
    pub formats: BTreeMap<String, String>,
    #[serde(default = "default_enable_getcapabilities_cache")]
    pub enable_getcapabilities_cache: bool,
    #[serde(default = "default_getcapabilities_cache_seconds")]
    pub getcapabilities_cache_seconds: u64,
    #[serde(default = "default_getcapabilities_cache_dir")]
    pub getcapabilities_cache_dir: PathBuf,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WpsConfig {
    pub url: String,
    #[serde(default = "default_wps_timeout_seconds")]
    pub timeout_seconds: u64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct DownloadConfig {
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default = "default_backoff_increment_seconds")]
    pub backoff_increment_seconds: u64,
}

fn default_version() -> String {
    "1.3.0".into()
}
fn default_crs() -> String {
    "EPSG:4326".into()
}
fn default_enable_getcapabilities_cache() -> bool {
    true
}
fn default_getcapabilities_cache_seconds() -> u64 {
    60
}
fn default_getcapabilities_cache_dir() -> PathBuf {
    std::env::temp_dir().join("eumetgrab")
}
fn default_wps_timeout_seconds() -> u64 {
    1800
}
fn default_wps_config() -> WpsConfig {
    WpsConfig {
        url: DEFAULT_WPS_URL.into(),
        timeout_seconds: default_wps_timeout_seconds(),
    }
}
fn default_max_retries() -> u32 {
    3
}
fn default_backoff_increment_seconds() -> u64 {
    10
}
fn default_download_config() -> DownloadConfig {
    DownloadConfig {
        max_retries: default_max_retries(),
        backoff_increment_seconds: default_backoff_increment_seconds(),
    }
}
fn default_formats() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("jpeg".into(), "image/jpeg".into()),
        ("geotiff".into(), "image/geotiff".into()),
        ("png".into(), "image/png".into()),
        ("svg".into(), "image/svg+xml".into()),
    ])
}

impl Default for Config {
    fn default() -> Self {
        Self {
            wms: WmsConfig {
                get_capabilities_url: DEFAULT_WMS_URL.into(),
                get_map_url: DEFAULT_WMS_MAP_URL.into(),
                version: default_version(),
                crs: default_crs(),
                formats: default_formats(),
                enable_getcapabilities_cache: default_enable_getcapabilities_cache(),
                getcapabilities_cache_seconds: default_getcapabilities_cache_seconds(),
                getcapabilities_cache_dir: default_getcapabilities_cache_dir(),
            },
            wps: default_wps_config(),
            download: default_download_config(),
        }
    }
}

impl Config {
    pub fn load_or_create(path: Option<PathBuf>) -> Result<(Self, PathBuf, bool), ConfigError> {
        let path = path.unwrap_or(default_path()?);
        if path.exists() {
            let text = fs::read_to_string(&path).map_err(ConfigError::Read)?;
            return Ok((
                toml::from_str(&text).map_err(ConfigError::Parse)?,
                path,
                false,
            ));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(ConfigError::CreateDirectory)?;
        }
        let config = Self::default();
        let text = toml::to_string_pretty(&config).map_err(ConfigError::Serialize)?;
        fs::write(&path, text).map_err(ConfigError::Write)?;
        Ok((config, path, true))
    }
}

fn default_path() -> Result<PathBuf, ConfigError> {
    dirs::config_dir()
        .map(|p| p.join("eumetgrab").join("config.toml"))
        .ok_or(ConfigError::NoConfigDirectory)
}

#[derive(Debug)]
pub enum ConfigError {
    NoConfigDirectory,
    CreateDirectory(io::Error),
    Read(io::Error),
    Write(io::Error),
    Parse(toml::de::Error),
    Serialize(toml::ser::Error),
}
impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoConfigDirectory => write!(f, "could not determine user config directory"),
            Self::CreateDirectory(e) => write!(f, "could not create config directory: {e}"),
            Self::Read(e) => write!(f, "could not read config: {e}"),
            Self::Write(e) => write!(f, "could not write config: {e}"),
            Self::Parse(e) => write!(f, "could not parse config: {e}"),
            Self::Serialize(e) => write!(f, "could not serialize config: {e}"),
        }
    }
}
impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_formats_use_ogc_mime_types() {
        let formats = default_formats();
        assert_eq!(formats.get("jpeg"), Some(&"image/jpeg".to_owned()));
        assert_eq!(formats.get("geotiff"), Some(&"image/geotiff".to_owned()));
        assert_eq!(formats.get("png"), Some(&"image/png".to_owned()));
        assert_eq!(formats.get("svg"), Some(&"image/svg+xml".to_owned()));
    }
}
