//! Java-exclusive 3D debug wireframe overlays (`F3 + G` Chunk Borders, `F3 + B` Entity Hitboxes)
//! and remote multiplayer `BlockDestruction (0x06)` fracture crack wireframes.

/// Append a 3D axis-aligned wireframe box as line-list vertex positions `[[x, y, z]; 2]`.
pub fn push_aabb_lines(out: &mut Vec<[f32; 3]>, min: [f32; 3], max: [f32; 3]) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let edges: [([f32; 3], [f32; 3]); 12] = [
        ([x0, y0, z0], [x1, y0, z0]),
        ([x1, y0, z0], [x1, y0, z1]),
        ([x1, y0, z1], [x0, y0, z1]),
        ([x0, y0, z1], [x0, y0, z0]),
        ([x0, y1, z0], [x1, y1, z0]),
        ([x1, y1, z0], [x1, y1, z1]),
        ([x1, y1, z1], [x0, y1, z1]),
        ([x0, y1, z1], [x0, y1, z0]),
        ([x0, y0, z0], [x0, y1, z0]),
        ([x1, y0, z0], [x1, y1, z0]),
        ([x1, y0, z1], [x1, y1, z1]),
        ([x0, y0, z1], [x0, y1, z1]),
    ];
    for (a, b) in edges {
        out.push(a);
        out.push(b);
    }
}

/// Java `F3 + G`: Chunk border vertical pillars, surrounding 3x3 chunk corner guides,
/// 16-block subchunk horizontal rings, and 2-block current-subchunk elevation rings.
#[cfg(test)]
pub fn append_chunk_borders(out: &mut Vec<[f32; 3]>, player_pos: [f32; 3]) {
    if !player_pos.iter().all(|v| v.is_finite()) {
        return;
    }
    let cx = (player_pos[0].floor() as i32).div_euclid(16) * 16;
    let cz = (player_pos[2].floor() as i32).div_euclid(16) * 16;
    let x0 = cx as f32;
    let x1 = (cx + 16) as f32;
    let z0 = cz as f32;
    let z1 = (cz + 16) as f32;
    let min_y = (player_pos[1] - 48.0).max(-64.0);
    let max_y = (player_pos[1] + 64.0).min(320.0);

    // 4 chunk corner pillars + intermediate 4-block vertical guides on current chunk
    for step in [0.0f32, 4.0, 8.0, 12.0, 16.0] {
        out.push([x0 + step, min_y, z0]);
        out.push([x0 + step, max_y, z0]);
        out.push([x0 + step, min_y, z1]);
        out.push([x0 + step, max_y, z1]);
        if step > 0.0 && step < 16.0 {
            out.push([x0, min_y, z0 + step]);
            out.push([x0, max_y, z0 + step]);
            out.push([x1, min_y, z0 + step]);
            out.push([x1, max_y, z0 + step]);
        }
    }

    // F37 (v117): Surrounding 3x3 chunk outer corner pillars (vanilla F3+G red corner grid)
    for ox in [-16.0f32, 0.0, 16.0, 32.0] {
        for oz in [-16.0f32, 0.0, 16.0, 32.0] {
            if (ox == 0.0 || ox == 16.0) && (oz == 0.0 || oz == 16.0) {
                continue;
            }
            out.push([x0 + ox, min_y, z0 + oz]);
            out.push([x0 + ox, max_y, z0 + oz]);
        }
    }

    // Subchunk horizontal rings every 16 blocks across visible vertical span
    let base_sub_y = ((min_y as i32).div_euclid(16)) * 16;
    let mut y = base_sub_y as f32;
    while y <= max_y {
        out.push([x0, y, z0]);
        out.push([x1, y, z0]);
        out.push([x1, y, z0]);
        out.push([x1, y, z1]);
        out.push([x1, y, z1]);
        out.push([x0, y, z1]);
        out.push([x0, y, z1]);
        out.push([x0, y, z0]);
        y += 16.0;
    }

    // F37 (v117): 2-block horizontal sub-grid rings inside the player's current 16-block subchunk
    let cur_sub_y = (player_pos[1].floor() as i32).div_euclid(16) * 16;
    for dy in (2..16).step_by(2) {
        let ry = (cur_sub_y + dy) as f32;
        if ry >= min_y && ry <= max_y {
            out.push([x0, ry, z0]);
            out.push([x1, ry, z0]);
            out.push([x1, ry, z0]);
            out.push([x1, ry, z1]);
            out.push([x1, ry, z1]);
            out.push([x0, ry, z1]);
            out.push([x0, ry, z1]);
            out.push([x0, ry, z0]);
        }
    }
}

/// Java `F3 + B`: Entity hitboxes + eye-height ring + forward look ray.
#[cfg(test)]
pub fn append_entity_hitboxes(
    out: &mut Vec<[f32; 3]>,
    entities: &[([f32; 3], f32, f32, f32)], // (pos, width, height, yaw_rad)
) {
    for &(pos, width, height, yaw) in entities {
        append_entity_hitbox_3d(out, pos, width, height, yaw, 0.0);
    }
}

/// F37 (v117): Pitch-aware `F3 + B` single entity hitbox + eye-height ring + 3D look ray.
#[cfg(test)]
pub fn append_entity_hitbox_3d(
    out: &mut Vec<[f32; 3]>,
    pos: [f32; 3],
    width: f32,
    height: f32,
    yaw: f32,
    pitch: f32,
) {
    if !pos.iter().all(|v| v.is_finite())
        || !width.is_finite()
        || !height.is_finite()
        || !yaw.is_finite()
        || !pitch.is_finite()
    {
        return;
    }
    let hw = (width * 0.5).max(0.2);
    let h = height.max(0.4);
    push_aabb_lines(
        out,
        [pos[0] - hw, pos[1], pos[2] - hw],
        [pos[0] + hw, pos[1] + h, pos[2] + hw],
    );
    // N44/F37: Eye-level horizontal ring + 2.0-block 3D look ray (Vanilla F3+B)
    let eye_y = pos[1] + h * 0.85;
    let ex0 = pos[0] - hw - 0.01;
    let ex1 = pos[0] + hw + 0.01;
    let ez0 = pos[2] - hw - 0.01;
    let ez1 = pos[2] + hw + 0.01;
    out.push([ex0, eye_y, ez0]);
    out.push([ex1, eye_y, ez0]);
    out.push([ex1, eye_y, ez0]);
    out.push([ex1, eye_y, ez1]);
    out.push([ex1, eye_y, ez1]);
    out.push([ex0, eye_y, ez1]);
    out.push([ex0, eye_y, ez1]);
    out.push([ex0, eye_y, ez0]);
    let cos_p = pitch.cos();
    let dx = -yaw.sin() * cos_p * 2.0;
    let dy = -pitch.sin() * 2.0;
    let dz = yaw.cos() * cos_p * 2.0;
    out.push([pos[0], eye_y, pos[2]]);
    out.push([pos[0] + dx, eye_y + dy, pos[2] + dz]);
}

/// F37 (v117): Canonical `F3 + <key>` debug chord actions.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DebugChordAction {
    ToggleHitboxes,
    ToggleChunkBorders,
    ToggleAdvancedTooltips,
    ReloadResourcePacksAndAudio,
    ReloadAudioAndSubtitles,
    ReloadChunks,
    CopyCoords,
    ClearChat,
    DumpDiagnostics,
    InspectBlock,
    ShowHelp,
    ShowVersion,
    CycleGameModeWheel,
    CycleDebugGuiScale,
    CycleRenderDistance,
    ToggleCreativeSpectator,
    TogglePauseOnLostFocus,
}

/// F37 (v117): Map a physical key pressed while `F3` is held to its canonical debug chord action.
pub fn resolve_f3_chord(code: winit::keyboard::KeyCode) -> Option<DebugChordAction> {
    use winit::keyboard::KeyCode;
    match code {
        KeyCode::KeyB => Some(DebugChordAction::ToggleHitboxes),
        KeyCode::KeyG => Some(DebugChordAction::ToggleChunkBorders),
        KeyCode::KeyH => Some(DebugChordAction::ToggleAdvancedTooltips),
        KeyCode::KeyT => Some(DebugChordAction::ReloadResourcePacksAndAudio),
        KeyCode::KeyS => Some(DebugChordAction::ReloadAudioAndSubtitles),
        KeyCode::KeyA => Some(DebugChordAction::ReloadChunks),
        KeyCode::KeyC => Some(DebugChordAction::CopyCoords),
        KeyCode::KeyD => Some(DebugChordAction::ClearChat),
        KeyCode::KeyL => Some(DebugChordAction::DumpDiagnostics),
        KeyCode::KeyI => Some(DebugChordAction::InspectBlock),
        KeyCode::KeyQ => Some(DebugChordAction::ShowHelp),
        KeyCode::KeyV => Some(DebugChordAction::ShowVersion),
        KeyCode::F4 => Some(DebugChordAction::CycleGameModeWheel),
        KeyCode::F6 => Some(DebugChordAction::CycleDebugGuiScale),
        KeyCode::KeyF => Some(DebugChordAction::CycleRenderDistance),
        KeyCode::KeyN => Some(DebugChordAction::ToggleCreativeSpectator),
        KeyCode::KeyP => Some(DebugChordAction::TogglePauseOnLostFocus),
        _ => None,
    }
}

/// F37 (v117): Format vanilla Java `F3 + H` advanced item tooltip metadata lines.
pub fn format_advanced_item_tooltip(
    item_id: &str,
    durability: Option<(u32, u32)>,
    component_count: usize,
) -> Vec<String> {
    let mut lines = Vec::with_capacity(3);
    if let Some((cur, max)) = durability {
        if max > 0 {
            lines.push(format!("Durability: {cur} / {max}"));
        }
    }
    let namespaced = if item_id.contains(':') {
        item_id.to_owned()
    } else {
        format!("minecraft:{item_id}")
    };
    lines.push(namespaced);
    if component_count > 0 {
        lines.push(format!("{component_count} component(s)"));
    }
    lines
}

pub const COLOR_CHUNK_CORNER_RED: [f32; 4] = [0.98, 0.15, 0.15, 0.95];
pub const COLOR_CHUNK_OUTER_BLUE: [f32; 4] = [0.22, 0.45, 1.0, 0.90];
pub const COLOR_CHUNK_INNER_YELLOW: [f32; 4] = [1.0, 0.95, 0.22, 0.90];
pub const COLOR_HITBOX_WHITE: [f32; 4] = [1.0, 1.0, 1.0, 0.95];
pub const COLOR_HITBOX_EYE_RED: [f32; 4] = [0.98, 0.15, 0.15, 0.95];
pub const COLOR_HITBOX_LOOK_BLUE: [f32; 4] = [0.22, 0.48, 1.0, 0.95];
pub const COLOR_WORLD_BORDER_CYAN: [f32; 4] = [0.18, 0.85, 1.0, 0.85];
pub const COLOR_CRACK_DARK: [f32; 4] = [0.12, 0.08, 0.06, 0.82];

fn push_colored_aabb(
    out: &mut Vec<([f32; 3], [f32; 4])>,
    min: [f32; 3],
    max: [f32; 3],
    color: [f32; 4],
) {
    let mut pts = Vec::with_capacity(24);
    push_aabb_lines(&mut pts, min, max);
    for p in pts {
        out.push((p, color));
    }
}

/// Vanilla-colored `F3 + G` chunk borders:
/// - 4 chunk corner vertical pillars: Red
/// - Outer 3x3 chunk pillars & 16-block subchunk grid: Blue
/// - Current chunk inner 4-block vertical & 2-block horizontal guides: Yellow
pub fn append_chunk_borders_colored(out: &mut Vec<([f32; 3], [f32; 4])>, player_pos: [f32; 3]) {
    if !player_pos.iter().all(|v| v.is_finite()) {
        return;
    }
    let cx = (player_pos[0].floor() as i32).div_euclid(16) * 16;
    let cz = (player_pos[2].floor() as i32).div_euclid(16) * 16;
    let x0 = cx as f32;
    let x1 = (cx + 16) as f32;
    let z0 = cz as f32;
    let z1 = (cz + 16) as f32;
    let min_y = (player_pos[1] - 48.0).max(-64.0);
    let max_y = (player_pos[1] + 64.0).min(320.0);

    // 4 main chunk corners in red, intermediate 4-block vertical guides in yellow
    for step in [0.0f32, 4.0, 8.0, 12.0, 16.0] {
        let col = if step == 0.0 || step == 16.0 {
            COLOR_CHUNK_CORNER_RED
        } else {
            COLOR_CHUNK_INNER_YELLOW
        };
        out.push(([x0 + step, min_y, z0], col));
        out.push(([x0 + step, max_y, z0], col));
        out.push(([x0 + step, min_y, z1], col));
        out.push(([x0 + step, max_y, z1], col));
        if step > 0.0 && step < 16.0 {
            out.push(([x0, min_y, z0 + step], COLOR_CHUNK_INNER_YELLOW));
            out.push(([x0, max_y, z0 + step], COLOR_CHUNK_INNER_YELLOW));
            out.push(([x1, min_y, z0 + step], COLOR_CHUNK_INNER_YELLOW));
            out.push(([x1, max_y, z0 + step], COLOR_CHUNK_INNER_YELLOW));
        }
    }

    // Surrounding 3x3 chunk outer pillars in blue
    for ox in [-16.0f32, 0.0, 16.0, 32.0] {
        for oz in [-16.0f32, 0.0, 16.0, 32.0] {
            if (ox == 0.0 || ox == 16.0) && (oz == 0.0 || oz == 16.0) {
                continue;
            }
            out.push(([x0 + ox, min_y, z0 + oz], COLOR_CHUNK_OUTER_BLUE));
            out.push(([x0 + ox, max_y, z0 + oz], COLOR_CHUNK_OUTER_BLUE));
        }
    }

    // 16-block subchunk horizontal rings in blue
    let base_sub_y = ((min_y as i32).div_euclid(16)) * 16;
    let mut y = base_sub_y as f32;
    while y <= max_y {
        for (a, b) in [
            ([x0, y, z0], [x1, y, z0]),
            ([x1, y, z0], [x1, y, z1]),
            ([x1, y, z1], [x0, y, z1]),
            ([x0, y, z1], [x0, y, z0]),
        ] {
            out.push((a, COLOR_CHUNK_OUTER_BLUE));
            out.push((b, COLOR_CHUNK_OUTER_BLUE));
        }
        y += 16.0;
    }

    // 2-block horizontal rings inside current subchunk in yellow
    let cur_sub_y = (player_pos[1].floor() as i32).div_euclid(16) * 16;
    for dy in (2..16).step_by(2) {
        let ry = (cur_sub_y + dy) as f32;
        if ry >= min_y && ry <= max_y {
            for (a, b) in [
                ([x0, ry, z0], [x1, ry, z0]),
                ([x1, ry, z0], [x1, ry, z1]),
                ([x1, ry, z1], [x0, ry, z1]),
                ([x0, ry, z1], [x0, ry, z0]),
            ] {
                out.push((a, COLOR_CHUNK_INNER_YELLOW));
                out.push((b, COLOR_CHUNK_INNER_YELLOW));
            }
        }
    }
}

/// Vanilla-colored `F3 + B` entity hitboxes:
/// - Bounding box: White
/// - Eye-height horizontal ring: Red
/// - Forward look vector: Blue
pub fn append_entity_hitboxes_colored(
    out: &mut Vec<([f32; 3], [f32; 4])>,
    entities: &[([f32; 3], f32, f32, f32)],
) {
    for &(pos, width, height, yaw) in entities {
        if !pos.iter().all(|v| v.is_finite())
            || !width.is_finite()
            || !height.is_finite()
            || !yaw.is_finite()
        {
            continue;
        }
        let hw = (width * 0.5).max(0.2);
        let h = height.max(0.4);
        push_colored_aabb(
            out,
            [pos[0] - hw, pos[1], pos[2] - hw],
            [pos[0] + hw, pos[1] + h, pos[2] + hw],
            COLOR_HITBOX_WHITE,
        );
        let eye_y = pos[1] + h * 0.85;
        let ex0 = pos[0] - hw - 0.01;
        let ex1 = pos[0] + hw + 0.01;
        let ez0 = pos[2] - hw - 0.01;
        let ez1 = pos[2] + hw + 0.01;
        for (a, b) in [
            ([ex0, eye_y, ez0], [ex1, eye_y, ez0]),
            ([ex1, eye_y, ez0], [ex1, eye_y, ez1]),
            ([ex1, eye_y, ez1], [ex0, eye_y, ez1]),
            ([ex0, eye_y, ez1], [ex0, eye_y, ez0]),
        ] {
            out.push((a, COLOR_HITBOX_EYE_RED));
            out.push((b, COLOR_HITBOX_EYE_RED));
        }
        let look_x = -yaw.sin() * 2.0;
        let look_z = yaw.cos() * 2.0;
        out.push(([pos[0], eye_y, pos[2]], COLOR_HITBOX_LOOK_BLUE));
        out.push((
            [pos[0] + look_x, eye_y, pos[2] + look_z],
            COLOR_HITBOX_LOOK_BLUE,
        ));
    }
}

/// Remote multiplayer `BlockDestruction (0x06)` fracture lines scaled by break stage `0..=9`.
pub fn append_block_crack_wireframes(out: &mut Vec<[f32; 3]>, cracks: &[([i32; 3], u8)]) {
    for &([bx, by, bz], stage) in cracks {
        let s = (stage.min(9) as f32 + 1.0) / 10.0;
        let eps = 0.006;
        let x0 = bx as f32 - eps;
        let y0 = by as f32 - eps;
        let z0 = bz as f32 - eps;
        let x1 = bx as f32 + 1.0 + eps;
        let y1 = by as f32 + 1.0 + eps;
        let z1 = bz as f32 + 1.0 + eps;
        push_aabb_lines(out, [x0, y0, z0], [x1, y1, z1]);

        // Diagonal crack X-lines expanding with break stage on all 6 faces
        let pad = (1.0 - s) * 0.42;
        let cx0 = x0 + pad;
        let cx1 = x1 - pad;
        let cy0 = y0 + pad;
        let cy1 = y1 - pad;
        let cz0 = z0 + pad;
        let cz1 = z1 - pad;
        // Top & bottom X
        out.push([cx0, y1, cz0]);
        out.push([cx1, y1, cz1]);
        out.push([cx1, y1, cz0]);
        out.push([cx0, y1, cz1]);
        // North & South X
        out.push([cx0, cy0, z0]);
        out.push([cx1, cy1, z0]);
        out.push([cx1, cy0, z0]);
        out.push([cx0, cy1, z0]);
        out.push([cx0, cy0, z1]);
        out.push([cx1, cy1, z1]);
        out.push([cx1, cy0, z1]);
        out.push([cx0, cy1, z1]);
        // East & West X
        out.push([x0, cy0, cz0]);
        out.push([x0, cy1, cz1]);
        out.push([x0, cy1, cz0]);
        out.push([x0, cy0, cz1]);
        out.push([x1, cy0, cz0]);
        out.push([x1, cy1, cz1]);
        out.push([x1, cy1, cz0]);
        out.push([x1, cy0, cz1]);
    }
}

/// Format real-time camera-origin BFS section occlusion metrics for the Java `F3` debug HUD.
pub fn format_section_occlusion_line(stats: rc_mesh::OcclusionStats) -> String {
    format!(
        "Sections: {}/{}/{} (Occluded: {:.1}%)",
        stats.drawn,
        stats.frustum,
        stats.total,
        stats.occluded_pct()
    )
}

/// R69 (v69): Capacity of the allocation-free 120-frame F3 performance profiler ring buffer.
pub const FRAME_METRICS_CAPACITY: usize = 120;

/// R69 (v69): Real-time renderer and background meshing snapshot displayed in the F3 profiler.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfilerSnapshot {
    pub draw_calls: u32,
    pub visible_sections: usize,
    pub total_sections: usize,
    pub arena_used_bytes: usize,
    pub arena_capacity_bytes: usize,
    pub mesh_queue_depth: usize,
}

impl ProfilerSnapshot {
    /// GpuArena VRAM utilization percentage (`0.0..=100.0`).
    #[inline]
    pub fn arena_utilization_pct(&self) -> f32 {
        if self.arena_capacity_bytes == 0 {
            0.0
        } else {
            ((self.arena_used_bytes as f64 / self.arena_capacity_bytes as f64) * 100.0)
                .clamp(0.0, 100.0) as f32
        }
    }

    #[inline]
    pub fn arena_used_mib(&self) -> f32 {
        self.arena_used_bytes as f32 / (1024.0 * 1024.0)
    }

    #[inline]
    pub fn arena_capacity_mib(&self) -> f32 {
        self.arena_capacity_bytes as f32 / (1024.0 * 1024.0)
    }
}

/// R69 (v69): Allocation-free 120-frame telemetry ring buffer recording total frame time (ms),
/// per-stage breakdown (`Net+Sim`, `Mesh Upload`, `Render Build`, `GPU Submit`), and live GPU/mesh counters.
pub struct FrameMetricsRing {
    pub visible: bool,
    pub snapshot: ProfilerSnapshot,
    total_ms: [f32; FRAME_METRICS_CAPACITY],
    net_sim_ms: [f32; FRAME_METRICS_CAPACITY],
    mesh_upload_ms: [f32; FRAME_METRICS_CAPACITY],
    render_build_ms: [f32; FRAME_METRICS_CAPACITY],
    gpu_submit_ms: [f32; FRAME_METRICS_CAPACITY],
    head: usize,
    count: usize,
}

impl Default for FrameMetricsRing {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameMetricsRing {
    pub const fn new() -> Self {
        Self {
            visible: false,
            snapshot: ProfilerSnapshot {
                draw_calls: 0,
                visible_sections: 0,
                total_sections: 0,
                arena_used_bytes: 0,
                arena_capacity_bytes: 0,
                mesh_queue_depth: 0,
            },
            total_ms: [0.0; FRAME_METRICS_CAPACITY],
            net_sim_ms: [0.0; FRAME_METRICS_CAPACITY],
            mesh_upload_ms: [0.0; FRAME_METRICS_CAPACITY],
            render_build_ms: [0.0; FRAME_METRICS_CAPACITY],
            gpu_submit_ms: [0.0; FRAME_METRICS_CAPACITY],
            head: 0,
            count: 0,
        }
    }

    #[inline]
    pub fn push_frame(
        &mut self,
        total_ms: f32,
        net_sim_ms: f32,
        mesh_upload_ms: f32,
        render_build_ms: f32,
        gpu_submit_ms: f32,
    ) {
        let i = self.head;
        self.total_ms[i] = total_ms.clamp(0.05, 500.0);
        self.net_sim_ms[i] = net_sim_ms.max(0.0);
        self.mesh_upload_ms[i] = mesh_upload_ms.max(0.0);
        self.render_build_ms[i] = render_build_ms.max(0.0);
        self.gpu_submit_ms[i] = gpu_submit_ms.max(0.0);
        self.head = (i + 1) % FRAME_METRICS_CAPACITY;
        if self.count < FRAME_METRICS_CAPACITY {
            self.count += 1;
        }
    }

    #[inline]
    pub fn update_snapshot(&mut self, snapshot: ProfilerSnapshot) {
        self.snapshot = snapshot;
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Chronological sample accessor (`0` = oldest, `len() - 1` = newest).
    #[inline]
    pub fn total_ms_at(&self, chrono_idx: usize) -> f32 {
        if self.count == 0 || chrono_idx >= self.count {
            return 0.0;
        }
        let start = if self.count == FRAME_METRICS_CAPACITY {
            self.head
        } else {
            0
        };
        self.total_ms[(start + chrono_idx) % FRAME_METRICS_CAPACITY]
    }

    /// Latest recorded `(total_ms, net_sim_ms, mesh_upload_ms, render_build_ms, gpu_submit_ms)`.
    #[inline]
    pub fn latest_breakdown(&self) -> (f32, f32, f32, f32, f32) {
        if self.count == 0 {
            return (0.0, 0.0, 0.0, 0.0, 0.0);
        }
        let idx = (self.head + FRAME_METRICS_CAPACITY - 1) % FRAME_METRICS_CAPACITY;
        (
            self.total_ms[idx],
            self.net_sim_ms[idx],
            self.mesh_upload_ms[idx],
            self.render_build_ms[idx],
            self.gpu_submit_ms[idx],
        )
    }

    /// Mean frame time (ms) over active ring entries.
    pub fn avg_ms(&self) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        let mut sum = 0.0f32;
        for i in 0..self.count {
            sum += self.total_ms_at(i);
        }
        sum / (self.count as f32)
    }

    /// Average FPS derived from mean frame time.
    pub fn avg_fps(&self) -> f32 {
        let avg = self.avg_ms();
        if avg > 0.001 { 1000.0 / avg } else { 0.0 }
    }

    /// 1% Low FPS (99th percentile worst frame time), computed entirely on the stack with 0 heap allocations.
    pub fn one_percent_low_fps(&self) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        let mut sorted = [0.0f32; FRAME_METRICS_CAPACITY];
        for (i, slot) in sorted.iter_mut().enumerate().take(self.count) {
            *slot = self.total_ms_at(i);
        }
        let slice = &mut sorted[..self.count];
        slice.sort_unstable_by(|a, b| a.total_cmp(b));
        // Average of the slowest 1% (at least 1 sample, up to ceil(count * 0.01))
        let tail_n = ((self.count as f32) * 0.01).ceil().max(1.0) as usize;
        let start = self.count.saturating_sub(tail_n);
        let mut sum = 0.0f32;
        for &v in &slice[start..] {
            sum += v;
        }
        let p99_ms = sum / ((self.count - start).max(1) as f32);
        if p99_ms > 0.001 { 1000.0 / p99_ms } else { 0.0 }
    }
}

/// F38 (v118): Maximum number of recent error entries retained in diagnostics ring.
pub const MAX_RECENT_DIAG_ERRORS: usize = 64;

/// F38 (v118): Snapshot of runtime diagnostic counters and recent errors for `diag_report.txt`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DiagnosticSnapshot {
    pub missing_textures: Vec<String>,
    pub missing_models: Vec<String>,
    pub unknown_entities: Vec<String>,
    pub recent_errors: Vec<String>,
}

impl DiagnosticSnapshot {
    /// Format a structured plain-text diagnostic report for `diagnostics/diag_report.txt`.
    pub fn format_report(
        &self,
        trigger: &str,
        screenshot_hint: Option<&std::path::Path>,
    ) -> String {
        let mut out = String::new();
        out.push_str(
            "=== RustCraft Diagnostic Report ===
",
        );
        out.push_str(&format!(
            "Version: RustCraft {} (Protocol {})
",
            rc_data::VANILLA_VERSION,
            rc_data::DEFAULT_PROTOCOL_VERSION
        ));
        out.push_str(&format!(
            "Platform: {}
",
            crate::platform::platform_label()
        ));
        out.push_str(&format!(
            "Trigger: {trigger}
"
        ));
        if let Some(shot) = screenshot_hint {
            out.push_str(&format!(
                "Screenshot: {}
",
                shot.display()
            ));
        }
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push_str(&format!(
            "TimestampUnix: {now_secs}

"
        ));

        out.push_str(&format!(
            "[Missing Textures ({})]
",
            self.missing_textures.len()
        ));
        if self.missing_textures.is_empty() {
            out.push_str(
                "  (none)
",
            );
        } else {
            for item in &self.missing_textures {
                out.push_str(&format!(
                    "  - {item}
"
                ));
            }
        }
        out.push('\n');

        out.push_str(&format!(
            "[Missing Models ({})]
",
            self.missing_models.len()
        ));
        if self.missing_models.is_empty() {
            out.push_str(
                "  (none)
",
            );
        } else {
            for item in &self.missing_models {
                out.push_str(&format!(
                    "  - {item}
"
                ));
            }
        }
        out.push('\n');

        out.push_str(&format!(
            "[Unknown Entities ({})]
",
            self.unknown_entities.len()
        ));
        if self.unknown_entities.is_empty() {
            out.push_str(
                "  (none)
",
            );
        } else {
            for item in &self.unknown_entities {
                out.push_str(&format!(
                    "  - {item}
"
                ));
            }
        }
        out.push('\n');

        out.push_str(&format!(
            "[Recent Errors ({})]
",
            self.recent_errors.len()
        ));
        if self.recent_errors.is_empty() {
            out.push_str(
                "  (none)
",
            );
        } else {
            for err in &self.recent_errors {
                out.push_str(&format!(
                    "  - {err}
"
                ));
            }
        }
        out
    }
}

#[derive(Default)]
struct DiagnosticsCollector {
    missing_textures: std::collections::BTreeSet<String>,
    missing_models: std::collections::BTreeSet<String>,
    unknown_entities: std::collections::BTreeSet<String>,
    recent_errors: std::collections::VecDeque<String>,
}

fn diag_store() -> &'static std::sync::Mutex<DiagnosticsCollector> {
    static STORE: std::sync::OnceLock<std::sync::Mutex<DiagnosticsCollector>> =
        std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Mutex::new(DiagnosticsCollector::default()))
}

pub fn record_missing_texture(name: impl Into<String>) {
    if let Ok(mut guard) = diag_store().lock() {
        guard.missing_textures.insert(name.into());
    }
}

pub fn record_missing_model(name: impl Into<String>) {
    if let Ok(mut guard) = diag_store().lock() {
        guard.missing_models.insert(name.into());
    }
}

pub fn record_unknown_entity(entity_desc: impl Into<String>) {
    if let Ok(mut guard) = diag_store().lock() {
        guard.unknown_entities.insert(entity_desc.into());
    }
}

pub fn record_recent_error(message: impl Into<String>) {
    if let Ok(mut guard) = diag_store().lock() {
        if guard.recent_errors.len() >= MAX_RECENT_DIAG_ERRORS {
            guard.recent_errors.pop_front();
        }
        guard.recent_errors.push_back(message.into());
    }
}

/// F38 (v118): Populate missing texture and missing compiled model diagnostics from `BlockRegistry`.
pub fn collect_registry_diagnostics(registry: &rc_world::BlockRegistry) {
    let compiled = registry.compiled_models();
    for id in 0..registry.len() {
        let sid = rc_world::BlockStateId(id as u32);
        let props = registry.get(sid);
        if props.shape == rc_world::BlockShape::Empty {
            continue;
        }
        if props.face_tiles.is_none() {
            record_missing_texture(props.name.clone());
        }
        if let Some(table) = compiled {
            if table.get(sid).is_none() {
                record_missing_model(props.name.clone());
            }
        } else {
            record_missing_model(props.name.clone());
        }
    }
}

pub fn snapshot_diagnostics() -> DiagnosticSnapshot {
    match diag_store().lock() {
        Ok(guard) => DiagnosticSnapshot {
            missing_textures: guard.missing_textures.iter().cloned().collect(),
            missing_models: guard.missing_models.iter().cloned().collect(),
            unknown_entities: guard.unknown_entities.iter().cloned().collect(),
            recent_errors: guard.recent_errors.iter().cloned().collect(),
        },
        Err(_) => DiagnosticSnapshot {
            recent_errors: vec!["diagnostics mutex poisoned".to_owned()],
            ..DiagnosticSnapshot::default()
        },
    }
}

/// Structured runtime metadata written into `diagnostics/diag_report.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiagReportMeta {
    pub adapter_name: String,
    pub backend: String,
    pub offscreen_width: u32,
    pub offscreen_height: u32,
    pub real_3d_rendered: bool,
    pub atlas_from_vanilla_jar: bool,
    pub registry_block_count: usize,
}

/// Machine-readable diagnostic report written to `<base_dir>/diagnostics/diag_report.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagReportJson {
    pub timestamp_unix_secs: u64,
    pub trigger: String,
    pub screenshot: Option<String>,
    pub meta: DiagReportMeta,
    pub missing_textures: Vec<String>,
    pub missing_models: Vec<String>,
    pub unknown_entities: Vec<String>,
    pub recent_errors: Vec<String>,
}

fn json_escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_str_array(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| json_escape_str(s)).collect();
    format!("[{}]", inner.join(", "))
}

impl DiagReportJson {
    pub fn to_json_pretty(&self) -> String {
        let shot = match &self.screenshot {
            Some(s) => json_escape_str(s),
            None => "null".to_owned(),
        };
        format!(
            "{{\n  \"timestamp_unix_secs\": {},\n  \"trigger\": {},\n  \"screenshot\": {},\n  \"meta\": {{\n    \"adapter_name\": {},\n    \"backend\": {},\n    \"offscreen_width\": {},\n    \"offscreen_height\": {},\n    \"real_3d_rendered\": {},\n    \"atlas_from_vanilla_jar\": {},\n    \"registry_block_count\": {}\n  }},\n  \"missing_textures\": {},\n  \"missing_models\": {},\n  \"unknown_entities\": {},\n  \"recent_errors\": {}\n}}\n",
            self.timestamp_unix_secs,
            json_escape_str(&self.trigger),
            shot,
            json_escape_str(&self.meta.adapter_name),
            json_escape_str(&self.meta.backend),
            self.meta.offscreen_width,
            self.meta.offscreen_height,
            self.meta.real_3d_rendered,
            self.meta.atlas_from_vanilla_jar,
            self.meta.registry_block_count,
            json_str_array(&self.missing_textures),
            json_str_array(&self.missing_models),
            json_str_array(&self.unknown_entities),
            json_str_array(&self.recent_errors),
        )
    }
}

/// F38 (v118): Atomically write `<base_dir>/diagnostics/diag_report.txt` and `diag_report.json`.
pub fn write_diag_report(
    base_dir: &std::path::Path,
    trigger: &str,
    screenshot_hint: Option<&std::path::Path>,
) -> Result<(std::path::PathBuf, DiagnosticSnapshot), String> {
    write_diag_report_with_meta(
        base_dir,
        trigger,
        screenshot_hint,
        &DiagReportMeta::default(),
    )
}

/// Atomically write both `diagnostics/diag_report.txt` and structured `diagnostics/diag_report.json`.
pub fn write_diag_report_with_meta(
    base_dir: &std::path::Path,
    trigger: &str,
    screenshot_hint: Option<&std::path::Path>,
    meta: &DiagReportMeta,
) -> Result<(std::path::PathBuf, DiagnosticSnapshot), String> {
    let diag_dir = crate::capture::diagnostics_dir(base_dir);
    std::fs::create_dir_all(&diag_dir).map_err(|e| {
        format!(
            "failed to create diagnostics dir '{}': {e}",
            diag_dir.display()
        )
    })?;
    let snapshot = snapshot_diagnostics();
    let content = snapshot.format_report(trigger, screenshot_hint);
    let report_path = diag_dir.join("diag_report.txt");
    let tmp_path = diag_dir.join(format!(".diag_report.{}.tmp", std::process::id()));
    std::fs::write(&tmp_path, content.as_bytes()).map_err(|e| {
        format!(
            "failed to write temp diag report '{}': {e}",
            tmp_path.display()
        )
    })?;
    if let Err(e) = crate::platform::atomic_replace_file(&tmp_path, &report_path) {
        return Err(format!(
            "failed to rename diag report '{}': {e}",
            report_path.display()
        ));
    }

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let json_doc = DiagReportJson {
        timestamp_unix_secs: ts,
        trigger: trigger.to_owned(),
        screenshot: screenshot_hint.map(|p| p.display().to_string()),
        meta: meta.clone(),
        missing_textures: snapshot.missing_textures.clone(),
        missing_models: snapshot.missing_models.clone(),
        unknown_entities: snapshot.unknown_entities.clone(),
        recent_errors: snapshot.recent_errors.clone(),
    };
    let json_bytes = json_doc.to_json_pretty().into_bytes();
    {
        let json_path = diag_dir.join("diag_report.json");
        let json_tmp = diag_dir.join(format!(".diag_report_json.{}.tmp", std::process::id()));
        if std::fs::write(&json_tmp, &json_bytes).is_ok() {
            let _ = crate::platform::atomic_replace_file(&json_tmp, &json_path);
        }
    }
    Ok((report_path, snapshot))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_borders_and_hitboxes_emit_even_line_pairs() {
        let mut lines = Vec::new();
        append_chunk_borders(&mut lines, [17.3, 64.0, -5.2]);
        assert!(!lines.is_empty());
        assert_eq!(lines.len() % 2, 0);

        let mut hb = Vec::new();
        append_entity_hitboxes(&mut hb, &[([0.0, 64.0, 0.0], 0.6, 1.8, 0.0)]);
        assert_eq!(hb.len(), 34); // 12 box edges (24) + 4 eye-height ring edges (8) + 1 look ray (2)
    }

    #[test]
    fn frame_metrics_ring_tracks_120_frames_1pct_low_and_snapshot() {
        let mut ring = FrameMetricsRing::new();
        for i in 0..200 {
            let ms = if i % 60 == 0 { 40.0 } else { 8.0 };
            ring.push_frame(ms, 1.0, 1.5, 2.5, 3.0);
        }
        assert_eq!(FRAME_METRICS_CAPACITY, 120);
        assert_eq!(ring.len(), 120);
        assert!(ring.avg_fps() > 100.0);
        assert!(ring.one_percent_low_fps() < 30.0);

        ring.update_snapshot(ProfilerSnapshot {
            draw_calls: 12,
            visible_sections: 180,
            total_sections: 420,
            arena_used_bytes: 16 * 1024 * 1024,
            arena_capacity_bytes: 64 * 1024 * 1024,
            mesh_queue_depth: 7,
        });
        assert!((ring.snapshot.arena_utilization_pct() - 25.0).abs() < 0.01);
        assert_eq!(ring.snapshot.draw_calls, 12);
        assert_eq!(ring.snapshot.mesh_queue_depth, 7);
    }

    #[test]
    fn f37_debug_chords_3d_look_ray_and_advanced_tooltips() {
        use winit::keyboard::KeyCode;
        assert_eq!(
            resolve_f3_chord(KeyCode::KeyB),
            Some(DebugChordAction::ToggleHitboxes)
        );
        assert_eq!(
            resolve_f3_chord(KeyCode::KeyG),
            Some(DebugChordAction::ToggleChunkBorders)
        );
        assert_eq!(
            resolve_f3_chord(KeyCode::KeyH),
            Some(DebugChordAction::ToggleAdvancedTooltips)
        );
        assert_eq!(
            resolve_f3_chord(KeyCode::KeyT),
            Some(DebugChordAction::ReloadResourcePacksAndAudio)
        );
        assert_eq!(
            resolve_f3_chord(KeyCode::KeyS),
            Some(DebugChordAction::ReloadAudioAndSubtitles)
        );

        let mut hb_nan = Vec::new();
        append_entity_hitboxes(&mut hb_nan, &[([f32::NAN, 64.0, 0.0], 0.6, 1.8, 0.0)]);
        assert!(hb_nan.is_empty());

        let mut hb_3d = Vec::new();
        append_entity_hitbox_3d(
            &mut hb_3d,
            [0.0, 64.0, 0.0],
            0.6,
            1.8,
            0.0,
            std::f32::consts::FRAC_PI_2,
        );
        assert_eq!(hb_3d.len(), 34);
        let tip = hb_3d[33];
        assert!((tip[1] - (64.0 + 1.8 * 0.85 - 2.0)).abs() < 1e-3);

        let tt = format_advanced_item_tooltip("diamond_pickaxe", Some((1200, 1561)), 4);
        assert_eq!(
            tt,
            vec![
                "Durability: 1200 / 1561",
                "minecraft:diamond_pickaxe",
                "4 component(s)"
            ]
        );
    }

    #[test]
    fn f38_diagnostics_report_writes_all_four_sections() {
        record_missing_texture("minecraft:missing_test_tex");
        record_missing_model("minecraft:missing_test_model");
        record_unknown_entity("entity_type=9999");
        record_recent_error("shader preflight fallback: unsupported geometry stage");

        let dir = std::env::temp_dir().join(format!("rc_f38_diag_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (path, snap) = write_diag_report(&dir, "--dump-diag", None).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[Missing Textures ("));
        assert!(text.contains("minecraft:missing_test_tex"));
        assert!(text.contains("[Missing Models ("));
        assert!(text.contains("minecraft:missing_test_model"));
        assert!(text.contains("[Unknown Entities ("));
        assert!(text.contains("entity_type=9999"));
        assert!(text.contains("[Recent Errors ("));
        assert!(text.contains("shader preflight fallback"));
        assert!(!snap.missing_textures.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f3_d_clears_chat_and_colored_wireframes_and_diag_json_work() {
        assert_eq!(
            resolve_f3_chord(winit::keyboard::KeyCode::KeyD),
            Some(DebugChordAction::ClearChat)
        );
        assert_eq!(
            resolve_f3_chord(winit::keyboard::KeyCode::KeyL),
            Some(DebugChordAction::DumpDiagnostics)
        );

        let mut borders = Vec::new();
        append_chunk_borders_colored(&mut borders, [8.5, 64.0, 8.5]);
        assert!(borders.iter().any(|(_, c)| *c == COLOR_CHUNK_CORNER_RED));
        assert!(borders.iter().any(|(_, c)| *c == COLOR_CHUNK_OUTER_BLUE));
        assert!(borders.iter().any(|(_, c)| *c == COLOR_CHUNK_INNER_YELLOW));

        let mut hitboxes = Vec::new();
        append_entity_hitboxes_colored(&mut hitboxes, &[([0.0, 64.0, 0.0], 0.6, 1.8, 0.0)]);
        assert!(hitboxes.iter().any(|(_, c)| *c == COLOR_HITBOX_WHITE));
        assert!(hitboxes.iter().any(|(_, c)| *c == COLOR_HITBOX_EYE_RED));
        assert!(hitboxes.iter().any(|(_, c)| *c == COLOR_HITBOX_LOOK_BLUE));

        let tmp = std::env::temp_dir().join(format!("rc_diag_json_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let meta = DiagReportMeta {
            adapter_name: "TestAdapter".to_owned(),
            backend: "Vulkan".to_owned(),
            offscreen_width: 320,
            offscreen_height: 180,
            real_3d_rendered: true,
            atlas_from_vanilla_jar: false,
            registry_block_count: 1024,
        };
        let (txt_path, _) = write_diag_report_with_meta(&tmp, "F3+L", None, &meta).unwrap();
        assert!(txt_path.exists());
        let json_path = tmp.join("diagnostics").join("diag_report.json");
        let raw = std::fs::read_to_string(&json_path).unwrap();
        assert!(raw.contains("\"trigger\": \"F3+L\""));
        assert!(raw.contains("\"adapter_name\": \"TestAdapter\""));
        assert!(raw.contains("\"real_3d_rendered\": true"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn json_escape_str_escapes_quotes_newlines_tabs_and_controls() {
        let escaped = json_escape_str("a\"b\nc\rd\te\\f\x07");
        assert_eq!(escaped, "\"a\\\"b\\nc\\rd\\te\\\\f\\u0007\"");
    }
}

#[cfg(test)]
mod v9_f3_chord_tests {
    use super::*;
    use winit::keyboard::KeyCode;

    #[test]
    fn resolve_f3_chord_supports_f3_f_n_p_vanilla_shortcuts() {
        assert_eq!(
            resolve_f3_chord(KeyCode::KeyF),
            Some(DebugChordAction::CycleRenderDistance)
        );
        assert_eq!(
            resolve_f3_chord(KeyCode::KeyN),
            Some(DebugChordAction::ToggleCreativeSpectator)
        );
        assert_eq!(
            resolve_f3_chord(KeyCode::KeyP),
            Some(DebugChordAction::TogglePauseOnLostFocus)
        );
    }
}
