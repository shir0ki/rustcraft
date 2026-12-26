//! Shared Vanilla Bundle contents & item ID helpers.

#[derive(Clone, Debug, Default)]
pub struct BundleContents {
    pub items: Vec<(String, u8)>,
    pub selected_idx: usize,
}

impl BundleContents {
    pub fn weight(&self) -> u8 {
        self.items
            .iter()
            .map(|(_, c)| *c)
            .fold(0u8, |acc, c| acc.saturating_add(c))
            .min(64)
    }

    pub fn cycle_selection(&mut self, delta: i32) {
        if self.items.is_empty() {
            self.selected_idx = 0;
            return;
        }
        let len = self.items.len() as i32;
        self.selected_idx = (self.selected_idx as i32 + delta).rem_euclid(len) as usize;
    }
}

pub fn is_bundle_item_id(item_id: &str) -> bool {
    let bare = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    bare == "bundle" || bare.ends_with("_bundle")
}

/// Vanilla dye / sign ink RGB table (16 Minecraft dye colors).
pub fn sign_ink_rgb(color_name: &str) -> [f32; 3] {
    match color_name.trim().to_ascii_lowercase().as_str() {
        "white" => [0.98, 0.98, 0.98],
        "orange" => [0.98, 0.52, 0.14],
        "magenta" => [0.86, 0.32, 0.84],
        "light_blue" => [0.38, 0.76, 0.98],
        "yellow" => [0.98, 0.90, 0.22],
        "lime" => [0.50, 0.88, 0.20],
        "pink" => [0.98, 0.60, 0.74],
        "gray" => [0.38, 0.40, 0.42],
        "light_gray" | "silver" => [0.70, 0.70, 0.68],
        "cyan" => [0.16, 0.72, 0.76],
        "purple" => [0.64, 0.26, 0.88],
        "blue" => [0.28, 0.42, 0.92],
        "brown" => [0.52, 0.34, 0.20],
        "green" => [0.32, 0.62, 0.20],
        "red" => [0.86, 0.22, 0.20],
        _ => [0.06, 0.06, 0.06],
    }
}
