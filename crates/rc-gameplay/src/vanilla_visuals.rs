//! 128x128 Vanilla Map Item canvas decoder & RGBA store (`MapItemData` 0x2D).

use std::collections::HashMap;

/// Vanilla 128x128 Map Item color palette (base RGB colors * 4 shade multipliers).
const VANILLA_MAP_BASE_COLORS: [[u8; 3]; 62] = [
    [0, 0, 0],       // 0: None (transparent)
    [127, 178, 56],  // 1: Grass
    [247, 233, 163], // 2: Sand
    [199, 199, 199], // 3: Wool
    [255, 0, 0],     // 4: Fire
    [160, 160, 255], // 5: Ice
    [167, 167, 167], // 6: Metal
    [0, 124, 0],     // 7: Plant
    [255, 255, 255], // 8: Snow
    [164, 168, 184], // 9: Clay
    [151, 109, 77],  // 10: Dirt
    [112, 112, 112], // 11: Stone
    [64, 64, 255],   // 12: Water
    [143, 119, 72],  // 13: Wood
    [255, 252, 245], // 14: Quartz
    [216, 127, 51],  // 15: ColorOrange
    [178, 76, 216],  // 16: ColorMagenta
    [102, 153, 216], // 17: ColorLightBlue
    [229, 229, 51],  // 18: ColorYellow
    [127, 204, 25],  // 19: ColorLightGreen
    [242, 127, 165], // 20: ColorPink
    [76, 76, 76],    // 21: ColorGray
    [153, 153, 153], // 22: ColorLightGray
    [76, 127, 153],  // 23: ColorCyan
    [127, 63, 178],  // 24: ColorPurple
    [51, 76, 178],   // 25: ColorBlue
    [102, 76, 51],   // 26: ColorBrown
    [102, 127, 51],  // 27: ColorGreen
    [153, 51, 51],   // 28: ColorRed
    [25, 25, 25],    // 29: ColorBlack
    [250, 238, 77],  // 30: Gold
    [92, 219, 213],  // 31: Diamond
    [74, 128, 255],  // 32: Lapis
    [0, 217, 58],    // 33: Emerald
    [129, 86, 49],   // 34: Podzol
    [112, 2, 0],     // 35: Nether
    [209, 177, 161], // 36: TerracottaWhite
    [159, 82, 36],   // 37: TerracottaOrange
    [149, 87, 108],  // 38: TerracottaMagenta
    [112, 108, 138], // 39: TerracottaLightBlue
    [186, 133, 36],  // 40: TerracottaYellow
    [103, 117, 53],  // 41: TerracottaLightGreen
    [160, 77, 78],   // 42: TerracottaPink
    [57, 41, 35],    // 43: TerracottaGray
    [135, 107, 98],  // 44: TerracottaLightGray
    [87, 92, 92],    // 45: TerracottaCyan
    [122, 73, 88],   // 46: TerracottaPurple
    [76, 62, 92],    // 47: TerracottaBlue
    [76, 50, 35],    // 48: TerracottaBrown
    [76, 82, 42],    // 49: TerracottaGreen
    [142, 60, 46],   // 50: TerracottaRed
    [37, 22, 16],    // 51: TerracottaBlack
    [189, 48, 49],   // 52: CrimsonNylium
    [148, 63, 97],   // 53: CrimsonStem
    [92, 25, 29],    // 54: CrimsonHyphae
    [22, 126, 134],  // 55: WarpedNylium
    [58, 142, 140],  // 56: WarpedStem
    [86, 44, 62],    // 57: WarpedHyphae
    [20, 180, 133],  // 58: WarpedWartBlock
    [100, 100, 100], // 59: Deepslate
    [216, 175, 147], // 60: RawIron
    [127, 167, 150], // 61: GlowLichen
];

/// Decode a single Vanilla Map packed color byte (`base_id * 4 + shade`) into RGBA8.
pub fn decode_vanilla_map_color(packed: u8) -> [u8; 4] {
    if packed < 4 {
        return [0, 0, 0, 0];
    }
    let base_idx = (packed / 4) as usize;
    let shade = packed % 4;
    let mul: u16 = match shade {
        0 => 180,
        1 => 220,
        2 => 255,
        _ => 135,
    };
    let rgb = VANILLA_MAP_BASE_COLORS
        .get(base_idx)
        .copied()
        .unwrap_or([128, 128, 128]);
    [
        ((rgb[0] as u16 * mul) / 255) as u8,
        ((rgb[1] as u16 * mul) / 255) as u8,
        ((rgb[2] as u16 * mul) / 255) as u8,
        255,
    ]
}

#[derive(Clone, Debug)]
pub struct MapCanvas {
    pub map_id: i32,
    pub scale: u8,
    pub locked: bool,
    /// 128 * 128 packed Vanilla map color indices.
    pub pixels: Vec<u8>,
    /// W54: Decoded icon markers (player arrow, red X treasure mark, frame marker, etc.).
    pub decorations: Vec<rc_proto::MapDecoration>,
}

impl MapCanvas {
    pub fn new(map_id: i32, scale: u8, locked: bool) -> Self {
        Self {
            map_id,
            scale,
            locked,
            pixels: vec![0u8; 128 * 128],
            decorations: Vec::new(),
        }
    }

    pub fn apply_patch(&mut self, x: u8, z: u8, w: u8, h: u8, data: &[u8]) {
        for dz in 0..h as usize {
            for dx in 0..w as usize {
                let src = dz * (w as usize) + dx;
                if src >= data.len() {
                    break;
                }
                let px = x as usize + dx;
                let pz = z as usize + dz;
                if px < 128 && pz < 128 {
                    self.pixels[pz * 128 + px] = data[src];
                }
            }
        }
    }

    /// Downsample the 128x128 map into a compact `grid x grid` normalized RGBA color array for HUD drawing.
    pub fn sample_grid(&self, grid: usize) -> Vec<[f32; 4]> {
        let g = grid.max(1);
        let step = (128 / g).max(1);
        let mut out = Vec::with_capacity(g * g);
        for gy in 0..g {
            for gx in 0..g {
                let px = (gx * step).min(127);
                let py = (gy * step).min(127);
                let c = decode_vanilla_map_color(self.pixels[py * 128 + px]);
                out.push([
                    c[0] as f32 / 255.0,
                    c[1] as f32 / 255.0,
                    c[2] as f32 / 255.0,
                    c[3] as f32 / 255.0,
                ]);
            }
        }
        out
    }

    /// Convert the full 128×128 packed map canvas into an RGBA8 buffer using Vanilla's 64×4 MapColor palette.
    pub fn to_rgba_128x128(&self) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(128 * 128 * 4);
        for &packed in &self.pixels {
            let c = decode_vanilla_map_color(packed);
            rgba.extend_from_slice(&c);
        }
        rgba
    }
}

/// Registry of all maps received from the server via `MapItemData`.
#[derive(Default, Clone, Debug)]
pub struct MapCanvasStore {
    pub maps: HashMap<i32, MapCanvas>,
    pub active_map_id: Option<i32>,
}

impl MapCanvasStore {
    #[allow(clippy::too_many_arguments)]
    pub fn update_map_with_decorations(
        &mut self,
        map_id: i32,
        scale: u8,
        locked: bool,
        decorations: Vec<rc_proto::MapDecoration>,
        x: u8,
        z: u8,
        w: u8,
        h: u8,
        data: &[u8],
    ) {
        let entry = self
            .maps
            .entry(map_id)
            .or_insert_with(|| MapCanvas::new(map_id, scale, locked));
        entry.scale = scale;
        entry.locked = locked;
        if !decorations.is_empty() {
            entry.decorations = decorations;
        }
        if w > 0 && h > 0 {
            entry.apply_patch(x, z, w, h, data);
        }
        self.active_map_id = Some(map_id);
    }

    pub fn active(&self) -> Option<&MapCanvas> {
        self.active_map_id.and_then(|id| self.maps.get(&id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_color_decoder_handles_transparent_and_grass() {
        assert_eq!(decode_vanilla_map_color(0), [0, 0, 0, 0]);
        let grass_bright = decode_vanilla_map_color(6); // base 1, shade 2 (255/255)
        assert_eq!(grass_bright, [127, 178, 56, 255]);
    }


}
