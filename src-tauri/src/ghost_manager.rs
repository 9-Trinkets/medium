use crate::ghost_windows::{self, bubble_label, sprite_label};
use crate::logging;
use crate::protocol::{Command, Event, RoutedCommand, TtsSettings};
use crate::tts;
use crate::{BubbleMessage, BubbleStore};
use std::collections::BTreeSet;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast;

pub struct GhostManager {
    active_ghost: String,
    known_ghosts: BTreeSet<String>,
    ghost_order: Vec<String>,
    bubble_store: BubbleStore,
    evt_tx: broadcast::Sender<Event>,
}

impl GhostManager {
    pub fn new(
        initial_ghost: String,
        evt_tx: broadcast::Sender<Event>,
        bubble_store: BubbleStore,
    ) -> Self {
        let mut known_ghosts = BTreeSet::new();
        known_ghosts.insert(initial_ghost.clone());

        Self {
            active_ghost: initial_ghost.clone(),
            known_ghosts,
            ghost_order: vec![initial_ghost],
            bubble_store,
            evt_tx,
        }
    }

    pub fn spawn_initial_ghost(&mut self, app_handle: &AppHandle) {
        if app_handle
            .get_webview_window(&sprite_label(&self.active_ghost))
            .is_none()
        {
            self.create_ghost_windows(app_handle, &self.active_ghost.clone());
        }
    }

    pub fn handle_command(&mut self, app_handle: &AppHandle, routed: RoutedCommand) {
        let RoutedCommand { ghost, command } = routed;

        let is_global = matches!(command, Command::Status | Command::Ping);
        if !is_global && !matches!(command, Command::Close) {
            self.ensure_ghost_windows(app_handle, &ghost);
            self.active_ghost = ghost.clone();
        }

        match &command {
            Command::SwitchGhost { name } => {
                logging::info(format!("Summoned {}", name));
                self.ensure_ghost_windows(app_handle, name);
                self.active_ghost = name.clone();
            }
            Command::Speak {
                text,
                voice,
                sticky,
            } => {
                logging::info(format!(
                    "Speaking as {} (voice={}, sticky={})",
                    ghost,
                    voice.unwrap_or(true),
                    sticky
                ));
                self.deliver_speech(
                    app_handle,
                    &ghost,
                    text.clone(),
                    voice.unwrap_or(true),
                    *sticky,
                );
                return;
            }
            // SetFacing, Idle and Stop need no bespoke handling beyond a log
            // line: they fall through to the generic forward below, which
            // serializes `command` itself (via Command's own Serialize impl)
            // rather than hand-building JSON that could drift from it.
            Command::SetFacing { direction } => {
                logging::info(format!("Setting {} facing {}", ghost, direction));
            }
            Command::Idle | Command::Stop => {
                logging::info(format!("Idling {}", ghost));
            }
            Command::Close => {
                logging::info(format!("Closing ghost {}", ghost));
                self.dismiss_ghost(app_handle, &ghost);
                return;
            }
            Command::MoveTo { x, y } => {
                logging::info(format!("Moving {} to {},{}", ghost, x, y));
                if let Some(window) = app_handle.get_webview_window(&sprite_label(&ghost)) {
                    let _ = window.set_position(tauri::PhysicalPosition { x: *x, y: *y });
                }
            }
            Command::GetPosition => {
                if let Some(window) = app_handle.get_webview_window(&sprite_label(&ghost)) {
                    if let Ok(pos) = window.outer_position() {
                        if let Ok(size) = window.outer_size() {
                            let evt = Event::Position {
                                x: pos.x,
                                y: pos.y,
                                width: size.width as i32,
                                height: size.height as i32,
                                screen_w: 0,
                                screen_h: 0,
                            };
                            let _ = self.evt_tx.send(evt);
                        }
                    }
                }
            }
            Command::Ping => {
                let _ = self.evt_tx.send(Event::Pong);
            }
            Command::Status => {
                let evt = Event::Status {
                    active_ghost: self.active_ghost.clone(),
                    known_ghosts: self.known_ghosts.iter().cloned().collect(),
                };
                let _ = self.evt_tx.send(evt);
                return;
            }
            Command::PlayAnimation { name, loop_anim } => {
                logging::info(format!(
                    "Playing animation {} for {} (loop={})",
                    name, ghost, loop_anim
                ));
            }
            // Forwarded to the sprite window as-is by the fallthrough below.
            Command::Input { .. } => {}
        }

        app_handle
            .emit_to(sprite_label(&ghost), "ipc-command", &command)
            .ok();
    }

    fn deliver_speech(
        &self,
        app_handle: &AppHandle,
        ghost_name: &str,
        text: String,
        voice: bool,
        sticky: bool,
    ) {
        let message = BubbleMessage::new(text.clone(), sticky);
        let payload = message.to_bubble_update_payload();
        if let Ok(mut bubble_store) = self.bubble_store.lock() {
            bubble_store.insert(ghost_name.to_string(), message);
        }

        app_handle
            .emit_to(bubble_label(ghost_name), "update-bubble", payload)
            .ok();

        if let Some(bubble_window) = app_handle.get_webview_window(&bubble_label(ghost_name)) {
            // Sticky bubbles must accept clicks (to be dismissed); normal
            // bubbles stay click-through so they never steal focus.
            let _ = bubble_window.set_ignore_cursor_events(!sticky);
        }

        if voice {
            let tts_settings = Self::tts_settings_for(ghost_name);
            let speak_text = text.clone();
            let log_ghost = ghost_name.to_string();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = tts::speak(&speak_text, tts_settings).await {
                    logging::error(format!("TTS error for {}: {}", log_ghost, e));
                    eprintln!("TTS Error: {}", e);
                }
            });
        }
    }

    pub fn active_ghost(&self) -> &str {
        &self.active_ghost
    }

    pub fn known_ghosts(&self) -> impl Iterator<Item = &String> {
        self.known_ghosts.iter()
    }

    #[cfg(test)]
    fn ghost_order(&self) -> &[String] {
        &self.ghost_order
    }

    #[cfg(test)]
    fn switch_ghost(&mut self, ghost_name: String) {
        if self.known_ghosts.insert(ghost_name.clone()) {
            self.ghost_order.push(ghost_name.clone());
        }
        self.active_ghost = ghost_name;
    }

    fn ensure_ghost_windows(&mut self, app_handle: &AppHandle, ghost_name: &str) {
        if self.known_ghosts.insert(ghost_name.to_string()) {
            self.ghost_order.push(ghost_name.to_string());
            self.create_ghost_windows(app_handle, ghost_name);
        }
    }

    fn dismiss_ghost(&mut self, app_handle: &AppHandle, ghost_name: &str) {
        let removed_active = self.active_ghost == ghost_name;
        self.known_ghosts.remove(ghost_name);
        self.ghost_order.retain(|name| name != ghost_name);
        if let Ok(mut bubble_store) = self.bubble_store.lock() {
            bubble_store.remove(ghost_name);
        }

        if let Some(window) = app_handle.get_webview_window(&sprite_label(ghost_name)) {
            let _ = window.close();
        }
        if let Some(window) = app_handle.get_webview_window(&bubble_label(ghost_name)) {
            let _ = window.close();
        }

        if self.known_ghosts.is_empty() {
            // Keep the daemon alive even when no ghosts are active so agents can
            // summon new ghosts later without restarting Medium.
            return;
        }

        if removed_active {
            if let Some(next_ghost) = self.ghost_order.first().cloned() {
                self.active_ghost = next_ghost;
            }
        }
    }

    fn create_ghost_windows(&self, app_handle: &AppHandle, ghost_name: &str) {
        ghost_windows::create_ghost_windows(app_handle, ghost_name, &self.ghost_order);
    }

    fn tts_settings_for(ghost_name: &str) -> Option<TtsSettings> {
        match ghost_name {
            "pawn" => Some(TtsSettings {
                provider: Some("openai".to_string()),
                voice_id: Some("nova".to_string()),
            }),
            "archer" => Some(TtsSettings {
                provider: Some("elevenlabs".to_string()),
                voice_id: Some("VU16byTywsWv5JpI8rbc".to_string()),
            }),
            "warrior" => Some(TtsSettings {
                provider: Some("elevenlabs".to_string()),
                voice_id: Some("G7ILShrCNLfmS0A37SXS".to_string()),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn tracks_active_and_known_ghosts() {
        let (evt_tx, _) = broadcast::channel(10);
        let mut manager = GhostManager::new(
            "pawn".to_string(),
            evt_tx,
            std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        );

        manager.switch_ghost("archer".to_string());

        assert_eq!(manager.active_ghost(), "archer");
        assert!(manager.known_ghosts().any(|ghost| ghost == "pawn"));
        assert!(manager.known_ghosts().any(|ghost| ghost == "archer"));
    }

    #[test]
    fn keeps_known_ghosts_when_switching() {
        let (evt_tx, _) = broadcast::channel(10);
        let mut manager = GhostManager::new(
            "pawn".to_string(),
            evt_tx,
            std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        );

        manager.switch_ghost("warrior".to_string());
        manager.switch_ghost("archer".to_string());

        assert_eq!(manager.active_ghost(), "archer");
        assert_eq!(manager.known_ghosts().count(), 3);
    }

    #[test]
    fn preserves_summon_order_for_layout() {
        let (evt_tx, _) = broadcast::channel(10);
        let mut manager = GhostManager::new(
            "pawn".to_string(),
            evt_tx,
            std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        );

        manager.switch_ghost("archer".to_string());
        manager.switch_ghost("warrior".to_string());

        assert_eq!(
            manager.ghost_order(),
            &[
                "pawn".to_string(),
                "archer".to_string(),
                "warrior".to_string()
            ]
        );
    }
}
