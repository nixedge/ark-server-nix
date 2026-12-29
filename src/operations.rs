/// The fixed action vocabulary shared by the terminal and web controllers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "web",
    derive(serde::Deserialize, serde::Serialize),
    serde(rename_all = "snake_case")
)]
pub enum Action {
    Start,
    Stop,
    Restart,
    CheckUpdates,
    Upgrade,
    Save,
    Restore,
}
impl Action {
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop and save",
            Self::Restart => "restart",
            Self::CheckUpdates => "check for updates",
            Self::Upgrade => "stop ALL maps, update ARK, then start each map sequentially",
            Self::Save => "save world",
            Self::Restore => {
                "stop this map, restore selected snapshot, then start if previously running"
            }
        }
    }
    pub(crate) fn service(self, map: &str) -> (&'static str, String) {
        let unit = match self {
            Self::CheckUpdates => "ark-update-check.service".into(),
            Self::Upgrade => "ark-upgrade.service".into(),
            Self::Save => format!("ark-save-{map}.service"),
            _ => format!("ark-{map}.service"),
        };
        (
            match self {
                Self::Stop => "stop",
                Self::Restart => "restart",
                _ => "start",
            },
            unit,
        )
    }
}
