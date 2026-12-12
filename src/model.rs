use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub serial: Option<String>,
    pub battery: Option<u8>,
    pub charging: Option<bool>,
    pub connected: bool,
}
impl Device {
    pub fn status(&self) -> String {
        if !self.connected {
            return "Disconnected".into();
        }
        let mut s = self
            .battery
            .map(|b| format!("{b}%"))
            .unwrap_or_else(|| "Battery unknown".into());
        if self.charging == Some(true) {
            s.push_str(" · Charging");
        }
        s
    }
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Appearance {
    pub visible: bool,
    pub alias: String,
    pub digits: bool,
    pub hide_offline: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Source {
    pub enabled: bool,
    pub interval: u64,
    pub digest: Option<String>,
}
impl Default for Source {
    fn default() -> Self {
        Self {
            enabled: false,
            interval: 30,
            digest: None,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Palette {
    // Red, orange, yellow, green, then charging.
    pub colors: [u32; 5],
    pub limits: [u8; 3],
}
impl Default for Palette {
    fn default() -> Self {
        Self {
            colors: [0xff4757, 0xff8826, 0xffd839, 0x39df72, 0x16dfcd],
            limits: [15, 30, 60],
        }
    }
}
impl Palette {
    pub fn color(&self, level: Option<u8>, charging: bool) -> u32 {
        if charging {
            return self.colors[4];
        }
        match level {
            Some(percent) => self.colors[self.limits.partition_point(|limit| *limit < percent)],
            None => 0x808a96,
        }
    }
    pub fn validate(&self) -> Result<()> {
        let [red, orange, yellow] = self.limits;
        ensure!(
            red > 0 && red < orange && orange < yellow && yellow < 100,
            "Color limits must increase from 1 to 99"
        );
        ensure!(
            self.colors.iter().all(|c| *c <= 0xffffff),
            "Invalid RGB color"
        );
        Ok(())
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub palette: Palette,
    pub devices: BTreeMap<String, Appearance>,
    pub collectors: BTreeMap<String, Source>,
    pub notifications: bool,
    pub threshold: u8,
    pub hide_offline: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            palette: Palette::default(),
            devices: BTreeMap::new(),
            collectors: BTreeMap::new(),
            notifications: true,
            threshold: 20,
            hide_offline: false,
        }
    }
}
impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let cfg: Self =
            toml::from_str(&fs::read_to_string(path)?).context("invalid configuration")?;
        ensure!(
            cfg.threshold <= 100
                && cfg
                    .collectors
                    .values()
                    .all(|s| (1..=3600).contains(&s.interval)),
            "invalid threshold or interval"
        );
        cfg.palette.validate()?;
        Ok(cfg)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let temp = path.with_extension("tmp");
        fs::write(&temp, toml::to_string_pretty(self)?)?;
        fs::rename(temp, path)?;
        Ok(())
    }
}
pub fn xdg(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(fallback))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub battery: Option<u8>,
    pub charging: bool,
    pub color: u32,
    pub digits: bool,
    pub visible: bool,
    pub low: bool,
}
impl View {
    pub fn new(key: String, d: &Device, cfg: &Config) -> Self {
        let a = cfg.devices.get(&key).cloned().unwrap_or_default();
        let name = if a.alias.trim().is_empty() {
            d.name.clone()
        } else {
            a.alias.clone()
        };
        let battery = d.battery.filter(|_| d.connected);
        let charging = d.connected && d.charging == Some(true);
        Self {
            key,
            name,
            kind: d.kind.clone(),
            status: d.status(),
            battery,
            charging,
            color: cfg.palette.color(battery, charging),
            digits: a.digits,
            visible: a.visible && (d.connected || !(a.hide_offline || cfg.hide_offline)),
            low: !charging && battery.is_some_and(|b| b <= cfg.threshold),
        }
    }
    pub fn label(&self) -> String {
        format!("{} · {}", self.name, self.status)
    }
}
