//! Modular pure-WGSL UI subsystem split into:
//! - `unicode_font`: Pure-Rust TrueType/CJK Unicode glyph rasterizer (`fontdue`)
//! - `font`: Unicode/bitmap text engine, auto-fit width clamping, and 9x9 pixel-art Minecraft HUD icons
//! - `theme`: Authentic Java Edition bevelled stone & Bedrock OreUI widgets + recessed MC inventory slots
//! - `hud`: Loading screen, Survival/Creative HUD, Status Effects, Chat & F3 Debug
//! - `screens`: Main Menu, Pause Menu, Language, Options, Shader Packs, Multiplayer, Inventory, Crafting, Furnace & Chest

pub mod unicode_font;
pub mod font;
pub mod hud;
pub mod screens;
pub mod multiplayer_hud;
pub mod bedrock_recipe_book;
pub mod nametags;
pub mod subtitles;
pub mod scoreboard;
pub mod theme;
pub mod vanilla_modals;
pub mod bedrock_native;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ScreenState {
    MainMenu,
    InGame,
    PauseMenu,
    Inventory,
    CraftingTable,
    Furnace,
    Chest,
    VillagerTrade,
    BrewingStand,
    SmithingTable,
    Options,
    Language,
    ShaderPacks,
    #[cfg(feature = "optifine")]
    OptiFine,
    Multiplayer,
    Chat,
    Dead,
}

impl ScreenState {
    pub fn captures_cursor(self) -> bool {
        self == Self::InGame
    }

    pub fn is_modal(self) -> bool {
        self != Self::InGame
    }
}

#[derive(Copy, Clone, Debug)]
pub enum UiAction {
    PlaySingleplayer,
    ResumeGame,
    OpenMainMenu,
    QuitGame,
    OpenShaderPacks,
    SelectShaderPack(usize),
    #[cfg(feature = "optifine")]
    OpenOptiFine,
    #[cfg(feature = "optifine")]
    OptiFine(crate::optifine::OptiFineAction),
    ToggleGamemode,
    CycleWeather,
    SaveWorld,
    SelectTab(usize),
    EquipCatalogItem(usize),
    SelectHotbarSlot(usize),
    CraftRecipe(usize),
    FurnaceLoadInput,
    FurnaceLoadFuel,
    FurnaceTakeOutput,
    OpenOptions,
    OpenLanguage,
    SelectLanguage(usize),
    CycleFov,
    CycleSensitivity,
    ToggleMusic,
    ChestTakeSlot(usize),
    ChestStoreHeld,
    OpenMultiplayer,
    ConnectServer(usize),
    ToggleBloom,
    CycleUpscaler,
    ToggleUiTheme,
    Respawn,
    RefreshServers,
    ToggleRecipeBook,
    RecipeBookCategory(usize),
    RecipeBookToggleCraftable,
    CraftRecipeAll(usize),
    SplitHotbarSlot(usize),
    QuickMoveHotbarSlot(usize),
    ClickStorageSlot(usize),
    ExecuteTrade(usize),
    BrewPotion(usize),
}

#[derive(Copy, Clone, Debug)]
pub struct UiHitbox {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub action: UiAction,
}

impl UiHitbox {
    pub fn contains(&self, nx: f32, ny: f32) -> bool {
        nx >= self.x0 && nx <= self.x1 && ny >= self.y0 && ny <= self.y1
    }
}
