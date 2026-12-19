//! Shells out to the `aseprite` CLI to export a raw `.aseprite`/`.ase`
//! source into a plain spritesheet (+ JSON metadata) we can then read like
//! any other exported pack, and the fallback path for packs with no CLI
//! metadata at all (a plain frame-count-based idle strip).

use super::sheet_resolution::ResolvedImportSheet;
use anyhow::{Context, Result};
use image::GenericImageView;
use std::path::Path;
use std::process::Command as StdCommand;

pub(super) const ASEPRITE_BIN_ENV: &str = "MEDIUM_ASEPRITE_BIN";

pub(super) fn aseprite_cli_available() -> bool {
    StdCommand::new(aseprite_binary())
        .arg("--version")
        .output()
        .is_ok()
}

pub(super) fn export_raw_aseprite_sheet(path: &Path) -> Result<ResolvedImportSheet> {
    let temp_dir = tempfile::tempdir().context("Failed to create temporary export directory.")?;
    let sheet_path = temp_dir.path().join("sheet.png");
    let data_path = temp_dir.path().join("sheet.json");
    let aseprite_bin = aseprite_binary();
    let output = StdCommand::new(&aseprite_bin)
        .arg("--batch")
        .arg(path)
        .arg("--sheet-type")
        .arg("horizontal")
        .arg("--sheet")
        .arg(&sheet_path)
        .arg("--data")
        .arg(&data_path)
        .arg("--format")
        .arg("json-array")
        .arg("--list-tags")
        .output()
        .with_context(|| format!("Failed to launch Aseprite CLI for {}", path.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            "Aseprite CLI exited without an error message.".to_string()
        } else {
            stderr
        };
        anyhow::bail!(
            "Aseprite CLI failed to export '{}': {}",
            path.display(),
            detail
        );
    }

    if !sheet_path.exists() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let combined = [stderr.as_str(), stdout.as_str()]
            .into_iter()
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let combined_lower = combined.to_ascii_lowercase();
        if combined_lower.contains("trial version")
            || combined_lower.contains("save operation is not supported in trial version")
        {
            anyhow::bail!(
                "Aseprite CLI at '{}' appears to be the trial build, which cannot export sheets from raw .ase/.aseprite files. Use the full Aseprite build or import from an exported sheet/pack directory instead.",
                aseprite_bin
            );
        }

        let detail = if combined.is_empty() {
            "Aseprite CLI exited successfully but did not write the expected sheet image."
                .to_string()
        } else {
            combined
        };
        anyhow::bail!(
            "Aseprite CLI did not produce an exported sheet for {}: {}",
            path.display(),
            detail
        );
    }

    Ok(ResolvedImportSheet {
        sheet_path,
        data_path: Some(data_path),
        source_type: "aseprite-file".to_string(),
        source_file: Some(path.display().to_string()),
        used_aseprite_cli: true,
        _temp_dir: Some(temp_dir),
    })
}

fn aseprite_binary() -> String {
    std::env::var(ASEPRITE_BIN_ENV).unwrap_or_else(|_| "aseprite".to_string())
}

pub(super) fn extract_idle_strip(
    source_sheet: &Path,
    output_path: &Path,
    frame_width: u32,
    frame_height: u32,
    idle_frames: u32,
) -> Result<()> {
    let image = image::open(source_sheet)
        .with_context(|| format!("Failed to open imported sheet: {}", source_sheet.display()))?;
    let required_width = frame_width * idle_frames;
    let (width, height) = image.dimensions();

    anyhow::ensure!(
        width >= required_width,
        "Imported sheet is too narrow for {} frames of width {}: {}",
        idle_frames,
        frame_width,
        source_sheet.display()
    );
    anyhow::ensure!(
        height >= frame_height,
        "Imported sheet is shorter than the requested frame height {}: {}",
        frame_height,
        source_sheet.display()
    );

    let idle_strip = image.crop_imm(0, 0, required_width, frame_height);
    idle_strip.save(output_path).with_context(|| {
        format!(
            "Failed to save imported idle strip: {}",
            output_path.display()
        )
    })?;

    Ok(())
}
