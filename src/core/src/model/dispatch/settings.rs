use super::Change;
use crate::{Error, Model, RailMode, Settings};
use serde_json::Value;

impl Model {
    pub(super) fn set_setting(&mut self, key: String, value: Value) -> Result<Change, Error> {
        self.require_unowned(&key)?;
        self.settings.set(&key, value.clone())?;
        if key == "rail" {
            self.rail_override = None;
        }
        self.managed_settings.insert(key, value);
        Ok(Change::Durable)
    }
    pub(super) fn set_host_glyph(
        &mut self,
        host: String,
        icon: Option<String>,
        color: Option<String>,
    ) -> Result<Change, Error> {
        let host = host.trim().to_owned();
        let icon = icon
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let color = color
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let glyph = crate::HostGlyph { icon, color };
        crate::hosts::validate_entry(&host, &glyph)?;
        if self.is_host_glyph_owned(&host) {
            return Err(Error(format!("{host} is configured in Lua")));
        }
        let mut entries = self
            .managed_settings
            .get("host_glyphs")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(existing) = crate::hosts::find_key_ci(&entries, &host).map(str::to_owned) {
            entries.remove(&existing);
        }
        if !glyph.is_empty() {
            entries.insert(
                host,
                serde_json::to_value(&glyph).map_err(|error| Error(error.to_string()))?,
            );
        }
        if entries.is_empty() {
            self.managed_settings.remove("host_glyphs");
        } else {
            let value = Value::Object(entries);
            crate::hosts::validate(&value)?;
            self.managed_settings.insert("host_glyphs".into(), value);
        }
        self.rebuild_settings()?;
        Ok(Change::Durable)
    }
    pub(super) fn set_directory_title(
        &mut self,
        path: String,
        title: String,
    ) -> Result<Change, Error> {
        let key = crate::directories::valid_key(&path)?;
        let title = title.trim();
        let title = if title.is_empty() {
            None
        } else {
            Some(crate::directories::valid_title(title)?)
        };
        if self.is_directory_title_owned(&key) {
            return Err(Error(format!("{key} is configured in Lua")));
        }
        let mut entries = self
            .managed_settings
            .get("directory_titles")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(existing) =
            crate::directories::find_key_canonical(&entries, &key).map(str::to_owned)
        {
            entries.remove(&existing);
        }
        if let Some(title) = title {
            entries.insert(key, Value::String(title));
        }
        if entries.is_empty() {
            self.managed_settings.remove("directory_titles");
        } else {
            let value = Value::Object(entries);
            crate::directories::validate(&value)?;
            self.managed_settings
                .insert("directory_titles".into(), value);
        }
        self.rebuild_settings()?;
        Ok(Change::Durable)
    }
    pub(super) fn reset_setting(&mut self, key: String) -> Result<Change, Error> {
        self.require_unowned(&key)?;
        let value = Settings::default()
            .get(&key)
            .ok_or_else(|| Error(format!("Unknown setting: {key}")))?;
        self.managed_settings.remove(&key);
        if key == "rail" {
            self.rail_override = None;
        }
        self.settings.set(&key, value)?;
        Ok(Change::Durable)
    }
    pub(super) fn reset_settings(&mut self) -> Result<Change, Error> {
        self.managed_settings.clear();
        self.rail_override = None;
        self.rebuild_settings()?;
        Ok(Change::Durable)
    }
    // A session toggle: Lua keeps the startup value and nothing is written.
    pub(super) fn set_rail(&mut self, rail: RailMode) -> Change {
        self.rail_override = Some(rail);
        self.settings.rail = rail;
        Change::Memory
    }
    fn require_unowned(&self, key: &str) -> Result<(), Error> {
        if self.config_owned.contains(key) {
            Err(Error(format!("{key} is configured in Lua")))
        } else {
            Ok(())
        }
    }
}
