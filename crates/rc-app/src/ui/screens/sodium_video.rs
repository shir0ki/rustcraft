//! Clean-room Sodium + Reese's Sodium Options + Sodium Extra + Iris Shaders Video Settings UI.
//!
//! 100% original pure-Rust implementation (zero third-party binary assets or copied source code)
//! providing the familiar 8-tab dark-glass layout, Mint-Teal sliders/toggles, live hover
//! performance-impact descriptions, and integrated Iris Shader Pack selector.

use crate::renderer::HudVertex;
use crate::settings::SodiumVideoSettings;
use crate::ui::font::{
    draw_text_fitted_centered, draw_text_fitted_left, draw_text_right, push_rect,
};
use crate::ui::theme::VANILLA_GUI_PX;
use crate::ui::{UiAction, UiHitbox};

const BG_SCRIM: [f32; 4] = [0.025, 0.032, 0.048, 0.72];
const PANEL_BG: [f32; 4] = [0.055, 0.065, 0.090, 0.90];
const PANEL_BORDER: [f32; 4] = [0.22, 0.26, 0.34, 0.70];
const ROW_BG: [f32; 4] = [0.082, 0.095, 0.130, 0.88];
const ROW_HOVER: [f32; 4] = [0.135, 0.160, 0.215, 0.95];
const ROW_ACTIVE: [f32; 4] = [0.11, 0.22, 0.24, 0.94];
const SODIUM_MINT: [f32; 4] = [0.33, 0.90, 0.76, 1.0];
const IRIS_ACCENT: [f32; 4] = [0.58, 0.48, 0.98, 1.0];
const TEXT_MAIN: [f32; 4] = [0.96, 0.97, 0.99, 1.0];
const TEXT_MUTED: [f32; 4] = [0.68, 0.73, 0.82, 1.0];
const TEXT_DIM: [f32; 4] = [0.48, 0.53, 0.62, 1.0];

#[derive(Copy, Clone)]
enum Impact {
    VeryLow,
    Low,
    Medium,
    High,
}

impl Impact {
    fn label(self) -> &'static str {
        match self {
            Self::VeryLow => "性能影响: 极低",
            Self::Low => "性能影响: 低",
            Self::Medium => "性能影响: 中",
            Self::High => "性能影响: 高",
        }
    }

    fn color(self) -> [f32; 4] {
        match self {
            Self::VeryLow => SODIUM_MINT,
            Self::Low => [0.38, 0.88, 0.52, 1.0],
            Self::Medium => [0.96, 0.74, 0.24, 1.0],
            Self::High => [0.95, 0.36, 0.36, 1.0],
        }
    }
}

enum ControlKind {
    Toggle(bool),
    Slider { ratio: f32, value_text: String },
    Cycle(String),
}

struct OptionRow {
    label: &'static str,
    desc_l1: &'static str,
    desc_l2: &'static str,
    source: &'static str,
    impact: Impact,
    control: ControlKind,
    action: UiAction,
}

fn push_bordered_box(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    fill: [f32; 4],
    border: [f32; 4],
    px: f32,
    py: f32,
) {
    push_rect(out, x0, y0, x1, y1, fill);
    push_rect(out, x0, y1 - py, x1, y1, border);
    push_rect(out, x0, y0, x1, y0 + py, border);
    push_rect(out, x0, y0, x0 + px, y1, border);
    push_rect(out, x1 - px, y0, x1, y1, border);
}

fn build_rows_for_tab(
    tab: u8,
    cfg: &SodiumVideoSettings,
    upscaler_label: &str,
    bloom_enabled: bool,
) -> Vec<OptionRow> {
    match tab {
        // 0: 常规 (Sodium General)
        0 => vec![
            OptionRow {
                label: "渲染距离",
                desc_l1: "控制世界加载与渲染的最远区块半径。",
                desc_l2: "降低该值可大幅提升帧率并减少显存占用。",
                source: "Sodium 核心",
                impact: Impact::High,
                control: ControlKind::Slider {
                    ratio: ((cfg.render_distance as f32 - 4.0) / 20.0).clamp(0.0, 1.0),
                    value_text: format!("{} 区块", cfg.render_distance),
                },
                action: UiAction::SodiumClickOption(0),
            },
            OptionRow {
                label: "模拟距离",
                desc_l1: "控制生物 AI、红石与物理更新的活动范围。",
                desc_l2: "适当降低可明显缓解 CPU 主线程压力。",
                source: "Sodium 核心",
                impact: Impact::Medium,
                control: ControlKind::Slider {
                    ratio: ((cfg.simulation_distance as f32 - 5.0) / 11.0).clamp(0.0, 1.0),
                    value_text: format!("{} 区块", cfg.simulation_distance),
                },
                action: UiAction::SodiumClickOption(1),
            },
            OptionRow {
                label: "亮度",
                desc_l1: "调整画面整体伽马与暗部曝光亮度。",
                desc_l2: "实时作用于原版与 Iris 光影渲染管线。",
                source: "Sodium 核心",
                impact: Impact::VeryLow,
                control: ControlKind::Slider {
                    ratio: (cfg.brightness as f32 / 100.0).clamp(0.0, 1.0),
                    value_text: match cfg.brightness {
                        0 => "阴暗".to_owned(),
                        100 => "明亮".to_owned(),
                        v => format!("{v}%"),
                    },
                },
                action: UiAction::SodiumClickOption(2),
            },
            OptionRow {
                label: "垂直同步 (VSync)",
                desc_l1: "将渲染帧率同步至显示器刷新率，消除撕裂。",
                desc_l2: "关闭可获得更低输入延迟与最高基准帧率。",
                source: "Sodium 核心",
                impact: Impact::Low,
                control: ControlKind::Toggle(cfg.vsync),
                action: UiAction::SodiumClickOption(3),
            },
            OptionRow {
                label: "最大帧率",
                desc_l1: "限制客户端每秒最大渲染帧数以降低功耗。",
                desc_l2: "设为无限制可释放 Vulkan/WGPU 全部性能。",
                source: "Sodium 核心",
                impact: Impact::VeryLow,
                control: ControlKind::Cycle(if cfg.max_fps == 0 {
                    "无限制".to_owned()
                } else {
                    format!("{} FPS", cfg.max_fps)
                }),
                action: UiAction::SodiumClickOption(4),
            },
            OptionRow {
                label: "界面尺寸",
                desc_l1: "调整 HUD、菜单与物品栏的整体缩放比例。",
                desc_l2: "自动模式会根据窗口分辨率匹配最佳比例。",
                source: "Sodium 核心",
                impact: Impact::VeryLow,
                control: ControlKind::Cycle(if cfg.gui_scale == 0 {
                    "自动".to_owned()
                } else {
                    format!("{}x", cfg.gui_scale)
                }),
                action: UiAction::SodiumClickOption(5),
            },
            OptionRow {
                label: "视野动态效果",
                desc_l1: "疾跑、飞行或药水加速时动态缩放视场角。",
                desc_l2: "关闭可保持镜头视野恒定，减少晕动感。",
                source: "Sodium 核心",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.fov_effects),
                action: UiAction::SodiumClickOption(6),
            },
        ],
        // 1: 画质 (Sodium Quality + Bloom/Upscaler)
        1 => vec![
            OptionRow {
                label: "图像品质",
                desc_l1: "控制透明树叶、阴影与材质过滤的默认等级。",
                desc_l2: "流畅优先帧率，华丽与极佳呈现完整光影细节。",
                source: "Sodium 核心",
                impact: Impact::High,
                control: ControlKind::Cycle(match cfg.graphics_quality {
                    0 => "流畅".to_owned(),
                    2 => "极佳".to_owned(),
                    _ => "华丽".to_owned(),
                }),
                action: UiAction::SodiumClickOption(10),
            },
            OptionRow {
                label: "云层",
                desc_l1: "切换原版经典平铺云层、立体云或关闭云层。",
                desc_l2: "在 BSL/Iris 光影下同时控制体积云开关。",
                source: "Sodium 核心",
                impact: Impact::Low,
                control: ControlKind::Cycle(match cfg.clouds {
                    0 => "关闭".to_owned(),
                    1 => "快速".to_owned(),
                    _ => "华丽".to_owned(),
                }),
                action: UiAction::SodiumClickOption(11),
            },
            OptionRow {
                label: "天气画质",
                desc_l1: "控制雨雪粒子的透明度与渲染品质。",
                desc_l2: "默认跟随图像品质，快速可提升雨天帧率。",
                source: "Sodium 核心",
                impact: Impact::Low,
                control: ControlKind::Cycle(match cfg.weather_quality {
                    1 => "快速".to_owned(),
                    2 => "华丽".to_owned(),
                    _ => "默认".to_owned(),
                }),
                action: UiAction::SodiumClickOption(12),
            },
            OptionRow {
                label: "树叶画质",
                desc_l1: "控制树叶内部是否透明镂空渲染。",
                desc_l2: "快速将树叶渲染为不透明方块以降低透绘。",
                source: "Sodium 核心",
                impact: Impact::Medium,
                control: ControlKind::Cycle(match cfg.leaves_quality {
                    1 => "快速".to_owned(),
                    2 => "华丽".to_owned(),
                    _ => "默认".to_owned(),
                }),
                action: UiAction::SodiumClickOption(13),
            },
            OptionRow {
                label: "粒子效果",
                desc_l1: "控制破坏方块、火把、暴击与传送门粒子密度。",
                desc_l2: "设为最少可显著减轻密集战斗时的渲染开销。",
                source: "Sodium 核心",
                impact: Impact::Medium,
                control: ControlKind::Cycle(match cfg.particles {
                    0 => "全部".to_owned(),
                    1 => "少量".to_owned(),
                    _ => "最少".to_owned(),
                }),
                action: UiAction::SodiumClickOption(14),
            },
            OptionRow {
                label: "平滑光照",
                desc_l1: "启用原版 4 邻域顶点环境光遮蔽 (AO) 插值。",
                desc_l2: "关闭后方块将采用经典硬边光照，风格复古。",
                source: "Sodium 核心",
                impact: Impact::Low,
                control: ControlKind::Toggle(cfg.smooth_lighting),
                action: UiAction::SodiumClickOption(15),
            },
            OptionRow {
                label: "生物群系过渡",
                desc_l1: "控制草地、树叶与水体跨群系的色彩平滑半径。",
                desc_l2: "5x5 为原版默认，过渡自然且几乎无额外开销。",
                source: "Sodium 核心",
                impact: Impact::Low,
                control: ControlKind::Cycle(format!("{}x{}", cfg.biome_blend, cfg.biome_blend)),
                action: UiAction::SodiumClickOption(16),
            },
            OptionRow {
                label: "超分辨率缩放",
                desc_l1: "启用空间/时域超分以在更高分辨率下保持高帧率。",
                desc_l2: "支持关闭、FSR、XeSS 与 TAA 抗锯齿模式。",
                source: "RustCraft WGPU",
                impact: Impact::Medium,
                control: ControlKind::Cycle(upscaler_label.to_owned()),
                action: UiAction::CycleUpscaler,
            },
            OptionRow {
                label: "泛光后处理 (Bloom)",
                desc_l1: "为萤石、火把、太阳与下界传送门添加柔和光晕。",
                desc_l2: "实时作用于后期合成管线，可随时切换。",
                source: "Iris 后处理",
                impact: Impact::Low,
                control: ControlKind::Toggle(bloom_enabled),
                action: UiAction::ToggleBloom,
            },
        ],
        // 2: 性能 (Sodium Performance)
        2 => vec![
            OptionRow {
                label: "区块构建线程",
                desc_l1: "指定 Rayon 并行网格构建使用的后台工作线程数。",
                desc_l2: "自动模式会按 CPU 核心数动态分配最佳并发。",
                source: "Sodium 性能引擎",
                impact: Impact::High,
                control: ControlKind::Cycle(if cfg.chunk_builder_threads == 0 {
                    "自动".to_owned()
                } else {
                    format!("{} 线程", cfg.chunk_builder_threads)
                }),
                action: UiAction::SodiumClickOption(20),
            },
            OptionRow {
                label: "延迟区块更新",
                desc_l1: "避免单帧内同步等待大面积区块重建，消除卡顿。",
                desc_l2: "强烈建议保持开启以维持稳定 1% Low 帧率。",
                source: "Sodium 性能引擎",
                impact: Impact::High,
                control: ControlKind::Toggle(cfg.defer_chunk_updates),
                action: UiAction::SodiumClickOption(21),
            },
            OptionRow {
                label: "方块面剔除",
                desc_l1: "仅生成朝向镜头或暴露于空气中的方块几何面。",
                desc_l2: "可减少 70% 以上冗余顶点与显存带宽消耗。",
                source: "Sodium 性能引擎",
                impact: Impact::High,
                control: ControlKind::Toggle(cfg.use_block_face_culling),
                action: UiAction::SodiumClickOption(22),
            },
            OptionRow {
                label: "雾效遮挡剔除",
                desc_l1: "跳过完全被远景浓雾遮挡的远距离区块绘制。",
                desc_l2: "在下界与末地浓雾场景中收益尤为显著。",
                source: "Sodium 性能引擎",
                impact: Impact::Medium,
                control: ControlKind::Toggle(cfg.use_fog_occlusion),
                action: UiAction::SodiumClickOption(23),
            },
            OptionRow {
                label: "实体视锥剔除",
                desc_l1: "跳过视野视锥之外的生物与掉落物渲染提交。",
                desc_l2: "在生物密集区域可明显降低 Draw Call 数量。",
                source: "Sodium 性能引擎",
                impact: Impact::Medium,
                control: ControlKind::Toggle(cfg.use_entity_culling),
                action: UiAction::SodiumClickOption(24),
            },
            OptionRow {
                label: "仅动画可见纹理",
                desc_l1: "只更新当前视锥内出现的水体与传送门帧动画。",
                desc_l2: "大幅减少每帧图集上传开销，提升集成显卡帧率。",
                source: "Sodium 性能引擎",
                impact: Impact::Medium,
                control: ControlKind::Toggle(cfg.animate_only_visible_textures),
                action: UiAction::SodiumClickOption(25),
            },
        ],
        // 3: 高级 (Sodium Advanced)
        3 => vec![
            OptionRow {
                label: "区块显存分配器",
                desc_l1: "选择异步流式缓冲区或交换缓冲策略管理区块 VBO。",
                desc_l2: "异步模式在现代 Vulkan/Metal 驱动下表现最佳。",
                source: "Sodium 高级",
                impact: Impact::Medium,
                control: ControlKind::Cycle(if cfg.chunk_memory_allocator == 0 {
                    "异步 (Async)".to_owned()
                } else {
                    "交换 (Swap)".to_owned()
                }),
                action: UiAction::SodiumClickOption(30),
            },
            OptionRow {
                label: "CPU 渲染预读上限",
                desc_l1: "限制 CPU 提前向 GPU 队列提交的最大帧数。",
                desc_l2: "较小的值降低操作延迟，较大的值提升帧率平滑度。",
                source: "Sodium 高级",
                impact: Impact::Low,
                control: ControlKind::Slider {
                    ratio: (cfg.cpu_render_ahead_limit as f32 / 6.0).clamp(0.0, 1.0),
                    value_text: format!("{} 帧", cfg.cpu_render_ahead_limit),
                },
                action: UiAction::SodiumClickOption(31),
            },
            OptionRow {
                label: "允许直接内存访问",
                desc_l1: "启用零拷贝 PackedVertex 8 字节紧缩顶点直传 GPU。",
                desc_l2: "可节省 75% 区块顶点显存占用，建议保持开启。",
                source: "Sodium 高级",
                impact: Impact::Medium,
                control: ControlKind::Toggle(cfg.allow_direct_memory_access),
                action: UiAction::SodiumClickOption(32),
            },
        ],
        // 4: 动画 (Sodium Extra Animations)
        4 => vec![
            OptionRow {
                label: "所有动画 (总开关)",
                desc_l1: "一键启用或禁用全部方块贴图帧动画与动态效果。",
                desc_l2: "关闭后水体、传送门与树叶将保持静态呈现。",
                source: "Sodium Extra 扩展",
                impact: Impact::Medium,
                control: ControlKind::Toggle(cfg.anim_all),
                action: UiAction::SodiumClickOption(40),
            },
            OptionRow {
                label: "水流动画",
                desc_l1: "控制水方块 2-tick 像素步进流动帧动画。",
                desc_l2: "关闭后水体呈现静态湛蓝水面。",
                source: "Sodium Extra 扩展",
                impact: Impact::Low,
                control: ControlKind::Toggle(cfg.anim_water),
                action: UiAction::SodiumClickOption(41),
            },
            OptionRow {
                label: "传送门动画",
                desc_l1: "控制下界传送门 20Hz 紫色能量漩涡动态效果。",
                desc_l2: "关闭后传送门保持静态纹理显示。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.anim_portal),
                action: UiAction::SodiumClickOption(42),
            },
            OptionRow {
                label: "火焰与熔岩动画",
                desc_l1: "控制火把火苗、燃烧熔炉与熔岩动态粒子。",
                desc_l2: "适合在洞穴或下界密集火源场景下细调性能。",
                source: "Sodium Extra 扩展",
                impact: Impact::Low,
                control: ControlKind::Toggle(cfg.anim_fire),
                action: UiAction::SodiumClickOption(43),
            },
            OptionRow {
                label: "树叶风吹摆动",
                desc_l1: "在 BSL/Iris 光影模式下为树叶和草丛添加微风律动。",
                desc_l2: "关闭可让树叶与原版一样保持完全静止。",
                source: "Sodium Extra 扩展",
                impact: Impact::Low,
                control: ControlKind::Toggle(cfg.anim_foliage_wind),
                action: UiAction::SodiumClickOption(44),
            },
        ],
        // 5: 细节 (Sodium Extra Details)
        5 => vec![
            OptionRow {
                label: "天空渲染",
                desc_l1: "启用或关闭主世界大气渐变、日出晚霞与末地天穹。",
                desc_l2: "关闭后仅保留纯色背景雾以节省像素着色开销。",
                source: "Sodium Extra 扩展",
                impact: Impact::Low,
                control: ControlKind::Toggle(cfg.detail_sky),
                action: UiAction::SodiumClickOption(50),
            },
            OptionRow {
                label: "太阳与月亮",
                desc_l1: "控制天空中的原版方形太阳与 8 阶段月相显示。",
                desc_l2: "关闭后天体将不再渲染，仅保留昼夜光照。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.detail_sun_moon),
                action: UiAction::SodiumClickOption(51),
            },
            OptionRow {
                label: "夜空星辰",
                desc_l1: "控制夜晚天空中的闪烁星点渲染。",
                desc_l2: "与昼夜交替联动，几乎不消耗额外 GPU 性能。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.detail_stars),
                action: UiAction::SodiumClickOption(52),
            },
            OptionRow {
                label: "雨雪天气特效",
                desc_l1: "控制雨滴与雪花粒子渲染（保留洞穴高度图遮挡）。",
                desc_l2: "关闭后雨天不再绘制前景雨丝，视野更清爽。",
                source: "Sodium Extra 扩展",
                impact: Impact::Medium,
                control: ControlKind::Toggle(cfg.detail_rain_snow),
                action: UiAction::SodiumClickOption(53),
            },
            OptionRow {
                label: "水下雾效",
                desc_l1: "控制潜入水下时的蔚蓝水体散射与能见度衰减。",
                desc_l2: "关闭后水下视野将保持清晰通透，便于水下建造。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.detail_underwater_fog),
                action: UiAction::SodiumClickOption(54),
            },
            OptionRow {
                label: "生物群系着色",
                desc_l1: "控制草地、树叶与水面随生物群系自动变色。",
                desc_l2: "开启可完整呈现原版平原、森林与沼泽色彩差异。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.detail_biome_colors),
                action: UiAction::SodiumClickOption(55),
            },
        ],
        // 6: 额外 (Sodium Extra Extras)
        6 => vec![
            OptionRow {
                label: "显示 FPS 浮窗",
                desc_l1: "在屏幕左上角显示 Sodium Extra 风格极简实时帧率。",
                desc_l2: "无需打开 F3 调试界面即可随时监控性能表现。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.show_fps),
                action: UiAction::SodiumClickOption(60),
            },
            OptionRow {
                label: "显示坐标浮窗",
                desc_l1: "在左上角极简浮窗中同步显示当前 X / Y / Z 坐标。",
                desc_l2: "探险与建筑定位更直观，不遮挡中心视野。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.show_coords),
                action: UiAction::SodiumClickOption(61),
            },
            OptionRow {
                label: "云层高度",
                desc_l1: "自定义天空云层飘浮的世界 Y 轴高度。",
                desc_l2: "避免高层建筑被低空云朵穿模遮挡。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Cycle(format!("Y = {}", cfg.cloud_height)),
                action: UiAction::SodiumClickOption(62),
            },
            OptionRow {
                label: "系统弹窗提示",
                desc_l1: "控制右上角世界加载、存档与操作提示弹窗。",
                desc_l2: "关闭可获得更纯净的无干扰沉浸式画面。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.toasts_enabled),
                action: UiAction::SodiumClickOption(63),
            },
            OptionRow {
                label: "瞬间潜行视角",
                desc_l1: "移除按下 Shift 潜行时的相机高度平滑过渡动画。",
                desc_l2: "适合速通、搭路与 PvP 玩家获得即时视角反馈。",
                source: "Sodium Extra 扩展",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.instant_sneak),
                action: UiAction::SodiumClickOption(64),
            },
            OptionRow {
                label: "全景滚动速度",
                desc_l1: "控制主菜单与子菜单背景全景图的旋转滚动速度（1.19.3 辅助功能）。",
                desc_l2: "设为 0% 可完全静止背景以减轻晕动症不适。",
                source: "Vanilla 1.19.3 辅助功能",
                impact: Impact::VeryLow,
                control: ControlKind::Cycle(if cfg.panorama_scroll_speed == 0 {
                    "静止 (0%)".to_string()
                } else {
                    format!("{}%", cfg.panorama_scroll_speed)
                }),
                action: UiAction::SodiumClickOption(65),
            },
            OptionRow {
                label: "云层渲染距离",
                desc_l1: "控制高空 3D 云层的最远可见区块距离（1.21.6 原版选项）。",
                desc_l2: "增大距离可获得更辽阔的天际线，降低可节省像素着色开销。",
                source: "Vanilla 1.21.6 视频设置",
                impact: Impact::Low,
                control: ControlKind::Cycle(format!("{} 区块", cfg.cloud_distance)),
                action: UiAction::SodiumClickOption(66),
            },
            OptionRow {
                label: "纹理过滤模式",
                desc_l1: "切换远景方块纹理的采样过滤方式（1.21.11 原版选项）。",
                desc_l2: "各向异性过滤可显著消除斜视角草地与石砖的摩尔纹。",
                source: "Vanilla 1.21.11 视频设置",
                impact: Impact::Low,
                control: ControlKind::Cycle(match cfg.texture_filtering {
                    0 => "关闭".to_string(),
                    1 => "RGSS".to_string(),
                    _ => "各向异性".to_string(),
                }),
                action: UiAction::SodiumClickOption(67),
            },
            OptionRow {
                label: "天气效果半径",
                desc_l1: "设置雨雪粒子围绕玩家生成的半径范围（1.21.11 原版选项）。",
                desc_l2: "调小半径可在暴雨天气中减少屏幕遮挡并提升帧率。",
                source: "Vanilla 1.21.11 视频设置",
                impact: Impact::Low,
                control: ControlKind::Cycle(format!("{} 格", cfg.weather_radius)),
                action: UiAction::SodiumClickOption(68),
            },
            OptionRow {
                label: "改进雾效 (26.4)",
                desc_l1: "将天空背景平滑融合进远景地形雾，消除地平线硬切线（26.4 原版）。",
                desc_l2: "同时启用天空遮挡器平滑过渡地平线以下视角。",
                source: "Vanilla 26.4 视频设置",
                impact: Impact::Low,
                control: ControlKind::Toggle(cfg.improved_fog),
                action: UiAction::SodiumClickOption(69),
            },
            OptionRow {
                label: "菜单背景模糊",
                desc_l1: "控制打开暂停或设置菜单时的背景高斯模糊强度（1.20.5 原版）。",
                desc_l2: "设为 0 可关闭模糊以保持背景画面锐利。",
                source: "Vanilla 1.20.5 视频设置",
                impact: Impact::VeryLow,
                control: ControlKind::Cycle(format!("{}/10", cfg.menu_blur)),
                action: UiAction::SodiumClickOption(77),
            },
            OptionRow {
                label: "区块淡入时长",
                desc_l1: "新加载区块以平滑淡入过渡出现，避免远景突然弹出（1.21.11 原版）。",
                desc_l2: "设为 0.0s 可恢复立即显现。",
                source: "Vanilla 1.21.11 视频设置",
                impact: Impact::VeryLow,
                control: ControlKind::Cycle(format!("{:.1}s", cfg.chunk_fade_in as f32 / 10.0)),
                action: UiAction::SodiumClickOption(72),
            },
            OptionRow {
                label: "受伤视角倾斜",
                desc_l1: "按百分比缩放受到伤害时的第一人称镜头倾斜幅度（1.19.4 辅助功能）。",
                desc_l2: "设为 0% 可完全关闭受伤画面晃动。",
                source: "Vanilla 1.19.4 辅助功能",
                impact: Impact::VeryLow,
                control: ControlKind::Cycle(format!("{}%", cfg.damage_tilt)),
                action: UiAction::SodiumClickOption(78),
            },
            OptionRow {
                label: "隐藏天空闪光",
                desc_l1: "关闭末地紫光闪耀对世界光照的瞬时照亮（1.21.9 辅助功能）。",
                desc_l2: "开启后仍保留天空闪光视觉源与雷鸣音效。",
                source: "Vanilla 1.21.9 辅助功能",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.hide_sky_flashes),
                action: UiAction::SodiumClickOption(75),
            },
            OptionRow {
                label: "音乐播放弹窗",
                desc_l1: "曲目切换时弹出当前曲名并在暂停菜单左上角常驻显示（1.21.6）。",
                desc_l2: "便于随时了解当前播放的背景原声曲目。",
                source: "Vanilla 1.21.6 音频设置",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.music_toast),
                action: UiAction::SodiumClickOption(76),
            },
            OptionRow {
                label: "高对比度界面",
                desc_l1: "增强按钮边框与焦点高亮对比度以提升界面可读性（1.19.4）。",
                desc_l2: "适用于低视力或强光环境下的菜单操作。",
                source: "Vanilla 1.19.4 辅助功能",
                impact: Impact::VeryLow,
                control: ControlKind::Toggle(cfg.high_contrast),
                action: UiAction::SodiumClickOption(82),
            },
        ],
        _ => Vec::new(),
    }
}

/// Render the full 8-tab Sodium + Reese's Sodium Options + Sodium Extra + Iris Video Settings screen.
#[allow(clippy::too_many_arguments)]
pub fn append_sodium_video_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    active_tab: u8,
    cfg: &SodiumVideoSettings,
    shader_packs: &[(String, String, bool)],
    shader_name: &str,
    upscaler_label: &str,
    bloom_enabled: bool,
    gpu_label: &str,
    fps: f32,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(32);
    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    // Translucent Sodium backdrop scrim
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, BG_SCRIM);

    // Top 8-Tab Bar (Sodium + Sodium Extra + Iris)
    let tabs: [(&str, u8, bool); 8] = [
        ("常规", 0, false),
        ("画质", 1, false),
        ("性能", 2, false),
        ("高级", 3, false),
        ("动画", 4, false),
        ("细节", 5, false),
        ("额外", 6, false),
        ("光影包 (Iris)", 7, true),
    ];

    let bar_x0 = -0.92;
    let bar_x1 = 0.92;
    let tab_y1 = 0.89;
    let tab_y0 = 0.74;
    push_bordered_box(bg_out, bar_x0, tab_y0, bar_x1, tab_y1, PANEL_BG, PANEL_BORDER, px, py);

    let total_w = bar_x1 - bar_x0;
    let weights = [1.0_f32, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.65];
    let w_sum: f32 = weights.iter().sum();
    let mut tx = bar_x0;
    for (idx, (label, tab_id, is_iris)) in tabs.iter().enumerate() {
        let tw = total_w * (weights[idx] / w_sum);
        let tx1 = tx + tw;
        let selected = active_tab == *tab_id;
        let hov = is_hov(tx, tab_y0, tx1, tab_y1);
        let accent = if *is_iris { IRIS_ACCENT } else { SODIUM_MINT };

        if selected {
            push_rect(bg_out, tx + px, tab_y0 + py, tx1 - px, tab_y1 - py, [0.13, 0.16, 0.22, 0.96]);
            push_rect(bg_out, tx + px, tab_y0 + py, tx1 - px, tab_y0 + 3.2 * py, accent);
        } else if hov {
            push_rect(bg_out, tx + px, tab_y0 + py, tx1 - px, tab_y1 - py, [0.10, 0.12, 0.17, 0.90]);
        }

        let txt_col = if selected {
            accent
        } else if hov {
            TEXT_MAIN
        } else {
            TEXT_MUTED
        };
        draw_text_fitted_centered(
            top_out,
            label,
            (tx + tx1) * 0.5,
            (tab_y0 + tab_y1) * 0.5 + 0.005,
            tw - 0.015,
            0.0056,
            safe_aspect,
            txt_col,
        );
        hitboxes.push(UiHitbox {
            x0: tx,
            y0: tab_y0,
            x1: tx1,
            y1: tab_y1,
            action: UiAction::SodiumSelectTab(*tab_id),
        });
        tx = tx1;
    }

    // Main content area: Left option list (-0.92..0.24) + Right Tooltip/Info Card (0.27..0.92)
    let left_x0 = -0.92;
    let left_x1 = 0.24;
    let right_x0 = 0.27;
    let right_x1 = 0.92;
    let body_y1 = 0.70;
    let body_y0 = -0.72;

    let mut hovered_info: Option<(&str, &str, &str, &str, Impact)> = None;

    if active_tab == 7 {
        // === Embedded Iris Shaders Tab ===
        let iris_enabled = !shader_name.eq_ignore_ascii_case("Vanilla")
            && !shader_name.to_ascii_lowercase().contains("vanilla");

        // Top Iris status & quick toggle header
        let hdr_y0 = body_y1 - 0.14;
        push_bordered_box(bg_out, left_x0, hdr_y0, left_x1, body_y1, PANEL_BG, PANEL_BORDER, px, py);
        push_rect(bg_out, left_x0 + px, hdr_y0 + py, left_x0 + 4.0 * px, body_y1 - py, IRIS_ACCENT);
        draw_text_fitted_left(
            top_out,
            "Iris 光影管线 (WGSL / OptiFine 兼容)",
            left_x0 + 0.03,
            (hdr_y0 + body_y1) * 0.5,
            0.66,
            0.0055,
            safe_aspect,
            TEXT_MAIN,
        );

        let tog_x0 = left_x1 - 0.40;
        let tog_x1 = left_x1 - 0.02;
        let tog_y0 = hdr_y0 + 0.024;
        let tog_y1 = body_y1 - 0.024;
        let tog_hov = is_hov(tog_x0, tog_y0, tog_x1, tog_y1);
        let tog_fill = if iris_enabled {
            if tog_hov { [0.22, 0.56, 0.48, 0.96] } else { [0.16, 0.44, 0.38, 0.92] }
        } else if tog_hov {
            [0.36, 0.18, 0.22, 0.96]
        } else {
            [0.24, 0.12, 0.15, 0.92]
        };
        let tog_border = if iris_enabled { SODIUM_MINT } else { [0.85, 0.35, 0.38, 0.9] };
        push_bordered_box(bg_out, tog_x0, tog_y0, tog_x1, tog_y1, tog_fill, tog_border, px, py);
        let tog_lbl = if iris_enabled { "光影: 已启用 (K)" } else { "光影: 已禁用 (K)" };
        draw_text_fitted_centered(
            top_out,
            tog_lbl,
            (tog_x0 + tog_x1) * 0.5,
            (tog_y0 + tog_y1) * 0.5,
            tog_x1 - tog_x0 - 0.02,
            0.0050,
            safe_aspect,
            TEXT_MAIN,
        );
        hitboxes.push(UiHitbox {
            x0: tog_x0,
            y0: tog_y0,
            x1: tog_x1,
            y1: tog_y1,
            action: UiAction::IrisToggleShaders,
        });

        // Shader pack selectable rows
        let row_h = 0.15;
        let row_gap = 0.022;
        let mut ry = hdr_y0 - 0.026;
        for (idx, (name, desc, is_active)) in shader_packs.iter().take(7).enumerate() {
            let ry0 = ry - row_h;
            if ry0 < body_y0 {
                break;
            }
            let hov = is_hov(left_x0, ry0, left_x1, ry);
            let fill = if *is_active {
                ROW_ACTIVE
            } else if hov {
                ROW_HOVER
            } else {
                ROW_BG
            };
            let border = if *is_active { IRIS_ACCENT } else { PANEL_BORDER };
            push_bordered_box(bg_out, left_x0, ry0, left_x1, ry, fill, border, px, py);
            if *is_active {
                push_rect(bg_out, left_x0 + px, ry0 + py, left_x0 + 4.5 * px, ry - py, IRIS_ACCENT);
            }

            draw_text_fitted_left(
                top_out,
                name,
                left_x0 + 0.032,
                ry - 0.048,
                left_x1 - left_x0 - 0.28,
                0.0058,
                safe_aspect,
                if *is_active { SODIUM_MINT } else { TEXT_MAIN },
            );
            draw_text_fitted_left(
                top_out,
                desc,
                left_x0 + 0.032,
                ry0 + 0.042,
                left_x1 - left_x0 - 0.08,
                0.0044,
                safe_aspect,
                TEXT_MUTED,
            );
            if *is_active {
                draw_text_right(
                    top_out,
                    "当前激活",
                    left_x1 - 0.028,
                    ry - 0.048,
                    0.0046,
                    safe_aspect,
                    IRIS_ACCENT,
                );
            }
            if hov {
                hovered_info = Some((
                    name.as_str(),
                    "点击立即加载并热切换此 Iris 光影预设。",
                    "兼容 shaderpacks/ 目录外部 .zip 与文件夹光影包。",
                    "Iris Shaders 1.8",
                    if name.to_ascii_lowercase().contains("vanilla") {
                        Impact::VeryLow
                    } else {
                        Impact::High
                    },
                ));
            }
            hitboxes.push(UiHitbox {
                x0: left_x0,
                y0: ry0,
                x1: left_x1,
                y1: ry,
                action: UiAction::SelectShaderPack(idx),
            });
            ry = ry0 - row_gap;
        }
    } else {
        // === Sodium / Sodium Extra Option Rows ===
        let rows = build_rows_for_tab(active_tab, cfg, upscaler_label, bloom_enabled);
        let row_h = 0.165;
        let row_gap = 0.022;
        let mut ry = body_y1;
        for row in &rows {
            let ry0 = ry - row_h;
            if ry0 < body_y0 {
                break;
            }
            let hov = is_hov(left_x0, ry0, left_x1, ry);
            let fill = if hov { ROW_HOVER } else { ROW_BG };
            let border = if hov { SODIUM_MINT } else { PANEL_BORDER };
            push_bordered_box(bg_out, left_x0, ry0, left_x1, ry, fill, border, px, py);

            if hov {
                push_rect(bg_out, left_x0 + px, ry0 + py, left_x0 + 3.5 * px, ry - py, SODIUM_MINT);
                hovered_info = Some((row.label, row.desc_l1, row.desc_l2, row.source, row.impact));
            }

            let cy = (ry0 + ry) * 0.5;
            draw_text_fitted_left(
                top_out,
                row.label,
                left_x0 + 0.032,
                cy,
                0.56,
                0.0056,
                safe_aspect,
                if hov { TEXT_MAIN } else { [0.90, 0.92, 0.96, 1.0] },
            );

            // Right control widget inside row
            match &row.control {
                ControlKind::Toggle(on) => {
                    let box_h = 0.072;
                    let box_w = box_h / safe_aspect;
                    let bx1 = left_x1 - 0.035;
                    let bx0 = bx1 - box_w;
                    let by0 = cy - box_h * 0.5;
                    let by1 = cy + box_h * 0.5;
                    push_bordered_box(
                        bg_out,
                        bx0,
                        by0,
                        bx1,
                        by1,
                        if *on { [0.12, 0.34, 0.30, 0.95] } else { [0.05, 0.06, 0.08, 0.95] },
                        if *on { SODIUM_MINT } else { [0.40, 0.45, 0.54, 0.90] },
                        px,
                        py,
                    );
                    if *on {
                        push_rect(
                            bg_out,
                            bx0 + 3.0 * px,
                            by0 + 3.0 * py,
                            bx1 - 3.0 * px,
                            by1 - 3.0 * py,
                            SODIUM_MINT,
                        );
                    }
                    draw_text_right(
                        top_out,
                        if *on { "开" } else { "关" },
                        bx0 - 0.022,
                        cy,
                        0.0050,
                        safe_aspect,
                        if *on { SODIUM_MINT } else { TEXT_DIM },
                    );
                }
                ControlKind::Slider { ratio, value_text } => {
                    let tr_x0 = left_x1 - 0.48;
                    let tr_x1 = left_x1 - 0.21;
                    let tr_y0 = cy - 2.0 * py;
                    let tr_y1 = cy + 2.0 * py;
                    push_rect(bg_out, tr_x0, tr_y0, tr_x1, tr_y1, [0.18, 0.21, 0.28, 0.95]);
                    let fill_x1 = tr_x0 + (tr_x1 - tr_x0) * ratio.clamp(0.0, 1.0);
                    push_rect(bg_out, tr_x0, tr_y0, fill_x1, tr_y1, SODIUM_MINT);
                    let thumb_w = 5.0 * px;
                    let thumb_h = 8.0 * py;
                    push_rect(
                        bg_out,
                        (fill_x1 - thumb_w * 0.5).clamp(tr_x0, tr_x1 - thumb_w),
                        cy - thumb_h * 0.5,
                        (fill_x1 + thumb_w * 0.5).clamp(tr_x0 + thumb_w, tr_x1),
                        cy + thumb_h * 0.5,
                        TEXT_MAIN,
                    );
                    let val_max_w = (left_x1 - 0.028 - (tr_x1 + 0.02)).max(0.06);
                    crate::ui::font::draw_text_fitted_centered(
                        top_out,
                        value_text,
                        (tr_x1 + 0.02 + left_x1 - 0.028) * 0.5,
                        cy,
                        val_max_w,
                        0.0050,
                        safe_aspect,
                        SODIUM_MINT,
                    );
                }
                ControlKind::Cycle(value_text) => {
                    let pill_x0 = left_x1 - 0.34;
                    let pill_x1 = left_x1 - 0.025;
                    let pill_y0 = cy - 0.044;
                    let pill_y1 = cy + 0.044;
                    push_bordered_box(
                        bg_out,
                        pill_x0,
                        pill_y0,
                        pill_x1,
                        pill_y1,
                        [0.06, 0.08, 0.11, 0.95],
                        if hov { SODIUM_MINT } else { [0.24, 0.28, 0.36, 0.85] },
                        px,
                        py,
                    );
                    draw_text_fitted_centered(
                        top_out,
                        value_text,
                        (pill_x0 + pill_x1) * 0.5,
                        cy,
                        pill_x1 - pill_x0 - 0.02,
                        0.0050,
                        safe_aspect,
                        SODIUM_MINT,
                    );
                }
            }

            hitboxes.push(UiHitbox {
                x0: left_x0,
                y0: ry0,
                x1: left_x1,
                y1: ry,
                action: row.action,
            });
            ry = ry0 - row_gap;
        }
    }

    // === Right-Side Live Description, Performance Impact & Engine Status Card ===
    push_bordered_box(bg_out, right_x0, body_y0, right_x1, body_y1, PANEL_BG, PANEL_BORDER, px, py);
    let accent_top = if active_tab == 7 { IRIS_ACCENT } else { SODIUM_MINT };
    push_rect(bg_out, right_x0 + px, body_y1 - 3.0 * py, right_x1 - px, body_y1 - py, accent_top);

    let (title, d1, d2, source, impact) = hovered_info.unwrap_or(if active_tab == 7 {
        (
            "Iris 光影包管理",
            "悬停或点击左侧任意光影包即可即时热切换。",
            "支持纯原版、BSL、Complementary、SEUS 及外部光影包。",
            "Iris Shaders 1.8",
            Impact::Medium,
        )
    } else {
        (
            "Sodium + Sodium Extra",
            "将鼠标悬停在左侧任意视频选项上，查看详细说明。",
            "点击选项即可循环切换数值或开关，实时生效并持久化。",
            "RustCraft WGPU 引擎",
            Impact::VeryLow,
        )
    });

    let rw = right_x1 - right_x0 - 0.05;
    draw_text_fitted_left(top_out, title, right_x0 + 0.028, body_y1 - 0.085, rw, 0.0062, safe_aspect, TEXT_MAIN);
    draw_text_fitted_left(top_out, source, right_x0 + 0.028, body_y1 - 0.165, rw, 0.0044, safe_aspect, accent_top);
    push_rect(bg_out, right_x0 + 0.025, body_y1 - 0.21, right_x1 - 0.025, body_y1 - 0.21 + py, PANEL_BORDER);

    draw_text_fitted_left(top_out, d1, right_x0 + 0.028, body_y1 - 0.29, rw, 0.0048, safe_aspect, [0.88, 0.90, 0.95, 1.0]);
    draw_text_fitted_left(top_out, d2, right_x0 + 0.028, body_y1 - 0.37, rw, 0.0048, safe_aspect, TEXT_MUTED);

    // Impact badge pill
    let imp_y1 = body_y1 - 0.45;
    let imp_y0 = imp_y1 - 0.085;
    push_bordered_box(
        bg_out,
        right_x0 + 0.028,
        imp_y0,
        right_x0 + 0.38,
        imp_y1,
        [0.08, 0.09, 0.13, 0.95],
        impact.color(),
        px,
        py,
    );
    draw_text_fitted_centered(
        top_out,
        impact.label(),
        right_x0 + 0.204,
        (imp_y0 + imp_y1) * 0.5,
        0.33,
        0.0046,
        safe_aspect,
        impact.color(),
    );

    // Iris quick folder button inside right card when on Shader Packs tab
    if active_tab == 7 {
        let fb_y1 = body_y0 + 0.44;
        let fb_y0 = fb_y1 - 0.105;
        let fb_x0 = right_x0 + 0.028;
        let fb_x1 = right_x1 - 0.028;
        let fb_hov = is_hov(fb_x0, fb_y0, fb_x1, fb_y1);
        push_bordered_box(
            bg_out,
            fb_x0,
            fb_y0,
            fb_x1,
            fb_y1,
            if fb_hov { ROW_HOVER } else { ROW_BG },
            if fb_hov { IRIS_ACCENT } else { PANEL_BORDER },
            px,
            py,
        );
        draw_text_fitted_centered(
            top_out,
            "打开光影包文件夹 (shaderpacks/)",
            (fb_x0 + fb_x1) * 0.5,
            (fb_y0 + fb_y1) * 0.5,
            fb_x1 - fb_x0 - 0.02,
            0.0048,
            safe_aspect,
            TEXT_MAIN,
        );
        hitboxes.push(UiHitbox {
            x0: fb_x0,
            y0: fb_y0,
            x1: fb_x1,
            y1: fb_y1,
            action: UiAction::IrisOpenShaderFolder,
        });
    }

    // Engine status summary at bottom of right card
    let st_y = body_y0 + 0.28;
    push_rect(bg_out, right_x0 + 0.025, st_y, right_x1 - 0.025, st_y + py, PANEL_BORDER);
    draw_text_fitted_left(
        top_out,
        &format!("当前光影: {shader_name}"),
        right_x0 + 0.028,
        body_y0 + 0.21,
        rw,
        0.0045,
        safe_aspect,
        TEXT_MUTED,
    );
    draw_text_fitted_left(
        top_out,
        &format!("GPU: {gpu_label}"),
        right_x0 + 0.028,
        body_y0 + 0.135,
        rw,
        0.0044,
        safe_aspect,
        TEXT_DIM,
    );
    draw_text_fitted_left(
        top_out,
        &format!("实时帧率: {:.0} FPS  •  视距 {} 区块", fps.max(1.0), cfg.render_distance),
        right_x0 + 0.028,
        body_y0 + 0.06,
        rw,
        0.0045,
        safe_aspect,
        SODIUM_MINT,
    );

    // === Bottom Action Footer Bar (Sodium style: Engine Pill + Reset / Apply / Done) ===
    let foot_y0 = -0.90;
    let foot_y1 = -0.76;
    push_bordered_box(bg_out, bar_x0, foot_y0, bar_x1, foot_y1, PANEL_BG, PANEL_BORDER, px, py);
    draw_text_fitted_left(
        top_out,
        "Sodium-WGPU 0.6  +  Sodium Extra  +  Iris 1.8",
        bar_x0 + 0.03,
        (foot_y0 + foot_y1) * 0.5,
        0.82,
        0.0048,
        safe_aspect,
        TEXT_MUTED,
    );

    let btn_y0 = foot_y0 + 0.022;
    let btn_y1 = foot_y1 - 0.022;
    let footer_btns = [
        ("重置默认", 0.10, 0.35, UiAction::SodiumResetDefaults, false),
        ("应用", 0.37, 0.62, UiAction::SodiumApply, true),
        ("完成", 0.64, 0.89, UiAction::BackScreen, false),
    ];
    for (lbl, bx0, bx1, act, primary) in footer_btns {
        let hov = is_hov(bx0, btn_y0, bx1, btn_y1);
        let fill = if primary {
            if hov { [0.22, 0.56, 0.48, 0.96] } else { [0.14, 0.38, 0.33, 0.92] }
        } else if hov {
            ROW_HOVER
        } else {
            ROW_BG
        };
        let border = if primary || hov { SODIUM_MINT } else { PANEL_BORDER };
        push_bordered_box(bg_out, bx0, btn_y0, bx1, btn_y1, fill, border, px, py);
        draw_text_fitted_centered(
            top_out,
            lbl,
            (bx0 + bx1) * 0.5,
            (btn_y0 + btn_y1) * 0.5,
            bx1 - bx0 - 0.02,
            0.0052,
            safe_aspect,
            TEXT_MAIN,
        );
        hitboxes.push(UiHitbox {
            x0: bx0,
            y0: btn_y0,
            x1: bx1,
            y1: btn_y1,
            action: act,
        });
    }

    hitboxes
}

/// Render the iconic Sodium Extra top-left minimal FPS & Coordinates pill when enabled in-game.
pub fn append_sodium_extra_hud_overlay(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &SodiumVideoSettings,
    fps: f32,
    pos: [f64; 3],
) {
    if !cfg.show_fps && !cfg.show_coords {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;

    let text = match (cfg.show_fps, cfg.show_coords) {
        (true, true) => format!(
            "{:.0} FPS  |  X: {:.0}, Y: {:.0}, Z: {:.0}",
            fps.max(1.0),
            pos[0],
            pos[1],
            pos[2]
        ),
        (true, false) => format!("{:.0} FPS", fps.max(1.0)),
        (false, true) => format!("X: {:.0}, Y: {:.0}, Z: {:.0}", pos[0], pos[1], pos[2]),
        (false, false) => return,
    };

    let x0 = -0.985;
    let y1 = 0.975;
    let h = 0.068;
    let y0 = y1 - h;
    let est_w = (text.chars().count() as f32 * 0.0175 + 0.045).clamp(0.16, 0.72);
    let x1 = x0 + est_w;

    push_bordered_box(
        bg_out,
        x0,
        y0,
        x1,
        y1,
        [0.04, 0.05, 0.07, 0.72],
        [0.33, 0.90, 0.76, 0.45],
        px,
        py,
    );
    draw_text_fitted_left(
        top_out,
        &text,
        x0 + 0.018,
        (y0 + y1) * 0.5,
        est_w - 0.03,
        0.0048,
        safe_aspect,
        [0.95, 0.97, 1.0, 1.0],
    );
}
