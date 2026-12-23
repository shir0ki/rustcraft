//! Pure-Rust Vanilla `models/block/*.json` Parser, Translucent Quad Depth Sorter,
//! and Multi-Threaded Background Chunk Meshing Worker Pool (`AsyncMeshPool`).

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use rc_world::{BlockRegistry, SectionPos, World};

use crate::{SectionMesh, mesh_section};

/// Single axis-aligned cuboid element parsed from a Vanilla `models/block/*.json` file.
#[derive(Copy, Clone, Debug)]
pub struct ModelElement {
    /// Min corner in `[0.0..=16.0]` Vanilla block pixel space.
    pub from: [f32; 3],
    /// Max corner in `[0.0..=16.0]` Vanilla block pixel space.
    pub to: [f32; 3],
    /// Y-axis blockstate rotation in degrees (`0`, `90`, `180`, `270`).
    pub rot_y_deg: u16,
}

impl ModelElement {
    /// Convert `[0..16]` Vanilla pixel coordinates into normalized `[0..1]` block space, applying Y rotation.
    pub fn normalized_bounds(self) -> ([f32; 3], [f32; 3]) {
        let f = [self.from[0] / 16.0, self.from[1] / 16.0, self.from[2] / 16.0];
        let t = [self.to[0] / 16.0, self.to[1] / 16.0, self.to[2] / 16.0];
        match self.rot_y_deg % 360 {
            90 => ([1.0 - t[2], f[1], f[0]], [1.0 - f[2], t[1], t[0]]),
            180 => ([1.0 - t[0], f[1], 1.0 - t[2]], [1.0 - f[0], t[1], 1.0 - f[2]]),
            270 => ([f[2], f[1], 1.0 - t[0]], [t[2], t[1], 1.0 - f[0]]),
            _ => (f, t),
        }
    }
}

/// Zero-dep parser extracting all `"from": [x,y,z]` / `"to": [x,y,z]` cuboids from Vanilla block model JSON.
pub fn parse_vanilla_block_model_json(json: &str, rot_y_deg: u16) -> Vec<ModelElement> {
    let mut elements = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = json[cursor..].find("\"from\"") {
        let pos = cursor + rel + 6;
        let Some(from) = parse_vec3_bracket(&json[pos..]) else {
            cursor = pos;
            continue;
        };
        if let Some(to_rel) = json[pos..].find("\"to\"") {
            let to_pos = pos + to_rel + 4;
            if let Some(to) = parse_vec3_bracket(&json[to_pos..]) {
                elements.push(ModelElement { from, to, rot_y_deg });
                cursor = to_pos;
                continue;
            }
        }
        cursor = pos;
    }
    elements
}

fn parse_vec3_bracket(s: &str) -> Option<[f32; 3]> {
    let open = s.find('[')?;
    let close = s[open..].find(']')? + open;
    let inner = &s[open + 1..close];
    let nums: Vec<f32> = inner
        .split(',')
        .filter_map(|p| p.trim().parse::<f32>().ok())
        .collect();
    if nums.len() == 3 {
        Some([nums[0], nums[1], nums[2]])
    } else {
        None
    }
}

/// Sort translucent quads (water, stained glass, ice, portal) back-to-front by squared distance to `cam_pos`.
/// Each quad is represented by `(center_xyz, indices_or_payload)`.
pub fn sort_translucent_quads<T>(quads: &mut [([f32; 3], T)], cam_pos: [f32; 3]) {
    quads.sort_by(|a, b| {
        let da = dist_sq(a.0, cam_pos);
        let db = dist_sq(b.0, cam_pos);
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });
}

#[inline]
fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// Multi-threaded background chunk meshing worker pool eliminating main-thread hitching.
pub struct AsyncMeshPool {
    job_tx: Sender<(SectionPos, World, Arc<BlockRegistry>)>,
    result_rx: Receiver<(SectionPos, SectionMesh)>,
}

impl AsyncMeshPool {
    /// Spawn a dedicated background meshing thread (`rc-mesher`).
    pub fn spawn() -> Self {
        let (job_tx, job_rx) = mpsc::channel::<(SectionPos, World, Arc<BlockRegistry>)>();
        let (result_tx, result_rx) = mpsc::channel::<(SectionPos, SectionMesh)>();
        let _ = thread::Builder::new()
            .name("rc-mesher".to_owned())
            .spawn(move || {
                while let Ok((pos, world_slice, registry)) = job_rx.recv() {
                    let mesh = mesh_section(&world_slice, &registry, pos);
                    if result_tx.send((pos, mesh)).is_err() {
                        break;
                    }
                }
            });
        Self { job_tx, result_rx }
    }

    /// Snapshot only `pos` + its 26 neighbor sections (via `Arc` clone) and submit with a shared `Arc<BlockRegistry>`.
    pub fn submit(&self, pos: SectionPos, world: &World, registry: Arc<BlockRegistry>) {
        let window = world.section_window(pos);
        let _ = self.job_tx.send((pos, window, registry));
    }

    pub fn try_recv(&self) -> Option<(SectionPos, SectionMesh)> {
        self.result_rx.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vanilla_lantern_model_elements() {
        let json = r#"{"elements":[{"from":[5,0,5],"to":[11,7,11]},{"from":[6,7,6],"to":[10,9,10]}]}"#;
        let elems = parse_vanilla_block_model_json(json, 0);
        assert_eq!(elems.len(), 2);
        assert_eq!(elems[0].from, [5.0, 0.0, 5.0]);
        assert_eq!(elems[1].to, [10.0, 9.0, 10.0]);
    }

    #[test]
    fn translucent_sort_orders_back_to_front() {
        let mut q = vec![([0.0, 0.0, 2.0], "near"), ([0.0, 0.0, 10.0], "far")];
        sort_translucent_quads(&mut q, [0.0, 0.0, 0.0]);
        assert_eq!(q[0].1, "far");
        assert_eq!(q[1].1, "near");
    }
}
