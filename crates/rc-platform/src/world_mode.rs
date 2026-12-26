//! Vanilla Singleplayer / Open-to-LAN world game mode.

/// Vanilla Singleplayer / Open-to-LAN Game Mode.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum WorldGameMode {
    Survival,
    Creative,
    Hardcore,
}

impl WorldGameMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Survival => Self::Creative,
            Self::Creative => Self::Hardcore,
            Self::Hardcore => Self::Survival,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Survival => "生存",
            Self::Creative => "创造",
            Self::Hardcore => "极限",
        }
    }

    pub fn server_prop_gamemode(self) -> &'static str {
        match self {
            Self::Survival | Self::Hardcore => "survival",
            Self::Creative => "creative",
        }
    }

    pub fn is_hardcore(self) -> bool {
        self == Self::Hardcore
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Creative => "creative",
            Self::Hardcore => "hardcore",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "creative" => Self::Creative,
            "hardcore" => Self::Hardcore,
            _ => Self::Survival,
        }
    }
}
