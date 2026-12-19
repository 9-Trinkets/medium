//! Imports a ghost from an Aseprite-style source: an already-exported
//! spritesheet (+ optional pack directory of them), or a raw `.aseprite`/
//! `.ase` file exported on the fly via the Aseprite CLI. Split across three
//! concerns, each in its own submodule:
//! - `sheet_resolution` — which sheet/source file are we actually importing
//! - `cli_export` — shelling out to `aseprite` to export a raw source file
//! - `animations` — turning a resolved sheet into manifest `AnimationConfig`s
//!
//! This file keeps only the public entry point (`AsepriteImporter`) that
//! wires those three together into a full ghost import.

mod animations;
mod cli_export;
mod sheet_resolution;

use super::{AsepriteImportArgs, GhostImporter};
use animations::{extract_import_animations, normalize_optional};
use anyhow::{Context, Result};
use cli_export::aseprite_cli_available;
use sheet_resolution::{resolve_import_sheet, SUPPORTED_SOURCE_EXTENSIONS};
use std::fs;
use std::path::{Path, PathBuf};
use tauri_app_lib::config;
use tauri_app_lib::manifest::{GhostManifest, GhostSection, ProvenanceSection, SpriteSection};

pub struct AsepriteImporter {
    args: AsepriteImportArgs,
}

impl AsepriteImporter {
    pub fn new(args: AsepriteImportArgs) -> Self {
        Self { args }
    }
}

impl GhostImporter for AsepriteImporter {
    fn run(&self) -> Result<()> {
        anyhow::ensure!(
            !self.args.name.trim().is_empty(),
            "Ghost name must not be empty."
        );
        anyhow::ensure!(
            self.args.frame_width > 0,
            "--frame-width must be greater than 0."
        );
        anyhow::ensure!(
            self.args.frame_height > 0,
            "--frame-height must be greater than 0."
        );
        anyhow::ensure!(
            self.args.idle_frames > 0,
            "--idle-frames must be greater than 0."
        );
        anyhow::ensure!(self.args.fps > 0, "--fps must be greater than 0.");

        let source_path = Path::new(&self.args.source)
            .canonicalize()
            .with_context(|| format!("Import source not found: {}", self.args.source))?;
        let selected_sheet = resolve_import_sheet(&source_path, self.args.sheet.as_deref())?;
        let target_path = resolve_target_path(&self.args.name, self.args.path.as_deref())?;

        if target_path.exists() {
            anyhow::bail!(
                "Target ghost path already exists: {}",
                target_path.display()
            );
        }

        let animations_dir = target_path.join("resources").join("animations");
        fs::create_dir_all(&animations_dir).with_context(|| {
            format!(
                "Failed to create imported ghost animations directory: {}",
                animations_dir.display()
            )
        })?;

        let extension = selected_sheet
            .sheet_path
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .filter(|value| SUPPORTED_SOURCE_EXTENSIONS.contains(&value.as_str()))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Unsupported import source: {}",
                    selected_sheet.sheet_path.display()
                )
            })?;

        let animations = extract_import_animations(
            &selected_sheet,
            &animations_dir,
            &extension,
            self.args.frame_width,
            self.args.frame_height,
            self.args.idle_frames,
        )?;
        let initial_animation = if animations.iter().any(|animation| animation.name == "idle") {
            Some("idle".to_string())
        } else {
            animations.first().map(|animation| animation.name.clone())
        };

        let manifest = GhostManifest {
            ghost: GhostSection {
                name: self.args.name.clone(),
                description: self
                    .args
                    .description
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("An imported ghost created from an Aseprite-style source pack.")
                    .to_string(),
            },
            tts: None,
            provenance: Some(ProvenanceSection {
                source_type: selected_sheet.source_type.clone(),
                source: Some(source_path.display().to_string()),
                source_file: selected_sheet.source_file.clone(),
                artist: normalize_optional(self.args.artist.as_deref()),
                attribution: normalize_optional(self.args.attribution.as_deref()),
                license: normalize_optional(self.args.license_notes.as_deref()),
                notes: normalize_optional(self.args.notes.as_deref()),
            }),
            sprite: SpriteSection {
                enabled: true,
                frame_width: self.args.frame_width,
                frame_height: self.args.frame_height,
                fps: self.args.fps,
                scale: 1.0,
                flip_horizontal: false,
                animations,
                initial_animation,
            },
        };

        let manifest_path = target_path.join("ghost.toml");
        let manifest_body = toml::to_string_pretty(&manifest)?;
        fs::write(&manifest_path, manifest_body)
            .with_context(|| format!("Failed to write {}", manifest_path.display()))?;

        GhostManifest::load_and_validate(&target_path)?;

        println!("✅ Imported ghost created at: {}", target_path.display());
        println!("  Source: {}", source_path.display());
        println!("  Sheet: {}", selected_sheet.sheet_path.display());
        println!("  Name: {}", self.args.name);
        if selected_sheet.used_aseprite_cli {
            println!("  Note: Exported raw Aseprite source through the Aseprite CLI.");
        } else if !aseprite_cli_available() {
            println!("  Note: Aseprite CLI not found; imported from exported sheet assets.");
        }
        println!(
            "  Next step: medium ghosts preview {}",
            target_path.display()
        );

        Ok(())
    }
}

fn resolve_target_path(name: &str, output_path: Option<&str>) -> Result<PathBuf> {
    if let Some(path) = output_path {
        return Ok(PathBuf::from(path));
    }

    let ghosts_dir = config::ghosts_dir()?;
    fs::create_dir_all(&ghosts_dir).with_context(|| {
        format!(
            "Failed to create ghosts directory: {}",
            ghosts_dir.display()
        )
    })?;
    Ok(ghosts_dir.join(name))
}

#[cfg(test)]
mod integration_tests {
    use super::cli_export::ASEPRITE_BIN_ENV;
    use super::*;
    use image::{ImageBuffer, Rgba};
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use tempfile::tempdir;

    #[test]
    fn imports_first_idle_frames_from_sheet_directory() -> Result<()> {
        let temp = tempdir()?;
        let source_dir = temp.path().join("source");
        let sheets_dir = source_dir.join("sheets");
        fs::create_dir_all(&sheets_dir)?;

        let mut image = ImageBuffer::<Rgba<u8>, Vec<u8>>::new(96, 24);
        for (x, _, pixel) in image.enumerate_pixels_mut() {
            let frame = (x / 24) as u8;
            *pixel = Rgba([frame * 40, 100, 200, 255]);
        }
        image.save(sheets_dir.join("demo.png"))?;

        let target = temp.path().join("ghosts").join("demo");
        AsepriteImporter::new(AsepriteImportArgs {
            source: source_dir.to_string_lossy().to_string(),
            name: "demo".to_string(),
            path: Some(target.to_string_lossy().to_string()),
            sheet: Some("demo.png".to_string()),
            description: Some("Imported demo ghost.".to_string()),
            artist: Some("Artist".to_string()),
            attribution: Some("Credit the artist.".to_string()),
            license_notes: Some("Allowed for testing.".to_string()),
            notes: Some("Imported in a test.".to_string()),
            frame_width: 24,
            frame_height: 24,
            idle_frames: 4,
            fps: 8,
        })
        .run()?;

        let manifest = GhostManifest::load_and_validate(&target)?;
        assert_eq!(manifest.ghost.name, "demo");
        assert_eq!(manifest.sprite.animations.len(), 1);
        assert_eq!(
            manifest.provenance.unwrap().artist.as_deref(),
            Some("Artist")
        );
        assert!(target.join("resources/animations/idle.png").exists());

        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn imports_raw_aseprite_file_through_cli() -> Result<()> {
        let temp = tempdir()?;
        let source_file = temp.path().join("demo.aseprite");
        fs::write(&source_file, b"fake aseprite source")?;

        let fixture_sheet = temp.path().join("fixture.png");
        let mut image = ImageBuffer::<Rgba<u8>, Vec<u8>>::new(96, 24);
        for (x, _, pixel) in image.enumerate_pixels_mut() {
            let frame = (x / 24) as u8;
            *pixel = Rgba([frame * 50, 120, 180, 255]);
        }
        image.save(&fixture_sheet)?;

        let fake_aseprite = temp.path().join("fake-aseprite.sh");
        let metadata_path = temp.path().join("fixture.json");
        fs::write(
            &metadata_path,
            r#"{
  "frames": [
    { "frame": { "x": 0, "y": 0, "w": 24, "h": 24 } },
    { "frame": { "x": 24, "y": 0, "w": 24, "h": 24 } },
    { "frame": { "x": 48, "y": 0, "w": 24, "h": 24 } },
    { "frame": { "x": 72, "y": 0, "w": 24, "h": 24 } }
  ],
  "meta": {
    "frameTags": [
      { "name": "Idle", "from": 0, "to": 1 },
      { "name": "Run", "from": 2, "to": 3 }
    ]
  }
}"#,
        )?;
        fs::write(
            &fake_aseprite,
            format!(
                "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo \"Aseprite 1.3\"\n  exit 0\nfi\nsheet=\"\"\ndata=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in\n    --sheet)\n      sheet=\"$2\"\n      shift 2\n      ;;\n    --data)\n      data=\"$2\"\n      shift 2\n      ;;\n    *)\n      shift\n      ;;\n  esac\ndone\ncp \"{}\" \"$sheet\"\ncp \"{}\" \"$data\"\n",
                fixture_sheet.display(),
                metadata_path.display()
            ),
        )?;
        let mut perms = fs::metadata(&fake_aseprite)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&fake_aseprite, perms)?;

        let target = temp.path().join("ghosts").join("demo-cli");
        let previous = std::env::var_os(ASEPRITE_BIN_ENV);
        std::env::set_var(ASEPRITE_BIN_ENV, &fake_aseprite);

        let result = AsepriteImporter::new(AsepriteImportArgs {
            source: source_file.to_string_lossy().to_string(),
            name: "demo-cli".to_string(),
            path: Some(target.to_string_lossy().to_string()),
            sheet: None,
            description: Some("Imported through the CLI.".to_string()),
            artist: Some("Artist".to_string()),
            attribution: Some("Credit the artist.".to_string()),
            license_notes: None,
            notes: None,
            frame_width: 24,
            frame_height: 24,
            idle_frames: 4,
            fps: 8,
        })
        .run();

        match previous {
            Some(value) => std::env::set_var(ASEPRITE_BIN_ENV, value),
            None => std::env::remove_var(ASEPRITE_BIN_ENV),
        }

        result?;

        let manifest = GhostManifest::load_and_validate(&target)?;
        let provenance = manifest.provenance.unwrap();
        assert_eq!(provenance.source_type, "aseprite-file");
        assert_eq!(
            provenance.source_file,
            Some(source_file.canonicalize()?.display().to_string())
        );
        assert_eq!(manifest.sprite.animations.len(), 2);
        assert_eq!(manifest.sprite.initial_animation.as_deref(), Some("idle"));
        assert!(target.join("resources/animations/idle.png").exists());
        assert!(target.join("resources/animations/run.png").exists());

        Ok(())
    }
}
