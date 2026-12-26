//! Vanilla Command Block and Structure Block editor overlays.


use super::VanillaModalState;
use rc_hud::vanilla_ui_sprites::{draw_vanilla_button, draw_vanilla_panel};
use rc_inventory::HudSpriteTiles;
use rc_hud::{HudTexVertex, HudVertex};
use crate::font::{draw_text_centered, draw_text_left, push_rect};
use crate::theme::vanilla_gui_px;

/// F29 (v109): Draw Vanilla Command Block editor modal (`SetCommandBlock` C2S).
pub fn draw_command_block_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    aspect: f32,
) -> Vec<crate::UiHitbox> {
    let mut hitboxes = Vec::new();
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.68]);

    let (x0, y0, x1, y1) = (-0.64, -0.46, 0.64, 0.46);
    draw_vanilla_panel(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites.popup_bg.as_ref(),
        px,
        py,
        [0.11, 0.12, 0.15, 0.96],
        [0.85, 0.56, 0.25, 0.95],
    );

    let title = format!(
        "命令方块 ({}, {}, {})",
        state.cmd_block_pos[0], state.cmd_block_pos[1], state.cmd_block_pos[2]
    );
    draw_text_centered(
        top_out,
        &title,
        0.0,
        y1 - 0.08,
        0.0046,
        safe_aspect,
        [1.0, 0.90, 0.45, 1.0],
    );

    // Command text box
    let (bx0, by0, bx1, by1) = (x0 + 0.06, 0.10, x1 - 0.06, 0.24);
    push_rect(bg_out, bx0, by0, bx1, by1, [0.05, 0.06, 0.08, 0.98]);
    let cmd_preview = if state.cmd_block_command.is_empty() {
        "输入控制台命令...".to_owned()
    } else {
        format!("{}_", state.cmd_block_command)
    };
    let cmd_col = if state.cmd_block_command.is_empty() {
        [0.52, 0.56, 0.62, 1.0]
    } else {
        [0.95, 0.97, 1.0, 1.0]
    };
    draw_text_left(
        top_out,
        &cmd_preview,
        bx0 + 0.03,
        (by0 + by1) * 0.5,
        0.0038,
        safe_aspect,
        cmd_col,
    );

    // Toggle row: Mode / Conditional / Always Active / Track Output
    let mode_lbl = match state.cmd_block_mode {
        0 => "模式: 连锁",
        1 => "模式: 循环",
        _ => "模式: 脉冲",
    };
    let cond_lbl = if state.cmd_block_conditional {
        "条件: 有条件"
    } else {
        "条件: 无条件"
    };
    let red_lbl = if state.cmd_block_always_active {
        "红石: 保持开启"
    } else {
        "红石: 红石控制"
    };
    let out_lbl = if state.cmd_block_track_output {
        "输出: 记录"
    } else {
        "输出: 忽略"
    };

    let toggles = [
        (mode_lbl, crate::UiAction::CommandBlockCycleMode),
        (cond_lbl, crate::UiAction::CommandBlockToggleConditional),
        (red_lbl, crate::UiAction::CommandBlockToggleAlwaysActive),
        (out_lbl, crate::UiAction::CommandBlockToggleTrackOutput),
    ];
    let tw = (bx1 - bx0 - 0.03 * 3.0) / 4.0;
    for (idx, (lbl, act)) in toggles.into_iter().enumerate() {
        let tx0 = bx0 + idx as f32 * (tw + 0.03);
        let tx1 = tx0 + tw;
        let (ty0, ty1) = (-0.12, -0.01);
        draw_vanilla_button(
            bg_out,
            tex_out,
            tx0,
            ty0,
            tx1,
            ty1,
            hud_sprites,
            false,
            false,
            px,
            [1.0, 1.0, 1.0],
        );
        draw_text_centered(
            top_out,
            lbl,
            (tx0 + tx1) * 0.5,
            (ty0 + ty1) * 0.5,
            0.0031,
            safe_aspect,
            [0.94, 0.96, 1.0, 1.0],
        );
        hitboxes.push(crate::UiHitbox {
            x0: tx0,
            y0: ty0,
            x1: tx1,
            y1: ty1,
            action: act,
        });
    }

    // Commit / Cancel buttons
    let (cy0, cy1) = (y0 + 0.08, y0 + 0.19);
    draw_vanilla_button(
        bg_out,
        tex_out,
        -0.44,
        cy0,
        -0.04,
        cy1,
        hud_sprites,
        false,
        false,
        px,
        [0.86, 1.0, 0.88],
    );
    draw_text_centered(
        top_out,
        "完成 [Enter]",
        -0.24,
        (cy0 + cy1) * 0.5,
        0.0038,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    hitboxes.push(crate::UiHitbox {
        x0: -0.44,
        y0: cy0,
        x1: -0.04,
        y1: cy1,
        action: crate::UiAction::CommandBlockCommit,
    });

    draw_vanilla_button(
        bg_out,
        tex_out,
        0.04,
        cy0,
        0.44,
        cy1,
        hud_sprites,
        false,
        false,
        px,
        [1.0, 0.88, 0.88],
    );
    draw_text_centered(
        top_out,
        "取消 [ESC]",
        0.24,
        (cy0 + cy1) * 0.5,
        0.0038,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    hitboxes.push(crate::UiHitbox {
        x0: 0.04,
        y0: cy0,
        x1: 0.44,
        y1: cy1,
        action: crate::UiAction::CommandBlockCancel,
    });

    hitboxes
}

/// F29 (v109): Draw Vanilla Structure Block editor modal (`SetStructureBlock` C2S).
pub fn draw_structure_block_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    aspect: f32,
) -> Vec<crate::UiHitbox> {
    let mut hitboxes = Vec::new();
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.68]);

    let (x0, y0, x1, y1) = (-0.64, -0.52, 0.64, 0.52);
    draw_vanilla_panel(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites.popup_bg.as_ref(),
        px,
        py,
        [0.12, 0.11, 0.16, 0.96],
        [0.68, 0.42, 0.88, 0.95],
    );

    let title = format!(
        "结构方块 ({}, {}, {})",
        state.struct_block_pos[0], state.struct_block_pos[1], state.struct_block_pos[2]
    );
    draw_text_centered(
        top_out,
        &title,
        0.0,
        y1 - 0.08,
        0.0046,
        safe_aspect,
        [0.86, 0.72, 1.0, 1.0],
    );

    // Structure name input box
    let (bx0, by0, bx1, by1) = (x0 + 0.06, 0.18, x1 - 0.06, 0.30);
    push_rect(bg_out, bx0, by0, bx1, by1, [0.05, 0.05, 0.09, 0.98]);
    let name_txt = format!("结构名称: {}_", state.struct_block_name);
    draw_text_left(
        top_out,
        &name_txt,
        bx0 + 0.03,
        (by0 + by1) * 0.5,
        0.0038,
        safe_aspect,
        [0.95, 0.96, 1.0, 1.0],
    );

    let dims = format!(
        "偏移: ({}, {}, {})   尺寸: ({} x {} x {})   完整度: {:.2}",
        state.struct_block_offset[0],
        state.struct_block_offset[1],
        state.struct_block_offset[2],
        state.struct_block_size[0],
        state.struct_block_size[1],
        state.struct_block_size[2],
        state.struct_block_integrity
    );
    draw_text_centered(
        top_out,
        &dims,
        0.0,
        0.08,
        0.0033,
        safe_aspect,
        [0.76, 0.82, 0.90, 1.0],
    );

    let mode_lbl = match state.struct_block_mode {
        0 => "模式: 保存",
        1 => "模式: 加载",
        2 => "模式: 角落",
        _ => "模式: 数据",
    };
    let rot_lbl = match state.struct_block_rotation {
        1 => "旋转: 90°",
        2 => "旋转: 180°",
        3 => "旋转: 270°",
        _ => "旋转: 0°",
    };
    let mir_lbl = match state.struct_block_mirror {
        1 => "镜像: 左右",
        2 => "镜像: 前后",
        _ => "镜像: 无",
    };
    let ent_lbl = if state.struct_block_ignore_entities {
        "实体: 忽略"
    } else {
        "实体: 包含"
    };
    let bnd_lbl = if state.struct_block_show_bounds {
        "边框: 显示"
    } else {
        "边框: 隐藏"
    };

    let toggles = [
        (mode_lbl, crate::UiAction::StructureBlockCycleMode),
        (rot_lbl, crate::UiAction::StructureBlockCycleRotation),
        (mir_lbl, crate::UiAction::StructureBlockCycleMirror),
        (
            ent_lbl,
            crate::UiAction::StructureBlockToggleIgnoreEntities,
        ),
        (bnd_lbl, crate::UiAction::StructureBlockToggleShowBounds),
    ];
    let tw = (bx1 - bx0 - 0.02 * 4.0) / 5.0;
    for (idx, (lbl, act)) in toggles.into_iter().enumerate() {
        let tx0 = bx0 + idx as f32 * (tw + 0.02);
        let tx1 = tx0 + tw;
        let (ty0, ty1) = (-0.12, -0.01);
        draw_vanilla_button(
            bg_out,
            tex_out,
            tx0,
            ty0,
            tx1,
            ty1,
            hud_sprites,
            false,
            false,
            px,
            [1.0, 1.0, 1.0],
        );
        draw_text_centered(
            top_out,
            lbl,
            (tx0 + tx1) * 0.5,
            (ty0 + ty1) * 0.5,
            0.0029,
            safe_aspect,
            [0.94, 0.96, 1.0, 1.0],
        );
        hitboxes.push(crate::UiHitbox {
            x0: tx0,
            y0: ty0,
            x1: tx1,
            y1: ty1,
            action: act,
        });
    }

    // Action buttons: Save(1) / Load(2) / Done(0) / Cancel
    let actions = [
        (
            "保存区域",
            crate::UiAction::StructureBlockCommit(1),
            [0.86, 0.94, 1.0],
        ),
        (
            "加载结构",
            crate::UiAction::StructureBlockCommit(2),
            [0.94, 0.88, 1.0],
        ),
        (
            "完成 [Enter]",
            crate::UiAction::StructureBlockCommit(0),
            [0.86, 1.0, 0.88],
        ),
        (
            "取消 [ESC]",
            crate::UiAction::StructureBlockCancel,
            [1.0, 0.88, 0.88],
        ),
    ];
    let aw = (bx1 - bx0 - 0.03 * 3.0) / 4.0;
    let (ay0, ay1) = (y0 + 0.08, y0 + 0.19);
    for (idx, (lbl, act, tint)) in actions.into_iter().enumerate() {
        let ax0 = bx0 + idx as f32 * (aw + 0.03);
        let ax1 = ax0 + aw;
        draw_vanilla_button(
            bg_out,
            tex_out,
            ax0,
            ay0,
            ax1,
            ay1,
            hud_sprites,
            false,
            false,
            px,
            tint,
        );
        draw_text_centered(
            top_out,
            lbl,
            (ax0 + ax1) * 0.5,
            (ay0 + ay1) * 0.5,
            0.0033,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hitboxes.push(crate::UiHitbox {
            x0: ax0,
            y0: ay0,
            x1: ax1,
            y1: ay1,
            action: act,
        });
    }

    hitboxes
}
