//! Figures out which sheet image (and, if present, its exported animation
//! metadata) a `medium ghosts import aseprite` invocation should use: an
//! explicit file, an explicit `--sheet` inside a pack directory, the sole
//! exported sheet auto-discovered in one, or a raw `.aseprite`/`.ase` file
//! that needs exporting first via the Aseprite CLI (see `cli_export`).

use super::cli_export::{aseprite_cli_available, export_raw_aseprite_sheet};
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

pub(super) const SUPPORTED_SOURCE_EXTENSIONS: &[&str] = &["png", "gif", "webp", "jpg", "jpeg"];
const ASEPRITE_SOURCE_EXTENSIONS: &[&str] = &["ase", "aseprite"];

pub(super) struct ResolvedImportSheet {
    pub(super) sheet_path: PathBuf,
    pub(super) data_path: Option<PathBuf>,
    pub(super) source_type: String,
    pub(super) source_file: Option<String>,
    pub(super) used_aseprite_cli: bool,
    pub(super) _temp_dir: Option<TempDir>,
}

pub(super) fn resolve_import_sheet(
    source_path: &Path,
    sheet: Option<&str>,
) -> Result<ResolvedImportSheet> {
    if source_path.is_file() {
        return resolve_source_file(source_path);
    }

    if !source_path.is_dir() {
        anyhow::bail!(
            "Import source must be a file or directory: {}",
            source_path.display()
        );
    }

    if let Some(sheet_name) = sheet {
        let explicit = source_path.join(sheet_name);
        let nested = source_path.join("sheets").join(sheet_name);
        if explicit.exists() {
            return Ok(ResolvedImportSheet {
                sheet_path: resolve_source_file(&explicit)?.sheet_path,
                data_path: None,
                source_type: "aseprite-pack".to_string(),
                source_file: Some(explicit.display().to_string()),
                used_aseprite_cli: false,
                _temp_dir: None,
            });
        }
        if nested.exists() {
            return Ok(ResolvedImportSheet {
                sheet_path: resolve_source_file(&nested)?.sheet_path,
                data_path: None,
                source_type: "aseprite-pack".to_string(),
                source_file: Some(nested.display().to_string()),
                used_aseprite_cli: false,
                _temp_dir: None,
            });
        }
        anyhow::bail!(
            "Could not find sheet '{}' in {} or {}/sheets",
            sheet_name,
            source_path.display(),
            source_path.display()
        );
    }

    let candidates = discover_sheet_candidates(source_path)?;
    match candidates.as_slice() {
        [] => anyhow::bail!(
            "No exported sheet files found under {}. Pass a file path directly or use --sheet.",
            source_path.display()
        ),
        [single] => Ok(ResolvedImportSheet {
            sheet_path: single.clone(),
            data_path: None,
            source_type: "aseprite-pack".to_string(),
            source_file: Some(single.display().to_string()),
            used_aseprite_cli: false,
            _temp_dir: None,
        }),
        many => {
            let listed = many
                .iter()
                .map(|path| {
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(", ");
            anyhow::bail!(
                "Multiple exported sheets were found under {}. Re-run with --sheet <filename>. Candidates: {}",
                source_path.display(),
                listed
            );
        }
    }
}

fn discover_sheet_candidates(source_path: &Path) -> Result<Vec<PathBuf>> {
    let mut candidates = Vec::new();
    for base in [source_path.join("sheets"), source_path.to_path_buf()] {
        if !base.exists() || !base.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&base).with_context(|| {
            format!("Failed to read import source directory: {}", base.display())
        })? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|value| value.to_str()) else {
                continue;
            };
            let ext = ext.to_ascii_lowercase();
            if SUPPORTED_SOURCE_EXTENSIONS.contains(&ext.as_str()) {
                candidates.push(path);
            }
        }
        if !candidates.is_empty() {
            candidates.sort();
            candidates.dedup();
            break;
        }
    }

    Ok(candidates)
}

pub(super) fn resolve_source_file(path: &Path) -> Result<ResolvedImportSheet> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .ok_or_else(|| {
            anyhow::anyhow!("Import source has no file extension: {}", path.display())
        })?;

    if SUPPORTED_SOURCE_EXTENSIONS.contains(&extension.as_str()) {
        return Ok(ResolvedImportSheet {
            sheet_path: path.to_path_buf(),
            data_path: None,
            source_type: "spritesheet".to_string(),
            source_file: None,
            used_aseprite_cli: false,
            _temp_dir: None,
        });
    }

    if ASEPRITE_SOURCE_EXTENSIONS.contains(&extension.as_str()) {
        if !aseprite_cli_available() {
            anyhow::bail!(
                "Aseprite CLI not found, and '{}' is a raw Aseprite source file. Export a spritesheet first or point the importer at a pack directory with sheets/.",
                path.display()
            );
        }
        return export_raw_aseprite_sheet(path);
    }

    anyhow::bail!("Unsupported import source: {}", path.display())
}
