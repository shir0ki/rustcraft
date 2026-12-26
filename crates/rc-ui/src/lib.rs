#![allow(clippy::too_many_arguments, clippy::type_complexity)]
//! Modular pure-WGSL UI subsystem split into:
//! - `unicode_font`: Pure-Rust TrueType/CJK Unicode glyph rasterizer (`fontdue`)
//! - `font`: Unicode/bitmap text engine, auto-fit width clamping, and 9x9 pixel-art Minecraft HUD icons
//! - `theme`: Authentic Java Edition bevelled stone & Bedrock OreUI widgets + recessed MC inventory slots
//! - `hud`: Loading screen, Survival/Creative HUD, Status Effects, Chat & F3 Debug
//! - `screens`: Main Menu, Pause Menu, Language, Options, Shader Packs, Multiplayer, Inventory, Crafting, Furnace & Chest

#[cfg(feature = "bedrock-experimental")]
pub mod bedrock_native;
#[cfg(feature = "bedrock-experimental")]
pub mod bedrock_recipe_book;
pub use rc_hud::font;
pub mod hud;
pub mod modern_startup;
pub mod modern_ui;
pub mod modern_video;
pub mod multiplayer_hud;
pub use rc_hud::nametags;
pub use rc_hud::scoreboard;
pub mod screens;
pub use rc_hud::subtitles;
pub mod theme;
pub use rc_hud::unicode_font;
pub mod vanilla_modals;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ScreenState {
    MainMenu,
    SingleplayerWorlds,
    CreateWorld,
    EditWorld,
    AssetSetupWizard,
    ConnectingLocalServer,
    InGame,
    PauseMenu,
    Inventory,
    CraftingTable,
    Furnace,
    Chest,
    VillagerTrade,
    BrewingStand,
    SmithingTable,
    Anvil,
    EnchantingTable,
    Stonecutter,
    Loom,
    Grindstone,
    CartographyTable,
    Beacon,
    Crafter,
    Options,
    SkinCustomization,
    ChatSettings,
    AccessibilitySettings,
    ResourcePacks,
    OnlineOptions,
    CreditsAttribution,
    OpenToLan,
    Realms,
    VideoSettings,
    MusicSounds,
    Controls,
    MouseSettings,
    KeyBinds,
    FontSettings,
    Language,
    ShaderPacks,
    Multiplayer,
    EditServer,
    DirectConnect,
    Advancements,
    Statistics,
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
    OpenCreateWorld,
    SelectWorldRow(usize),
    PlaySelectedWorld,
    DeleteSelectedWorld,
    ConfirmDeleteWorld,
    CancelDeleteWorld,
    CycleNewWorldGameMode,
    CycleNewWorldDifficulty,
    ToggleNewWorldCheats,
    FocusNewWorldName,
    FocusNewWorldSeed,
    ConfirmCreateWorld,
    CancelLocalServer,
    ResumeGame,
    OpenMainMenu,
    QuitGame,
    OpenShaderPacks,
    SelectShaderPack(usize),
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
    BackScreen,
    OpenRealms,
    StartMicrosoftLogin,
    BypassMicrosoftLogin,
    RefreshRealms,
    ConnectRealm(usize),
    OpenOptions,
    OpenSkinCustomization,
    OpenChatSettings,
    OpenAccessibilitySettings,
    OpenResourcePacks,
    ResourcePackSelect(usize),
    ResourcePackUnselect(usize),
    ResourcePackMoveUp(usize),
    ResourcePackMoveDown(usize),
    ResourcePackApplyAndBack,
    OpenOnlineOptions,
    OpenCreditsAttribution,
    OpenToLan,
    // N54 (v223): First-launch visual asset setup wizard
    RetryAssetSync,
    ToggleWizardProxyEditor,
    CycleWizardProxyMode,
    ApplyWizardProxyAndRetry,
    // N57 (v226): Singleplayer world manager
    OpenEditWorld,
    SaveEditWorldName,
    BackupSelectedWorld,
    OpenSelectedWorldFolder,
    RecreateSelectedWorld,
    // N58 (v227): Open to LAN controls
    CycleLanGameMode,
    ToggleLanCheats,
    CycleLanPortPreset,
    StartLanWorld,
    // N59 (v228): Main menu multi-account badge & switcher
    ToggleAccountSwitcher,
    SwitchAccountByIndex(usize),
    ClearAllAuthTokens,
    OpenAdvancementsModal,
    OpenStatisticsModal,
    AdvancementsSelectTab(usize),
    StatisticsSelectCategory(usize),
    // N27 (v196): Server Links panel in Pause Menu
    OpenServerLinksModal,
    CloseServerLinksModal,
    /// R57 (v57): Safe external URL confirmation modal triggered by chat ClickEvent::OpenUrl.
    ChatConfirmOpenUrl,
    ChatCopyPendingUrl,
    ChatCancelOpenUrl,
    CopyServerLink(usize),
    // N28 (v197): Server Resource Pack confirmation modal
    AcceptServerResourcePack,
    DeclineServerResourcePack,
    // N29 (v198): Disconnected screen one-click reconnect
    ReconnectServer,
    // N25 (v194): Dual-sided Sign Editor & Book/Lectern actions
    SignSelectLine(usize),
    SignDone,
    BookPrevPage,
    BookNextPage,
    BookSetPage(usize),
    BookClickCommand(usize),
    BookAddPage,
    BookStartSign,
    BookSignCancel,
    BookSignConfirm,
    BookSaveDone,
    BookClose,
    LecternTakeBook,
    OpenVideoSettings,
    OpenFontSettings,
    ToggleForceUnicode,
    OpenLanguage,
    SelectServerRow(usize),
    JoinSelectedServer,
    DirectConnectLocal,
    AddDefaultServer,
    DeleteSelectedServer,
    OpenAddServer,
    OpenEditServer,
    OpenDirectConnect,
    FocusServerName,
    FocusServerAddr,
    ConfirmEditServer,
    ConfirmDirectConnect,
    DestroyHeldItem,
    SelectLanguage(usize),
    CycleFov,
    CycleSensitivity,
    ToggleMusic,
    ChestTakeSlot(usize),
    ChestStoreHeld,
    ContainerSlotClick(usize),
    OpenMultiplayer,
    ConnectServer(usize),
    ToggleBloom,
    CycleUpscaler,
    VideoSelectTab(u8),
    VideoOption(rc_config::settings::VideoOption),
    VideoDragSlider {
        option: rc_config::settings::VideoOption,
        track_x0: f32,
        track_x1: f32,
    },
    AudioDragSlider {
        opt_id: u8,
        track_x0: f32,
        track_x1: f32,
    },
    StationAction(u8),
    ToggleMutePlayer(u64),
    SocialScroll(i32),
    SocialSetBlockedFilter(bool),
    CommandBlockCycleMode,
    CommandBlockToggleConditional,
    CommandBlockToggleAlwaysActive,
    CommandBlockToggleTrackOutput,
    CommandBlockCommit,
    CommandBlockCancel,
    StructureBlockCycleMode,
    StructureBlockCycleRotation,
    StructureBlockCycleMirror,
    StructureBlockToggleIgnoreEntities,
    StructureBlockToggleShowBounds,
    StructureBlockCommit(i32),
    StructureBlockCancel,
    VideoResetDefaults,
    VideoApply,
    ToggleShaders,
    OpenShaderFolder,
    ShaderOptionStep(usize, i8),
    ShaderOptionsPage(i8),
    ShaderOptionsReset,
    OpenMusicSounds,
    OpenControls,
    OpenMouseSettings,
    OpenKeyBinds,
    AudioClickOption(u8),
    AudioResetDefaults,
    ControlsClickOption(u8),
    KeyBindStartCapture(u8),
    KeyBindResetOne(u8),
    KeyBindResetAll,
    KeyBindScroll(i8),
    ToggleUiTheme,
    Respawn,
    RefreshServers,
    ToggleRecipeBook,
    RecipeBookCategory(usize),
    RecipeBookToggleCraftable,
    RecipeBookFocusSearch,
    PlaceServerRecipe {
        recipe_id: i32,
        craft_idx: Option<usize>,
        make_all: bool,
    },
    CraftRecipeAll(usize),
    SplitHotbarSlot(usize),
    QuickMoveHotbarSlot(usize),
    ClickStorageSlot(usize),
    ClickArmorSlot(usize),
    ClickOffhandSlot,
    ExecuteTrade(usize),
    BrewPotion(usize),
    Noop,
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
    #[inline]
    pub fn contains(&self, nx: f32, ny: f32) -> bool {
        nx >= self.x0 && nx <= self.x1 && ny >= self.y0 && ny <= self.y1
    }

    /// Top-most (last-drawn) hitbox hit-test in NDC space.
    #[inline]
    pub fn hit_test_ndc(hitboxes: &[UiHitbox], ndc: (f32, f32)) -> Option<UiHitbox> {
        hitboxes
            .iter()
            .rev()
            .find(|b| b.contains(ndc.0, ndc.1))
            .copied()
    }

    /// Top-most hitbox hit-test directly from physical window coordinates using the shared [`theme::GuiViewport`].
    #[inline]
    pub fn hit_test_physical(
        hitboxes: &[UiHitbox],
        physical_pos: (f32, f32),
        vp: &theme::GuiViewport,
    ) -> Option<UiHitbox> {
        let ndc = vp.physical_to_ndc(physical_pos.0, physical_pos.1);
        Self::hit_test_ndc(hitboxes, ndc)
    }
}

pub mod edition;
pub mod vanilla_polish;
