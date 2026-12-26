#![forbid(unsafe_code)]
use crate::config::Config;
use chrono::{Datelike, Local};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

#[derive(Default, Serialize, Deserialize, Clone, Copy)]
pub struct Growth {
    pub stage: u8,
    last_day: i32,
    #[serde(default)]
    pub meals: [u8; 5],
}

impl Growth {
    fn advance(&mut self, day: i32) -> bool {
        if day <= self.last_day || self.stage >= 3 {
            return false;
        }
        self.last_day = day;
        self.stage += 1;
        true
    }
}

#[derive(Default)]
pub struct Garden {
    pub growth: Growth,
    path: Option<PathBuf>,
    today: i32,
}

impl Garden {
    pub fn load() -> Self {
        let path = Config::config_path().map(|p| p.with_file_name("pond-v1.toml"));
        Self::from_path(path)
    }

    fn from_path(path: Option<PathBuf>) -> Self {
        let mut garden = Self {
            path,
            today: Local::now().date_naive().num_days_from_ce(),
            ..Self::default()
        };
        if let Some(p) = &garden.path {
            match fs::read_to_string(p) {
                Ok(s) => match toml::from_str::<Growth>(&s) {
                    Ok(g) if g.stage <= 3 => garden.growth = g,
                    _ => {
                        log::warn!("花塘存档损坏，保留原文件，本次仅在内存中生长");
                        garden.path = None;
                    }
                },
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => {
                    log::warn!("无法读取花塘存档，保留原文件: {e}");
                    garden.path = None;
                }
            }
        }
        garden
    }

    pub fn refresh_day(&mut self) {
        self.today = Local::now().date_naive().num_days_from_ce();
    }

    pub fn ready(&self) -> bool {
        self.growth.stage < 3 && (self.today == 0 || self.today > self.growth.last_day)
    }

    pub fn care(&mut self) {
        self.refresh_day();
        let mut next = self.growth;
        if !next.advance(self.today) {
            return;
        }
        self.commit(next);
    }

    pub fn fed(&mut self, i: usize) {
        let mut next = self.growth;
        if next.meals[i] < 8 {
            next.meals[i] += 1;
            self.commit(next);
        }
    }

    fn commit(&mut self, next: Growth) {
        if let Some(path) = &self.path {
            let save = || -> io::Result<()> {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
                let body = toml::to_string(&next).map_err(io::Error::other)?;
                fs::write(&tmp, body)?;
                fs::rename(tmp, path)
            };
            if let Err(e) = save() {
                log::warn!("花塘进度未保存，可再次点击重试: {e}");
                return;
            }
        }
        self.growth = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reload_and_protect_broken_save() {
        let dir = std::env::temp_dir().join(format!("livedesk-garden-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("pond.toml");
        let open = || Garden::from_path(Some(file.clone()));
        let mut garden = open();
        garden.care();
        garden.fed(2);
        assert!(!garden.ready());
        let mut restored = open();
        assert_eq!(restored.growth.meals, [0, 0, 1, 0, 0]);
        restored.care();
        assert_eq!(restored.growth.stage, 1);
        fs::write(&file, "坏存档").unwrap();
        let mut broken = open();
        broken.care();
        assert_eq!(fs::read_to_string(&file).unwrap(), "坏存档");
        let mut unsavable = Garden {
            path: Some(file.join("nested")),
            ..Garden::default()
        };
        unsavable.care();
        assert_eq!(unsavable.growth.stage, 0);
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn care_once_per_day() {
        let mut g = Growth::default();
        for day in [10, 10, 9, 11] {
            g.advance(day);
        }
        assert_eq!(g.stage, 2);
        let mut restored: Growth = toml::from_str(&toml::to_string(&g).unwrap()).unwrap();
        assert!(!restored.advance(11));
        assert!(restored.advance(13));
        assert!(!restored.advance(15));
        assert_eq!(restored.stage, 3);
    }
}
