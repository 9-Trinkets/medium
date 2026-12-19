//! Talks to the Medium daemon over its Unix-socket IPC protocol: sending a
//! command, and spawning the daemon (and waiting for it to come up) if it
//! isn't already running. Split out of `mcp` because "how do we reach the
//! daemon process" is a different concern from "what MCP tools do we
//! expose", even though the MCP tool handlers are the only caller today.

use crate::ipc::{get_socket_paths, DEFAULT_DAEMON_INSTANCE};
use crate::protocol::{Command, RoutedCommand};
use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use std::fs::{self, OpenOptions};
use std::path::Path;
use std::process::{Command as StdCommand, Stdio};
use std::time::Duration;
use tokio::net::UnixStream;
use tokio_util::codec::{Framed, LinesCodec};

pub async fn send_command(ghost_name: &str, cmd: Command) -> Result<String> {
    let (cmd_path, _) = get_socket_paths(DEFAULT_DAEMON_INSTANCE);
    match send_command_once(&cmd_path, ghost_name, cmd.clone()).await {
        Ok(()) => {}
        Err(first_error) => {
            ensure_daemon_running().await?;
            send_command_once(&cmd_path, ghost_name, cmd)
                .await
                .with_context(|| {
                    format!("Failed after daemon recovery attempt: {}", first_error)
                })?;
        }
    }

    Ok("Success".to_string())
}

async fn send_command_once(cmd_path: &Path, ghost_name: &str, cmd: Command) -> Result<()> {
    let stream = UnixStream::connect(cmd_path)
        .await
        .with_context(|| format!("Could not connect to Medium daemon at {:?}", cmd_path))?;

    let mut framed = Framed::new(stream, LinesCodec::new());
    let line = serde_json::to_string(&RoutedCommand {
        ghost: ghost_name.to_string(),
        command: cmd,
    })?;
    framed.send(line).await?;
    Ok(())
}

pub(crate) async fn daemon_socket_is_responsive(cmd_path: &Path) -> bool {
    if !cmd_path.exists() {
        return false;
    }

    let stream = match UnixStream::connect(cmd_path).await {
        Ok(stream) => stream,
        Err(_) => return false,
    };

    let mut framed = Framed::new(stream, LinesCodec::new());
    let status = match serde_json::to_string(&RoutedCommand {
        ghost: "default".to_string(),
        command: Command::Status,
    }) {
        Ok(value) => value,
        Err(_) => return false,
    };

    if framed.send(status).await.is_err() {
        return false;
    }

    matches!(
        tokio::time::timeout(Duration::from_millis(800), framed.next()).await,
        Ok(Some(Ok(_)))
    )
}

async fn ensure_daemon_running() -> Result<()> {
    let (cmd_path, _) = get_socket_paths(DEFAULT_DAEMON_INSTANCE);
    if daemon_socket_is_responsive(&cmd_path).await {
        return Ok(());
    }

    // Do NOT unlink the socket path here. Ownership of the path is decided
    // exclusively by `bind()` inside IpcServer::run: a second daemon that
    // finds a live, responsive listener on AddrInUse steps aside and exits.
    // If we deleted the file first, a live-but-slow daemon's socket would be
    // unlinked before the replacement boots, the replacement's bind would
    // then succeed, and the original daemon (still running, still holding the
    // inode) would be orphaned — leaving two live `medium daemon` processes.
    // Stale sockets from a crashed daemon are reconciled by the daemon itself.

    let exe_path = std::env::current_exe()?;
    let log_path = crate::config::log_file_path()?;
    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let log_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .context("Could not open daemon log file")?;

    StdCommand::new(exe_path)
        .arg("daemon")
        .stdout(Stdio::from(log_file.try_clone()?))
        .stderr(Stdio::from(log_file))
        .spawn()
        .context("Failed to spawn Medium daemon")?;

    for _ in 0..10 {
        if daemon_socket_is_responsive(&cmd_path).await {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    anyhow::bail!("Medium daemon failed to become responsive within timeout.")
}

/// Serializes tests that bind or connect to the real daemon socket path so
/// they don't race each other. Shared with mcp's tests, which touch the
/// same socket through the MCP tool layer.
#[cfg(test)]
pub(crate) fn test_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use futures_util::StreamExt;
    use tokio::net::UnixListener;

    #[tokio::test]
    async fn test_daemon_socket_is_responsive_false_when_socket_missing() -> Result<()> {
        let _guard = test_lock().lock().await;
        let (cmd_path, _) = get_socket_paths(DEFAULT_DAEMON_INSTANCE);
        if cmd_path.exists() {
            let _ = std::fs::remove_file(&cmd_path);
        }

        assert!(!daemon_socket_is_responsive(&cmd_path).await);
        Ok(())
    }

    #[tokio::test]
    async fn test_daemon_socket_is_responsive_true_for_status_reply() -> Result<()> {
        let _guard = test_lock().lock().await;
        let (cmd_path, _) = get_socket_paths(DEFAULT_DAEMON_INSTANCE);
        if cmd_path.exists() {
            let _ = std::fs::remove_file(&cmd_path);
        }
        let listener = UnixListener::bind(&cmd_path)?;

        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                let mut framed = Framed::new(stream, LinesCodec::new());
                if let Some(Ok(_line)) = framed.next().await {
                    let _ = framed
                        .send(
                            serde_json::json!({
                                "type": "status",
                                "active_ghost": "vita",
                                "known_ghosts": ["vita"]
                            })
                            .to_string(),
                        )
                        .await;
                }
            }
        });

        assert!(daemon_socket_is_responsive(&cmd_path).await);
        Ok(())
    }
}
