//! Local slash-command parser (`/weather`, `/gamemode`, `/give`, `/effect`,
//! `/shader`, `/time`, `/tp`, `/fly`, `/music`, `/save`, `/load`, `/connect`).

use rc_data::items::StatusEffectKind;

use crate::inventory::GameMode;
use crate::weather::WeatherKind;

pub enum CommandAction {
    SelectShader(Option<String>),
    ListShaders,
    SetUpscaler(Option<String>),
    SetGamemode(Option<GameMode>),
    SetWeather(Option<WeatherKind>),
    EffectGive(StatusEffectKind, f32),
    EffectClear,
    GiveItem(String, u8),
    ToggleMusic,
    ToggleFly,
    Respawn,
    SetDimension(rc_world::dimension::Dimension),
    SaveWorld,
    LoadWorld,
    SetSunAngle(f32, &'static str),
    Teleport(f64, f64, f64),
    Kill,
    SetBlock(i32, i32, i32, String),
    SetDifficulty(u8),
    Connect {
        host: String,
        port: u16,
        username: String,
    },
    ChatReply(String),
}

pub fn parse_host_port(arg: &str) -> (&str, u16) {
    match arg.rsplit_once(':') {
        Some((host, port_str)) => (host, port_str.parse().unwrap_or(25565)),
        None => (arg, 25565),
    }
}

pub fn parse_local_command(trimmed: &str) -> CommandAction {
    let Some(cmd) = trimmed.strip_prefix('/') else {
        return CommandAction::ChatReply(format!("<LOCAL> {trimmed}"));
    };
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    match parts.first().copied().unwrap_or("").to_ascii_lowercase().as_str() {
        "help" => CommandAction::ChatReply(
            "CMDS: /SHADER | /UPSCALER | /WEATHER | /GIVE | /GAMEMODE | /EFFECT | /TIME | /TP | /KILL | /SETBLOCK | /DIFFICULTY | /SAVE".to_owned(),
        ),
        "upscaler" | "fsr" | "taa" | "tsr" | "dlss" => {
            let arg = parts.get(1).map(|s| s.to_ascii_lowercase());
            CommandAction::SetUpscaler(arg)
        }
        "shader" | "shaders" | "bsl" => {
            match parts.get(1).copied().unwrap_or("").to_ascii_lowercase().as_str() {
                "" => CommandAction::SelectShader(None),
                "list" => CommandAction::ListShaders,
                "off" | "none" | "vanilla" => CommandAction::SelectShader(Some("vanilla".to_owned())),
                "on" | "bsl" => CommandAction::SelectShader(Some("bsl".to_owned())),
                other => CommandAction::SelectShader(Some(other.to_owned())),
            }
        }
        "gamemode" | "gm" => {
            let val = match parts.get(1).copied().unwrap_or("").to_ascii_lowercase().as_str() {
                "creative" | "c" | "1" => Some(GameMode::Creative),
                "survival" | "s" | "0" => Some(GameMode::Survival),
                _ => None,
            };
            CommandAction::SetGamemode(val)
        }
        "weather" => {
            let val = match parts.get(1).copied().unwrap_or("").to_ascii_lowercase().as_str() {
                "clear" | "sun" => Some(WeatherKind::Clear),
                "rain" => Some(WeatherKind::Rain),
                "thunder" | "storm" => Some(WeatherKind::Thunder),
                "" => None,
                _ => {
                    return CommandAction::ChatReply("USAGE: /WEATHER CLEAR|RAIN|THUNDER".to_owned());
                }
            };
            CommandAction::SetWeather(val)
        }
        "give" => {
            if let Some(id) = parts.get(1) {
                let count = parts
                    .get(2)
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(16)
                    .clamp(1, 64);
                CommandAction::GiveItem(id.to_ascii_lowercase(), count)
            } else {
                CommandAction::ChatReply("USAGE: /GIVE <ITEM_ID> [COUNT] (E.G. /GIVE TORCH 32)".to_owned())
            }
        }
        "effect" => match parts.get(1).copied().unwrap_or("").to_ascii_lowercase().as_str() {
            "clear" => CommandAction::EffectClear,
            "give" => {
                let name = parts.get(2).copied().unwrap_or("");
                let secs = if let Some(s) = parts.get(3) {
                    match s.parse::<f32>() {
                        Ok(v) if v.is_finite() && v > 0.0 => v,
                        _ => {
                            return CommandAction::ChatReply(
                                "USAGE: /EFFECT GIVE <NAME> [SECS > 0]".to_owned(),
                            );
                        }
                    }
                } else {
                    120.0
                };
                if let Some(kind) = StatusEffectKind::from_name(name) {
                    CommandAction::EffectGive(kind, secs)
                } else {
                    CommandAction::ChatReply("EFFECTS: SPEED JUMP NIGHT_VISION REGEN WATER HASTE".to_owned())
                }
            }
            _ => CommandAction::ChatReply("USAGE: /EFFECT GIVE <NAME> [SECS] | /EFFECT CLEAR".to_owned()),
        },
        "music" => CommandAction::ToggleMusic,
        "fly" => CommandAction::ToggleFly,
        "respawn" => CommandAction::Respawn,
        "dim" | "dimension" => match parts.get(1).copied().unwrap_or("").to_ascii_lowercase().as_str() {
            "overworld" | "ow" | "0" => CommandAction::SetDimension(rc_world::dimension::Dimension::Overworld),
            "nether" | "hell" | "1" => CommandAction::SetDimension(rc_world::dimension::Dimension::Nether),
            "end" | "the_end" | "2" => CommandAction::SetDimension(rc_world::dimension::Dimension::TheEnd),
            _ => CommandAction::ChatReply("USAGE: /DIM OVERWORLD|NETHER|END".to_owned()),
        },
        "save" => CommandAction::SaveWorld,
        "load" => CommandAction::LoadWorld,
        "time" => match parts.get(1).copied().unwrap_or("").to_ascii_lowercase().as_str() {
            "day" | "morning" => CommandAction::SetSunAngle(0.72, "DAY"),
            "noon" => CommandAction::SetSunAngle(1.48, "NOON"),
            "sunset" => CommandAction::SetSunAngle(0.08, "SUNSET"),
            "night" => CommandAction::SetSunAngle(4.71, "NIGHT"),
            _ => CommandAction::ChatReply("USAGE: /TIME DAY|NOON|SUNSET|NIGHT".to_owned()),
        },
        "tp" | "teleport" => {
            if parts.len() >= 4 {
                if let (Ok(x), Ok(y), Ok(z)) = (
                    parts[1].parse::<f64>(),
                    parts[2].parse::<f64>(),
                    parts[3].parse::<f64>(),
                ) {
                    if x.is_finite() && y.is_finite() && z.is_finite() {
                        return CommandAction::Teleport(
                            x.clamp(-30_000_000.0, 30_000_000.0),
                            y.clamp(-30_000_000.0, 30_000_000.0),
                            z.clamp(-30_000_000.0, 30_000_000.0),
                        );
                    }
                }
            }
            CommandAction::ChatReply("USAGE: /TP X Y Z".to_owned())
        }
        "kill" => CommandAction::Kill,
        "setblock" => {
            if parts.len() >= 5 {
                if let (Ok(x), Ok(y), Ok(z)) = (
                    parts[1].parse::<i32>(),
                    parts[2].parse::<i32>(),
                    parts[3].parse::<i32>(),
                ) {
                    return CommandAction::SetBlock(x, y, z, parts[4].to_ascii_lowercase());
                }
            }
            CommandAction::ChatReply("USAGE: /SETBLOCK X Y Z <BLOCK_ID>".to_owned())
        }
        "difficulty" => match parts.get(1).copied().unwrap_or("").to_ascii_lowercase().as_str() {
            "peaceful" | "p" | "0" => CommandAction::SetDifficulty(0),
            "easy" | "e" | "1" => CommandAction::SetDifficulty(1),
            "normal" | "n" | "2" => CommandAction::SetDifficulty(2),
            "hard" | "h" | "3" => CommandAction::SetDifficulty(3),
            _ => CommandAction::ChatReply("USAGE: /DIFFICULTY PEACEFUL|EASY|NORMAL|HARD".to_owned()),
        },
        "connect" => {
            if let Some(target) = parts.get(1) {
                let (host, port) = parse_host_port(target);
                let username = parts.get(2).copied().unwrap_or("RustCraftDev").to_owned();
                CommandAction::Connect {
                    host: host.to_owned(),
                    port,
                    username,
                }
            } else {
                CommandAction::ChatReply("USAGE: /CONNECT HOST[:PORT] [USERNAME]".to_owned())
            }
        }
        other => CommandAction::ChatReply(format!("UNKNOWN COMMAND: /{other} (TRY /HELP)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_weather_and_give_commands() {
        assert!(matches!(
            parse_local_command("/weather thunder"),
            CommandAction::SetWeather(Some(WeatherKind::Thunder))
        ));
        assert!(matches!(
            parse_local_command("/give torch 32"),
            CommandAction::GiveItem(ref id, 32) if id == "torch"
        ));
        assert!(matches!(
            parse_local_command("/shader list"),
            CommandAction::ListShaders
        ));
        assert!(matches!(
            parse_local_command("/shader vanilla"),
            CommandAction::SelectShader(Some(ref id)) if id == "vanilla"
        ));
        assert!(matches!(parse_local_command("/kill"), CommandAction::Kill));
        assert!(matches!(
            parse_local_command("/teleport 1 64 -2"),
            CommandAction::Teleport(1.0, 64.0, -2.0)
        ));
        assert!(matches!(
            parse_local_command("/setblock 10 70 10 stone"),
            CommandAction::SetBlock(10, 70, 10, ref id) if id == "stone"
        ));
        assert!(matches!(
            parse_local_command("/difficulty hard"),
            CommandAction::SetDifficulty(3)
        ));
    }
}
