//! Server configuration: a small JSON file (`config.example.json`), validated on start.

use std::fmt;
use std::path::{Path, PathBuf};

use cs_domain::id::BandId;
use cs_input::Timing;
use serde::Deserialize;

/// Default data directory, relative to the config file's directory.
pub const DEFAULT_DATA_DIR: &str = "data";
/// Default display name of the stage server.
pub const DEFAULT_DISPLAY_NAME: &str = "Centerstage stage";
/// Longest accepted display name (Unicode scalar values).
pub const MAX_DISPLAY_NAME: usize = 64;
/// Default loopback HTTP/WebSocket port (`http.port`).
pub const DEFAULT_HTTP_PORT: u16 = 8710;

/// Validated configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Directory holding `stage.sqlite3` and `snapshots/` (created if missing).
    pub data_dir: PathBuf,
    /// The band this stage serves.
    pub band_id: BandId,
    /// Name shown to clients (later: discovery, pairing).
    pub display_name: String,
    /// USB foot switch read from evdev (Linux only; ignored elsewhere).
    pub foot_switch: FootSwitchConfig,
    /// Loopback HTTP/WebSocket API (always bound to `127.0.0.1`).
    pub http: HttpConfig,
}

/// Loopback API settings (contract `loopback-api.md`). There is no bind-address setting: the
/// server binds `127.0.0.1` only, and any other key (e.g. `"address"`) is refused as unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpConfig {
    /// TCP port on `127.0.0.1`; `0` = any free port (the actual port is logged).
    pub port: u16,
    /// Directory with the built stage view (static files), resolved against the config file's
    /// directory. `None`: `/` answers `404` with a hint.
    pub web_root: Option<PathBuf>,
}

impl Default for HttpConfig {
    fn default() -> Self {
        HttpConfig {
            port: DEFAULT_HTTP_PORT,
            web_root: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHttp {
    port: Option<u16>,
    web_root: Option<PathBuf>,
}

/// Foot-switch input (ADR-0006, ADR-0008). Defaults: enabled, device discovered by capability
/// (every input device reporting `KEY_PAGEUP` and `KEY_PAGEDOWN`), 600 ms long press, 50 ms
/// debounce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootSwitchConfig {
    pub enabled: bool,
    /// Read only this device (e.g. `/dev/input/by-id/usb-...-event-kbd`) instead of discovering.
    pub device: Option<PathBuf>,
    pub timing: Timing,
}

impl Default for FootSwitchConfig {
    fn default() -> Self {
        FootSwitchConfig {
            enabled: true,
            device: None,
            timing: Timing::default(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFootSwitch {
    enabled: Option<bool>,
    device: Option<PathBuf>,
    long_press_ms: Option<u64>,
    bounce_ms: Option<u64>,
}

/// The file as written by the operator. Unknown keys are refused (typos must not be ignored).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    data_dir: Option<PathBuf>,
    band_id: Option<String>,
    display_name: Option<String>,
    foot_switch: Option<RawFootSwitch>,
    http: Option<RawHttp>,
}

/// Why the configuration cannot be used.
#[derive(Debug)]
pub enum ConfigError {
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    Syntax {
        path: PathBuf,
        detail: String,
    },
    MissingBandId,
    InvalidBandId(String),
    InvalidDisplayName(&'static str),
    EmptyDataDir,
    InvalidFootSwitch(String),
    InvalidHttp(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(f, "cannot read config file {}: {source}", path.display())
            }
            Self::Syntax { path, detail } => {
                write!(f, "config file {} is not valid: {detail}", path.display())
            }
            Self::MissingBandId => f.write_str("config: \"band_id\" is required"),
            Self::InvalidBandId(detail) => write!(f, "config: invalid \"band_id\": {detail}"),
            Self::InvalidDisplayName(why) => write!(f, "config: invalid \"display_name\": {why}"),
            Self::EmptyDataDir => f.write_str("config: \"data_dir\" must not be empty"),
            Self::InvalidFootSwitch(detail) => {
                write!(f, "config: invalid \"foot_switch\": {detail}")
            }
            Self::InvalidHttp(detail) => write!(f, "config: invalid \"http\": {detail}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Reads and validates `path`. A relative `data_dir` is resolved against the directory of
    /// the config file; missing `data_dir` → `data` next to the file; missing `display_name`
    /// → [`DEFAULT_DISPLAY_NAME`]. `band_id` is required.
    pub fn from_file(path: &Path) -> Result<Config, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        let base = path.parent().unwrap_or(Path::new(""));
        Self::from_json(&text, base).map_err(|e| match e {
            ConfigError::Syntax { detail, .. } => ConfigError::Syntax {
                path: path.to_owned(),
                detail,
            },
            other => other,
        })
    }

    /// Parses and validates config JSON; relative paths are resolved against `base`.
    pub fn from_json(text: &str, base: &Path) -> Result<Config, ConfigError> {
        let raw: RawConfig = serde_json::from_str(text).map_err(|e| ConfigError::Syntax {
            path: PathBuf::new(),
            detail: e.to_string(),
        })?;
        let band_id = raw
            .band_id
            .ok_or(ConfigError::MissingBandId)?
            .parse::<BandId>()
            .map_err(|e| ConfigError::InvalidBandId(e.to_string()))?;
        let data_dir = raw.data_dir.unwrap_or_else(|| DEFAULT_DATA_DIR.into());
        if data_dir.as_os_str().is_empty() {
            return Err(ConfigError::EmptyDataDir);
        }
        let data_dir = if data_dir.is_absolute() {
            data_dir
        } else {
            base.join(data_dir)
        };
        let display_name = match raw.display_name {
            None => DEFAULT_DISPLAY_NAME.to_owned(),
            Some(n) => {
                let n = n.trim().to_owned();
                if n.is_empty() {
                    return Err(ConfigError::InvalidDisplayName("must not be empty"));
                }
                if n.chars().count() > MAX_DISPLAY_NAME {
                    return Err(ConfigError::InvalidDisplayName("longer than 64 characters"));
                }
                if n.chars().any(char::is_control) {
                    return Err(ConfigError::InvalidDisplayName(
                        "must not contain control characters",
                    ));
                }
                n
            }
        };
        let foot_switch = match raw.foot_switch {
            None => FootSwitchConfig::default(),
            Some(fs) => {
                let d = Timing::default();
                let timing = Timing::new(
                    fs.long_press_ms.unwrap_or(d.long_press_ms()),
                    fs.bounce_ms.unwrap_or(d.bounce_ms()),
                )
                .map_err(|e| ConfigError::InvalidFootSwitch(e.to_string()))?;
                let device = match fs.device {
                    Some(p) if p.as_os_str().is_empty() => {
                        return Err(ConfigError::InvalidFootSwitch(
                            "\"device\" must not be empty".into(),
                        ));
                    }
                    Some(p) if !p.is_absolute() => {
                        return Err(ConfigError::InvalidFootSwitch(
                            "\"device\" must be an absolute path".into(),
                        ));
                    }
                    other => other,
                };
                FootSwitchConfig {
                    enabled: fs.enabled.unwrap_or(true),
                    device,
                    timing,
                }
            }
        };
        let http = match raw.http {
            None => HttpConfig::default(),
            Some(h) => HttpConfig {
                port: h.port.unwrap_or(DEFAULT_HTTP_PORT),
                web_root: match h.web_root {
                    Some(p) if p.as_os_str().is_empty() => {
                        return Err(ConfigError::InvalidHttp(
                            "\"web_root\" must not be empty".into(),
                        ));
                    }
                    Some(p) if p.is_absolute() => Some(p),
                    Some(p) => Some(base.join(p)),
                    None => None,
                },
            },
        };
        Ok(Config {
            data_dir,
            band_id,
            display_name,
            foot_switch,
            http,
        })
    }

    /// The stage database (`<data_dir>/stage.sqlite3`).
    #[must_use]
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("stage.sqlite3")
    }

    /// The snapshot directory (`<data_dir>/snapshots`).
    #[must_use]
    pub fn snapshot_dir(&self) -> PathBuf {
        self.data_dir.join("snapshots")
    }

    /// The asset byte store (`<data_dir>/assets`, files named by SHA-256; see
    /// [`crate::assets`]).
    #[must_use]
    pub fn asset_dir(&self) -> PathBuf {
        cs_app::assets::stage_dir(&self.data_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAND: &str = "01890a5d-ac96-774b-bcce-b302099a8057";

    #[test]
    fn defaults_and_relative_data_dir() {
        let base = Path::new("cfg");
        let c = Config::from_json(&format!(r#"{{"band_id":"{BAND}"}}"#), base).expect("valid");
        assert_eq!(c.data_dir, base.join("data"));
        assert_eq!(c.display_name, DEFAULT_DISPLAY_NAME);
        assert_eq!(c.foot_switch, FootSwitchConfig::default());
        assert_eq!(c.http, HttpConfig::default());
        assert_eq!(c.http.port, 8710);
        assert_eq!(c.band_id.to_string(), BAND);
        assert_eq!(c.db_path(), base.join("data").join("stage.sqlite3"));

        let c = Config::from_json(
            &format!(r#"{{"band_id":"{BAND}","data_dir":"x/y","display_name":" Main stage "}}"#),
            base,
        )
        .expect("valid");
        assert_eq!(c.data_dir, base.join("x/y"));
        assert_eq!(c.display_name, "Main stage");

        let dev = if cfg!(windows) {
            "C:/dev/pedal"
        } else {
            "/dev/input/event7"
        };
        let c = Config::from_json(
            &format!(
                r#"{{"band_id":"{BAND}","foot_switch":{{"enabled":false,"device":"{dev}","long_press_ms":800,"bounce_ms":30}}}}"#
            ),
            base,
        )
        .expect("valid");
        assert!(!c.foot_switch.enabled);
        assert_eq!(c.foot_switch.device, Some(PathBuf::from(dev)));
        assert_eq!(c.foot_switch.timing, Timing::new(800, 30).expect("timing"));

        let c = Config::from_json(
            &format!(r#"{{"band_id":"{BAND}","http":{{"port":0,"web_root":"web/dist"}}}}"#),
            base,
        )
        .expect("valid");
        assert_eq!(c.http.port, 0);
        assert_eq!(c.http.web_root, Some(base.join("web/dist")));
        let c = Config::from_json(&format!(r#"{{"band_id":"{BAND}","http":{{}}}}"#), base)
            .expect("valid");
        assert_eq!(c.http, HttpConfig::default());
    }

    #[test]
    fn example_config_is_valid() {
        let c = Config::from_json(include_str!("../config.example.json"), Path::new("cfg"))
            .expect("config.example.json");
        assert_eq!(c.http.port, DEFAULT_HTTP_PORT);
        assert_eq!(
            c.http.web_root,
            Some(Path::new("cfg").join("../../apps/stage-view/dist/web"))
        );
    }

    #[test]
    fn invalid_configs_are_refused_with_clear_errors() {
        let base = Path::new("");
        let cases = [
            ("{}", "\"band_id\" is required"),
            (r#"{"band_id":"nope"}"#, "invalid \"band_id\""),
            (
                &format!(r#"{{"band_id":"{BAND}","bandid":"x"}}"#) as &str,
                "unknown field",
            ),
            (
                &format!(r#"{{"band_id":"{BAND}","display_name":"  "}}"#),
                "must not be empty",
            ),
            (
                &format!(r#"{{"band_id":"{BAND}","data_dir":""}}"#),
                "\"data_dir\" must not be empty",
            ),
            ("not json", "not valid"),
            (
                &format!(r#"{{"band_id":"{BAND}","foot_switch":{{"long_press_ms":50}}}}"#),
                "invalid \"foot_switch\": long press 50 ms",
            ),
            (
                &format!(r#"{{"band_id":"{BAND}","foot_switch":{{"bounce_ms":500}}}}"#),
                "bounce 500 ms",
            ),
            (
                &format!(r#"{{"band_id":"{BAND}","foot_switch":{{"device":"event3"}}}}"#),
                "absolute path",
            ),
            (
                &format!(r#"{{"band_id":"{BAND}","foot_switch":{{"grab":true}}}}"#),
                "unknown field",
            ),
            // No bind address: the loopback API is always 127.0.0.1.
            (
                &format!(r#"{{"band_id":"{BAND}","http":{{"address":"0.0.0.0"}}}}"#),
                "unknown field",
            ),
            (
                &format!(r#"{{"band_id":"{BAND}","http":{{"port":70000}}}}"#),
                "not valid",
            ),
            (
                &format!(r#"{{"band_id":"{BAND}","http":{{"web_root":""}}}}"#),
                "\"web_root\" must not be empty",
            ),
        ];
        for (json, expected) in cases {
            let err = Config::from_json(json, base).expect_err(json);
            assert!(err.to_string().contains(expected), "{json}: {err}");
        }
    }
}
