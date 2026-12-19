//! Window creation and layout for ghosts: sizing a ghost's sprite/bubble
//! windows from its manifest, positioning them on screen, and the labels
//! used to address them. Split out of `ghost_manager` because "how big is
//! this ghost's window and where does it go" is a different concern from
//! "what state does a ghost have and how do commands mutate it".

use crate::logging;
use serde::Deserialize;
use tauri::{AppHandle, Emitter, WebviewUrl, WebviewWindowBuilder};

const BUILTIN_VITA_MANIFEST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../src/assets/ghosts/vita/ghost.toml"
));

#[derive(Deserialize)]
struct BuiltinGhostManifest {
    sprite: BuiltinSpriteSection,
}

#[derive(Deserialize)]
struct BuiltinSpriteSection {
    frame_width: u32,
    frame_height: u32,
    #[serde(default = "default_builtin_scale")]
    scale: f64,
}

fn default_builtin_scale() -> f64 {
    1.0
}

pub fn sprite_label(ghost_name: &str) -> String {
    format!("ghost-{ghost_name}")
}

pub fn bubble_label(ghost_name: &str) -> String {
    format!("bubble-{ghost_name}")
}

pub fn title_case(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => "Ghost".to_string(),
    }
}

pub fn ghost_layout(index: usize) -> (f64, f64) {
    let column = (index % 2) as f64;
    let row = (index / 2) as f64;
    let x = 600.0 + (column * 350.0);
    let y = 400.0 + (row * 400.0);
    (x, y)
}

fn scaled_window_size(frame_width: u32, frame_height: u32, scale: f64) -> (f64, f64) {
    const SPRITE_WINDOW_VERTICAL_PADDING: f64 = 64.0;

    let width = frame_width as f64 * scale;
    let height = (frame_height as f64 * scale) + SPRITE_WINDOW_VERTICAL_PADDING;
    (width, height)
}

fn builtin_ghost_window_size(ghost_name: &str) -> Option<(f64, f64)> {
    let raw_manifest = match ghost_name {
        "vita" => BUILTIN_VITA_MANIFEST,
        _ => return None,
    };

    let manifest: BuiltinGhostManifest = toml::from_str(raw_manifest).ok()?;
    Some(scaled_window_size(
        manifest.sprite.frame_width,
        manifest.sprite.frame_height,
        manifest.sprite.scale,
    ))
}

/// Determine a ghost's sprite window size, preferring (in order) a preview
/// path override, its manifest in the configured ghosts directory, a
/// built-in manifest, and finally a hardcoded fallback.
pub fn get_ghost_window_size(ghost_name: &str) -> (f64, f64) {
    // Try to load the ghost manifest from the preview path first (for custom ghosts)
    if let Ok(preview_path) = std::env::var("MEDIUM_PREVIEW_GHOST_PATH") {
        if let Ok(manifest) =
            crate::manifest::GhostManifest::load_and_validate(std::path::Path::new(&preview_path))
        {
            return scaled_window_size(
                manifest.sprite.frame_width,
                manifest.sprite.frame_height,
                manifest.sprite.scale,
            );
        }
    }

    // Try to load from configured ghosts directory
    if let Ok(ghosts_dir) = crate::config::ghosts_dir() {
        let ghost_path = ghosts_dir.join(ghost_name);
        if let Ok(manifest) = crate::manifest::GhostManifest::load_and_validate(&ghost_path) {
            return scaled_window_size(
                manifest.sprite.frame_width,
                manifest.sprite.frame_height,
                manifest.sprite.scale,
            );
        }
    }

    if let Some(size) = builtin_ghost_window_size(ghost_name) {
        return size;
    }

    // Fall back to a simple 1x default when no manifest is available.
    (240.0, 260.0)
}

/// Create the sprite and bubble windows for `ghost_name`, positioned by its
/// index in `ghost_order` (summon order determines on-screen layout).
pub fn create_ghost_windows(app_handle: &AppHandle, ghost_name: &str, ghost_order: &[String]) {
    let ghost_index = ghost_order
        .iter()
        .position(|name| name == ghost_name)
        .unwrap_or(0);
    let (x, y) = ghost_layout(ghost_index);
    let sprite_label = sprite_label(ghost_name);
    let bubble_label = bubble_label(ghost_name);
    let title = title_case(ghost_name);

    // Try to determine window size from ghost manifest
    let (window_width, window_height) = get_ghost_window_size(ghost_name);

    let sprite = WebviewWindowBuilder::new(
        app_handle,
        sprite_label.clone(),
        WebviewUrl::App("index.html".into()),
    )
    .title(&title)
    .inner_size(window_width, window_height)
    .position(x, y)
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .focused(false)
    .build();

    if let Err(err) = sprite {
        logging::error(format!(
            "Failed to create sprite window for {}: {}",
            ghost_name, err
        ));
        eprintln!("Failed to create sprite window for {ghost_name}: {err}");
        return;
    }

    let bubble = WebviewWindowBuilder::new(
        app_handle,
        bubble_label.clone(),
        WebviewUrl::App("index.html".into()),
    )
    .title(format!("{title} Bubble"))
    .inner_size(400.0, 240.0)
    .position(x - 80.0, y - 240.0)
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .focused(false)
    .build();

    if let Ok(bubble) = bubble {
        let _ = bubble.set_focusable(false);
        // Click-through by default: a plain (non-sticky) bubble must
        // never intercept clicks meant for whatever's behind it, or
        // steal focus. deliver_speech flips this to `false` for sticky
        // bubbles (so "Click to dismiss" works) and dismiss_bubble
        // flips it back to `true` when one is dismissed. If you're
        // chasing "my click isn't reaching the bubble window", or the
        // reverse, this is the flag — it's OS-level, so CSS
        // `pointer-events` on its own has no effect on it.
        let _ = bubble.set_ignore_cursor_events(true);
    }

    let emit_handle = app_handle.clone();
    let ghost_name = ghost_name.to_string();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
        emit_handle
            .emit_to(
                sprite_label,
                "ipc-command",
                serde_json::json!({
                    "type": "switch_ghost",
                    "name": ghost_name
                }),
            )
            .ok();
    });
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn generates_window_labels() {
        assert_eq!(sprite_label("pawn"), "ghost-pawn");
        assert_eq!(bubble_label("archer"), "bubble-archer");
        assert_eq!(title_case("warrior"), "Warrior");
    }

    #[test]
    fn sizes_builtin_vita_from_embedded_manifest() {
        assert_eq!(builtin_ghost_window_size("vita"), Some((96.0, 160.0)));
    }
}
