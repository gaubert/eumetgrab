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
    #[serde(default = "default_bbox_regions")]
    pub bbox_regions: BTreeMap<String, [f64; 4]>,
    #[serde(default = "default_watch_config")]
    pub watch: WatchConfig,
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
    #[serde(default = "default_tile_grids")]
    pub tile_grids: BTreeMap<String, TileGridConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TileGridConfig {
    pub extent: [f64; 4],
    pub origin: [f64; 2],
    pub initial_resolution: f64,
    pub tile_size: u32,
    pub max_level: u8,
    pub native_level: u8,
    #[serde(default = "default_tile_max_width")]
    pub max_width: u32,
    #[serde(default = "default_tile_max_height")]
    pub max_height: u32,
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
    #[serde(default)]
    pub metadata_dir: Option<PathBuf>,
    #[serde(default)]
    pub keep_temp_images: bool,
    #[serde(default = "default_mosaic_storage")]
    pub mosaic_storage: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WatchConfig {
    #[serde(default = "default_watch_lead_seconds")]
    pub lead_seconds: u64,
    #[serde(default = "default_watch_retry_seconds")]
    pub retry_seconds: u64,
}

fn default_version() -> String {
    "1.3.0".into()
}
fn default_crs() -> String {
    "EPSG:900003".into()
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
fn default_tile_grids() -> BTreeMap<String, TileGridConfig> {
    BTreeMap::from([
        (
            "EPSG:900003".into(),
            TileGridConfig {
                extent: [-5_440_000.0, -5_440_000.0, 5_440_000.0, 5_440_000.0],
                origin: [-5_440_000.0, -5_440_000.0],
                initial_resolution: 21_250.0,
                tile_size: 512,
                max_level: 5,
                native_level: 5,
                max_width: default_tile_max_width(),
                max_height: default_tile_max_height(),
            },
        ),
        (
            "EPSG:900004".into(),
            TileGridConfig {
                extent: [-5_440_000.0, -5_440_000.0, 5_440_000.0, 5_440_000.0],
                origin: [-5_440_000.0, -5_440_000.0],
                initial_resolution: 21_250.0,
                tile_size: 512,
                max_level: 5,
                native_level: 5,
                max_width: default_tile_max_width(),
                max_height: default_tile_max_height(),
            },
        ),
        (
            "EPSG:900005".into(),
            TileGridConfig {
                extent: [-5_440_000.0, -5_440_000.0, 5_440_000.0, 5_440_000.0],
                origin: [-5_440_000.0, -5_440_000.0],
                initial_resolution: 21_250.0,
                tile_size: 512,
                max_level: 5,
                native_level: 5,
                max_width: default_tile_max_width(),
                max_height: default_tile_max_height(),
            },
        ),
    ])
}
fn default_tile_max_width() -> u32 {
    16_384
}
fn default_tile_max_height() -> u32 {
    16_384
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
        metadata_dir: None,
        keep_temp_images: false,
        mosaic_storage: default_mosaic_storage(),
    }
}
fn default_mosaic_storage() -> String {
    "memory".into()
}
fn default_watch_lead_seconds() -> u64 {
    30
}
fn default_watch_retry_seconds() -> u64 {
    10
}
fn default_watch_config() -> WatchConfig {
    WatchConfig {
        lead_seconds: default_watch_lead_seconds(),
        retry_seconds: default_watch_retry_seconds(),
    }
}
fn default_bbox_regions() -> BTreeMap<String, [f64; 4]> {
    BTreeMap::from([
        ("austria".into(), [9.5, 46.3, 17.2, 49.1]),
        ("belgium".into(), [2.5, 49.4, 6.4, 51.6]),
        ("bulgaria".into(), [22.3, 41.2, 28.6, 44.3]),
        ("croatia".into(), [13.4, 42.4, 19.5, 46.6]),
        ("czech_republic".into(), [12.1, 48.5, 18.9, 51.1]),
        ("denmark".into(), [8.0, 54.5, 15.2, 57.8]),
        ("estonia".into(), [21.8, 57.5, 28.3, 59.7]),
        ("finland".into(), [19.0, 59.5, 31.6, 70.1]),
        ("france".into(), [-5.2, 41.3, 9.7, 51.1]),
        ("germany".into(), [5.9, 47.2, 15.1, 55.1]),
        ("greece".into(), [19.3, 34.8, 28.3, 41.8]),
        ("hungary".into(), [16.1, 45.7, 22.9, 48.6]),
        ("iceland".into(), [-24.6, 63.3, -13.4, 66.6]),
        ("ireland".into(), [-10.7, 51.4, -5.4, 55.5]),
        ("italy".into(), [6.6, 36.6, 18.6, 47.1]),
        ("latvia".into(), [20.9, 55.7, 28.3, 58.1]),
        ("lithuania".into(), [20.9, 53.9, 26.8, 56.5]),
        ("luxembourg".into(), [5.7, 49.4, 6.6, 50.2]),
        ("netherlands".into(), [3.3, 50.7, 7.3, 53.6]),
        ("norway".into(), [4.5, 57.9, 31.1, 71.2]),
        ("poland".into(), [14.1, 49.0, 24.2, 54.9]),
        ("portugal".into(), [-9.6, 36.8, -6.2, 42.2]),
        ("romania".into(), [20.2, 43.6, 29.7, 48.3]),
        ("slovakia".into(), [16.8, 47.7, 22.6, 49.6]),
        ("slovenia".into(), [13.4, 45.4, 16.6, 46.9]),
        ("spain".into(), [-9.3, 35.9, 3.3, 43.9]),
        ("sweden".into(), [11.0, 55.3, 24.2, 69.1]),
        ("switzerland".into(), [5.9, 45.8, 10.5, 47.9]),
        ("turkiye".into(), [25.6, 35.8, 44.8, 42.1]),
        ("united_kingdom".into(), [-8.7, 49.8, 1.8, 58.7]),
    ])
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
                tile_grids: default_tile_grids(),
            },
            wps: default_wps_config(),
            download: default_download_config(),
            bbox_regions: default_bbox_regions(),
            watch: default_watch_config(),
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
