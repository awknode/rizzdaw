//! Desktop entry points for bundled styles. Never pass browser text as a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starter {
    Orchard,
    PressureLock,
}

impl Starter {
    pub fn lookup(id: &str) -> Option<Self> {
        match id {
            "minimal" => Some(Self::Orchard),
            "dubstep" => Some(Self::PressureLock),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Orchard => "Glass Orchard",
            Self::PressureLock => "Pressure Lock",
        }
    }

    pub fn command(self) -> [&'static str; 10] {
        let (id, key, bars) = match self {
            Self::Orchard => ("minimal", "Dm", "8"),
            Self::PressureLock => ("dubstep", "Fm", "64"),
        };
        [
            "new-song", "--style", id, "--key", key, "--bars", bars, "--seed", "7", "--out",
        ]
    }
}
