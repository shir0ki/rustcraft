//! Extended 1:1 Vanilla player physics helpers for real-server anti-cheat parity:
//! - Elytra glide aerodynamics & firework rocket boost
//! - Block slipperiness / movement modifiers (Ice, Blue Ice, Soul Sand, Honey, Cobweb)
//! - Ladder / Vine vertical climbing & Bubble Column buoyancy
//! - 1-block swimming posture bounding box height

/// Vanilla surface slipperiness factor (`0.6` default, `0.98` ice, `0.989` blue ice).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SurfaceKind {
    Normal,
    Ice,
    BlueIce,
    SoulSand,
    HoneyBlock,
    Cobweb,
    LadderOrVine,
    BubbleUp,
    BubbleDown,
}

impl SurfaceKind {
    pub fn slipperiness(self) -> f64 {
        match self {
            Self::Ice => 0.98,
            Self::BlueIce => 0.989,
            Self::SoulSand | Self::HoneyBlock => 0.4,
            Self::Cobweb => 0.25,
            _ => 0.6,
        }
    }

    pub fn horizontal_speed_mult(self) -> f64 {
        match self {
            Self::SoulSand | Self::HoneyBlock => 0.4,
            Self::Cobweb => 0.25,
            _ => 1.0,
        }
    }
}

/// Vanilla player collision hitbox height based on posture (standing 1.8, sneaking 1.5, swimming/elytra 0.6).
pub fn posture_hitbox_height(sneaking: bool, swimming: bool, elytra_flying: bool) -> f64 {
    if swimming || elytra_flying {
        0.6
    } else if sneaking {
        1.5
    } else {
        1.8
    }
}

/// Apply 1 tick (50 ms) of Vanilla Elytra gliding aerodynamics to velocity `[vx, vy, vz]`.
/// `look_dir` must be a unit vector `[lx, ly, lz]` matching the player's camera forward vector.
pub fn step_elytra_tick(vel: &mut [f64; 3], look_dir: [f64; 3], firework_boost: bool) {
    let gravity = 0.08_f64;
    let look_horiz = (look_dir[0] * look_dir[0] + look_dir[2] * look_dir[2]).sqrt();
    let vel_horiz = (vel[0] * vel[0] + vel[2] * vel[2]).sqrt();
    let cos_pitch_sq = (look_horiz * look_horiz).clamp(0.0, 1.0);

    // Pitch-dependent lift & gravity reduction (exact Vanilla LivingEntity.travel formula)
    vel[1] += gravity * (-1.0 + cos_pitch_sq * 0.75);

    if vel[1] < 0.0 && look_horiz > 0.001 {
        let lift = vel[1] * -0.1 * cos_pitch_sq;
        vel[1] += lift;
        vel[0] += look_dir[0] * lift / look_horiz;
        vel[2] += look_dir[2] * lift / look_horiz;
    }

    if look_dir[1] > 0.0 && look_horiz > 0.001 {
        // Pitching up converts horizontal speed into vertical climb
        let climb = vel_horiz * look_dir[1] * 0.04;
        vel[1] += climb * 3.2;
        vel[0] -= look_dir[0] * climb / look_horiz;
        vel[2] -= look_dir[2] * climb / look_horiz;
    }

    if look_horiz > 0.001 {
        vel[0] += (look_dir[0] / look_horiz * vel_horiz - vel[0]) * 0.1;
        vel[2] += (look_dir[2] / look_horiz * vel_horiz - vel[2]) * 0.1;
    }

    if firework_boost {
        vel[0] += look_dir[0] * 0.1 + (look_dir[0] * 1.5 - vel[0]) * 0.5;
        vel[1] += look_dir[1] * 0.1 + (look_dir[1] * 1.5 - vel[1]) * 0.5;
        vel[2] += look_dir[2] * 0.1 + (look_dir[2] * 1.5 - vel[2]) * 0.5;
    }

    // Vanilla Elytra air drag
    vel[0] *= 0.99;
    vel[1] *= 0.98;
    vel[2] *= 0.99;
}

/// Apply 1 tick of ladder/vine climbing or bubble-column vertical acceleration.
pub fn step_special_vertical(vel: &mut [f64; 3], surface: SurfaceKind, jump_or_forward: bool, sneaking: bool) {
    match surface {
        SurfaceKind::LadderOrVine => {
            vel[0] = vel[0].clamp(-0.15, 0.15);
            vel[2] = vel[2].clamp(-0.15, 0.15);
            if jump_or_forward {
                vel[1] = 0.2;
            } else if sneaking {
                vel[1] = 0.0;
            } else {
                vel[1] = vel[1].max(-0.15);
            }
        }
        SurfaceKind::BubbleUp => {
            vel[1] = (vel[1] + 0.06).min(0.7);
        }
        SurfaceKind::BubbleDown => {
            vel[1] = (vel[1] - 0.03).max(-0.3);
        }
        SurfaceKind::Cobweb => {
            vel[0] *= 0.25;
            vel[1] *= 0.05;
            vel[2] *= 0.25;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elytra_firework_boost_accelerates_along_look_vector() {
        let mut vel = [0.1, -0.05, 0.0];
        step_elytra_tick(&mut vel, [1.0, 0.0, 0.0], true);
        assert!(vel[0] > 0.7, "expected firework acceleration, got {}", vel[0]);
    }

    #[test]
    fn posture_heights_match_vanilla() {
        assert_eq!(posture_hitbox_height(false, false, false), 1.8);
        assert_eq!(posture_hitbox_height(true, false, false), 1.5);
        assert_eq!(posture_hitbox_height(false, true, false), 0.6);
        assert_eq!(posture_hitbox_height(false, false, true), 0.6);
    }
}
