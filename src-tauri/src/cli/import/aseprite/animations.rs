//! Turns a resolved import sheet into the `AnimationConfig` list the ghost
//! manifest needs: either one animation per Aseprite frame tag (cropping
//! each tagged frame range into its own strip), or — when there's no tag
//! metadata at all — a single "idle" animation from the first N frames.

use super::cli_export::extract_idle_strip;
use super::sheet_resolution::ResolvedImportSheet;
use anyhow::{Context, Result};
use image::RgbaImage;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use tauri_app_lib::manifest::AnimationConfig;

#[derive(Debug, Deserialize)]
struct AsepriteSheetData {
    frames: Vec<AsepriteFrame>,
    #[serde(default)]
    meta: AsepriteSheetMeta,
}

#[derive(Debug, Deserialize)]
struct AsepriteFrame {
    frame: AsepriteRect,
}

#[derive(Debug, Deserialize)]
struct AsepriteRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

#[derive(Debug, Default, Deserialize)]
struct AsepriteSheetMeta {
    #[serde(default, rename = "frameTags")]
    frame_tags: Vec<AsepriteFrameTag>,
}

#[derive(Debug, Deserialize)]
struct AsepriteFrameTag {
    name: String,
    from: u32,
    to: u32,
}

pub(super) fn normalize_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|inner| !inner.is_empty())
        .map(ToOwned::to_owned)
}

pub(super) fn extract_import_animations(
    selected_sheet: &ResolvedImportSheet,
    animations_dir: &Path,
    extension: &str,
    frame_width: u32,
    frame_height: u32,
    idle_frames: u32,
) -> Result<Vec<AnimationConfig>> {
    if let Some(data_path) = &selected_sheet.data_path {
        let tagged_animations = extract_tagged_animations(
            &selected_sheet.sheet_path,
            data_path,
            animations_dir,
            frame_width,
            frame_height,
        )?;
        if !tagged_animations.is_empty() {
            return Ok(tagged_animations);
        }
    }

    let imported_animation = animations_dir.join(format!("idle.{extension}"));
    extract_idle_strip(
        &selected_sheet.sheet_path,
        &imported_animation,
        frame_width,
        frame_height,
        idle_frames,
    )?;

    Ok(vec![AnimationConfig {
        file: format!("resources/animations/idle.{extension}"),
        name: "idle".to_string(),
        intent: "Imported idle animation from an Aseprite-style source pack.".to_string(),
    }])
}

fn extract_tagged_animations(
    source_sheet: &Path,
    data_path: &Path,
    animations_dir: &Path,
    frame_width: u32,
    frame_height: u32,
) -> Result<Vec<AnimationConfig>> {
    let data = fs::read_to_string(data_path).with_context(|| {
        format!(
            "Failed to read exported Aseprite metadata: {}",
            data_path.display()
        )
    })?;
    let export: AsepriteSheetData = serde_json::from_str(&data).with_context(|| {
        format!(
            "Failed to parse exported Aseprite metadata: {}",
            data_path.display()
        )
    })?;

    if export.meta.frame_tags.is_empty() {
        return Ok(Vec::new());
    }

    let sheet = image::open(source_sheet)
        .with_context(|| format!("Failed to open imported sheet: {}", source_sheet.display()))?;
    let mut animations = Vec::new();
    let mut seen_names = HashSet::new();

    for tag in export.meta.frame_tags {
        anyhow::ensure!(
            tag.from <= tag.to,
            "Invalid Aseprite tag '{}' with range {}..{}",
            tag.name,
            tag.from,
            tag.to
        );

        let normalized_name = normalize_animation_name(&tag.name);
        anyhow::ensure!(
            !normalized_name.is_empty(),
            "Aseprite tag '{}' could not be converted into a usable animation name.",
            tag.name
        );
        anyhow::ensure!(
            seen_names.insert(normalized_name.clone()),
            "Aseprite tag '{}' collides with another animation name after normalization ('{}').",
            tag.name,
            normalized_name
        );

        let frames = export
            .frames
            .get(tag.from as usize..=tag.to as usize)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Aseprite tag '{}' references frames outside the exported sheet.",
                    tag.name
                )
            })?;
        let frame_count = frames.len() as u32;
        let mut strip = RgbaImage::new(frame_width * frame_count, frame_height);

        for (index, frame) in frames.iter().enumerate() {
            anyhow::ensure!(
                frame.frame.w == frame_width && frame.frame.h == frame_height,
                "Aseprite tag '{}' exported frame {} has dimensions {}x{}, expected {}x{}.",
                tag.name,
                index,
                frame.frame.w,
                frame.frame.h,
                frame_width,
                frame_height
            );
            let cropped =
                sheet.crop_imm(frame.frame.x, frame.frame.y, frame.frame.w, frame.frame.h);
            image::imageops::replace(
                &mut strip,
                &cropped.to_rgba8(),
                i64::from((index as u32) * frame_width),
                0,
            );
        }

        let output_path = animations_dir.join(format!("{normalized_name}.png"));
        strip.save(&output_path).with_context(|| {
            format!(
                "Failed to save imported animation strip '{}': {}",
                normalized_name,
                output_path.display()
            )
        })?;

        animations.push(AnimationConfig {
            file: format!("resources/animations/{normalized_name}.png"),
            name: normalized_name,
            intent: format!("Imported '{}' animation from Aseprite tags.", tag.name),
        });
    }

    Ok(animations)
}

fn normalize_animation_name(name: &str) -> String {
    let mut normalized = String::new();
    let mut last_was_dash = false;

    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            normalized.push(ch.to_ascii_lowercase());
            last_was_dash = false;
        } else if !normalized.is_empty() && !last_was_dash {
            normalized.push('-');
            last_was_dash = true;
        }
    }

    while normalized.ends_with('-') {
        normalized.pop();
    }

    normalized
}
