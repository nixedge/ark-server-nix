use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Read, Write};

pub const REQUEST_LIMIT: usize = 16 * 1024;
pub const RESPONSE_LIMIT: usize = 2 * 1024 * 1024;

pub use crate::operations::Action as Kind;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Action {
    pub kind: Kind,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_name: Option<String>,
}

impl Action {
    pub fn disruptive(&self) -> bool {
        matches!(
            self.kind,
            Kind::Stop | Kind::Restart | Kind::Upgrade | Kind::Restore
        )
    }
    pub fn targets(&self) -> super::ApiResult<Vec<String>> {
        use super::ApiError;
        if matches!(self.kind, Kind::CheckUpdates | Kind::Upgrade) {
            if self.target != "installation" || self.snapshot_name.is_some() {
                return Err(ApiError::bad("invalid installation action"));
            }
            return Ok(crate::MAPS.iter().map(|s| s.to_string()).collect());
        }
        if self.kind == Kind::Restore {
            if self.target == "all"
                || !self
                    .snapshot_name
                    .as_deref()
                    .is_some_and(crate::snapshots::valid_name)
            {
                return Err(ApiError::bad("choose one map and snapshot"));
            }
        } else if self.snapshot_name.is_some() {
            return Err(ApiError::bad("snapshot only allowed for restore"));
        }
        if self.target == "all" {
            return Ok(crate::MAPS.iter().map(|s| s.to_string()).collect());
        }
        if !crate::MAPS.contains(&self.target.as_str()) {
            return Err(ApiError::new(404, "unknown_map", "Unknown configured map"));
        }
        Ok(vec![self.target.clone()])
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submission {
    pub request_id: String,
    pub action: Action,
    #[serde(default)]
    pub preview_id: Option<String>,
    #[serde(default)]
    pub confirm_unknown_players: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    Logs {
        map: String,
    },
    Snapshots {
        map: String,
        cursor: Option<String>,
        limit: usize,
    },
    Preview {
        action: Action,
    },
    Submit {
        submission: Submission,
    },
    Operation {
        id: String,
    },
    Lookup {
        id: String,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub version: u8,
    pub request: Request,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Reply {
    pub status: u16,
    pub data: Value,
}

pub fn write_frame(
    stream: &mut impl Write,
    value: &impl Serialize,
    cap: usize,
) -> crate::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > cap {
        return Err("frame too large".into());
    }
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(&bytes)?;
    Ok(())
}
pub fn read_frame<T: serde::de::DeserializeOwned>(
    stream: &mut impl Read,
    cap: usize,
) -> crate::Result<T> {
    let mut len = [0; 4];
    stream.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > cap {
        return Err("frame too large".into());
    }
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_oversize_and_unknown_action_fields() {
        assert!(read_frame::<Value>(&mut &u32::MAX.to_be_bytes()[..], REQUEST_LIMIT).is_err());
        assert!(
            serde_json::from_str::<Action>(r#"{"kind":"start","target":"island","command":"sh"}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<Action>(r#"{"kind":"exec","target":"island"}"#).is_err());
    }
    #[test]
    fn validates_scope_without_accepting_aliases_or_units() {
        let action = |kind, target: &str| Action {
            kind,
            target: target.into(),
            snapshot_name: None,
        };
        assert!(action(Kind::Start, "ark-island.service").targets().is_err());
        assert!(action(Kind::Restore, "all").targets().is_err());
        assert!(action(Kind::Upgrade, "island").targets().is_err());
        assert_eq!(action(Kind::Start, "all").targets().unwrap().len(), 3);
    }
}
