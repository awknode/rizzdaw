//! Write parameter steps on the same undo stack as clip and mixer edits.
use super::Session;
use rizz_core::{DeviceKind, Passthrough, PluginInstanceId, Track};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const KEY: &str = "org.rizzdaw.live-params";
const LIMIT: usize = 1024;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    tick: i64,
    id: u32,
    value: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Steps {
    version: u8,
    instance: PluginInstanceId,
    points: Vec<Point>,
}

impl Steps {
    fn read(data: &Map<String, Value>, instance: PluginInstanceId) -> Result<Self, String> {
        let Some(raw) = data.get(KEY) else {
            return Ok(Self {
                version: 1,
                instance,
                points: vec![],
            });
        };
        let mut steps: Self = serde_json::from_value(raw.clone())
            .map_err(|_| "Unknown automation data · original preserved")?;
        if steps.version != 1
            || steps.points.len() > LIMIT
            || steps
                .points
                .iter()
                .any(|p| p.tick < 0 || !p.value.is_finite())
            || steps
                .points
                .windows(2)
                .any(|p| (p[0].tick, p[0].id) >= (p[1].tick, p[1].id))
        {
            return Err("Unsupported automation · original preserved".into());
        }
        if steps.points.is_empty() {
            steps.instance = instance;
        } else if steps.instance != instance {
            return Err("This track contains automation for another instrument. Restore the original instrument to edit it.".into());
        }
        Ok(steps)
    }

    fn change(&mut self, tick: i64, id: u32, value: Option<f64>) -> Result<(), String> {
        if tick < 0 || value.is_some_and(|v| !v.is_finite()) {
            return Err("Invalid automation point".into());
        }
        let index = self
            .points
            .binary_search_by_key(&(tick, id), |p| (p.tick, p.id));
        match (index, value) {
            (Ok(i), Some(value)) => self.points[i].value = value,
            (Ok(i), None) => {
                self.points.remove(i);
            }
            (Err(_), None) => return Err("No step at this position".into()),
            (Err(_), Some(_)) if self.points.len() >= LIMIT => {
                return Err("Track has 1,024 steps · remove one first".into());
            }
            (Err(i), Some(value)) => self.points.insert(i, Point { tick, id, value }),
        }
        Ok(())
    }
}

fn data(track: &Track) -> Result<Map<String, Value>, String> {
    serde_json::from_str(track.passthrough().as_json().unwrap_or("{}")).map_err(|e| e.to_string())
}

/// Shift instrument steps for a timeline edit without touching other fields.
/// Absent or unknown data is left opaque; unsupported versions block the edit.
pub(super) fn edit_timeline(
    track: &Track,
    edit: impl FnOnce(&mut Vec<(i64, u32, f64)>) -> Result<bool, String>,
) -> Result<Option<Passthrough>, String> {
    let mut data = data(track)?;
    let Some(raw) = data.get(KEY) else {
        return Ok(None);
    };
    let mut steps: Steps = serde_json::from_value(raw.clone())
        .map_err(|_| "Unknown automation data · original preserved")?;
    if steps.version != 1
        || steps.points.len() > LIMIT
        || steps
            .points
            .iter()
            .any(|p| p.tick < 0 || !p.value.is_finite())
        || steps
            .points
            .windows(2)
            .any(|p| (p[0].tick, p[0].id) >= (p[1].tick, p[1].id))
    {
        return Err("Unsupported automation · original preserved".into());
    }
    let mut points: Vec<_> = steps
        .points
        .iter()
        .map(|p| (p.tick, p.id, p.value))
        .collect();
    if !edit(&mut points)? {
        return Ok(None);
    }
    if points.len() > LIMIT
        || points.iter().any(|p| p.0 < 0 || !p.2.is_finite())
        || points
            .windows(2)
            .any(|p| (p[0].0, p[0].1) >= (p[1].0, p[1].1))
    {
        return Err("Unsupported automation · original preserved".into());
    }
    steps.points = points
        .into_iter()
        .map(|(tick, id, value)| Point { tick, id, value })
        .collect();
    data.insert(
        KEY.into(),
        serde_json::to_value(steps).map_err(|e| e.to_string())?,
    );
    Ok(Some(Passthrough::from_json(
        Value::Object(data).to_string(),
    )))
}

impl Session {
    fn instrument_track(&self, instance: PluginInstanceId) -> Result<&Track, String> {
        self.document()
            .tracks()
            .iter()
            .find(|t| {
                t.devices().first().is_some_and(
                    |d| matches!(d.kind(), DeviceKind::Clap {instance: id,..} if *id == instance),
                )
            })
            .map(AsRef::as_ref)
            .ok_or_else(|| "Instrument must be first in the chain".into())
    }

    pub(crate) fn parameter_steps(
        &self,
        instance: PluginInstanceId,
    ) -> Result<Vec<(i64, u32, f64)>, String> {
        let steps = Steps::read(&data(self.instrument_track(instance)?)?, instance)?;
        Ok(steps
            .points
            .iter()
            .map(|p| (p.tick, p.id, p.value))
            .collect())
    }

    pub(crate) fn write_parameter_step(
        &mut self,
        instance: PluginInstanceId,
        tick: i64,
        id: u32,
        value: Option<f64>,
    ) -> Result<(), String> {
        let target = self.instrument_track(instance)?.id();
        if let Some(v) = value {
            if !self
                .host()
                .instrument_automation_ids(instance)
                .contains(&id)
            {
                return Err("This parameter does not support automation".into());
            }
            let params = self
                .host()
                .generic_params(instance)
                .map_err(|e| e.to_string())?;
            if !params.iter().any(|p| {
                p.info.id == id
                    && p.is_editable()
                    && !p.info.is_stepped
                    && (p.info.min..=p.info.max).contains(&v)
            }) {
                return Err("Choose a continuous parameter and a value in its range".into());
            }
        }
        self.commit_mix("Edit instrument automation", None, None, |track| {
            if track.id() != target {
                return Ok(None);
            }
            let mut data = data(track)?;
            let mut steps = Steps::read(&data, instance)?;
            steps.change(tick, id, value)?;
            // An explicit empty list supersedes older project extensions on save.
            data.insert(
                KEY.into(),
                serde_json::to_value(steps).map_err(|e| e.to_string())?,
            );
            Ok(Some(Passthrough::from_json(
                Value::Object(data).to_string(),
            )))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_replace_by_parameter_and_protect_newer_projects() {
        let instance = PluginInstanceId::new();
        let mut steps = Steps::read(&Map::new(), instance).unwrap();
        for (tick, id, value) in [(400, 3, 0.4), (0, 3, 0.1), (0, 1, 0.2), (0, 3, 0.9)] {
            steps.change(tick, id, Some(value)).unwrap();
        }
        assert_eq!(steps.points.len(), 3);
        assert_eq!(steps.points[1].value, 0.9);
        steps.change(0, 1, None).unwrap();
        assert_eq!(steps.points[0].id, 3);
        assert!(steps.change(3, 2, Some(f64::NAN)).is_err());
        let mut map = Map::new();
        map.insert(KEY.into(), serde_json::to_value(&steps).unwrap());
        assert!(Steps::read(&map, PluginInstanceId::new()).is_err());
        map.get_mut(KEY).unwrap()["future"] = Value::Bool(true);
        assert!(Steps::read(&map, instance).is_err());
    }
}
