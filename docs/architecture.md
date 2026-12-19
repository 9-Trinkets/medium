# Architecture

Medium combines a Tauri daemon, an MCP bridge, and a manifest-driven ghost format into a cohesive system for controlling sprite-based avatars.

## System design

```mermaid
flowchart LR
    Agent[Agent or user command] --> MCP[medium mcp]
    MCP --> IPC[Local IPC socket]
    IPC --> Daemon[medium daemon]
    Daemon --> Sprite[Ghost sprite window]
    Daemon --> Bubble[Speech bubble window]
    Daemon --> Config[ghost.toml + local config]
```

## Command flow

```mermaid
sequenceDiagram
    participant U as User or agent
    participant M as medium mcp
    participant D as daemon
    participant S as sprite window
    participant B as bubble window

    U->>M: speak / summon / animate
    M->>D: routed command
    D->>S: update ghost state
    D->>B: update bubble text
    D-->>U: status / logs / visible ghost response
```

## Events

The daemon broadcasts events (the `Event` enum) to every connected IPC client. A client
that keeps its connection open receives one newline-delimited JSON event per line on the
same socket it sent commands over — no separate event socket is used.

To subscribe:

1. Connect to the command socket: `/tmp/medium_ghost_<instance>_cmd.sock`
2. Keep the connection open (sending a command is not required to register)
3. Read subsequent lines — each is a serialized `Event`

Event catalog (the `type` field is the snake_case variant name):

- `status` — `{ active_ghost, known_ghosts }`: active ghost and all known ghosts
- `position` — `{ x, y, width, height, screen_w, screen_h }`: sprite window geometry
- `pong` — reply to a `ping` command
- `bubble_dismissed` — `{ ghost, text }`: emitted when the user clicks a sticky speech
  bubble to dismiss it. `text` is the bubble text the user acknowledged. Background
  watcher processes subscribe to this to clean up whatever they were waiting on.
- `thinking`, `text`, `tool_start`, `tool_done`, `done`, `idle`, `error`,
  `interrupted` — agent-session lifecycle events (legacy; not emitted by commands in this
  codebase, kept for protocol compatibility)

### Dismissal and background processes

Clicking a sticky bubble is a user gesture: the daemon hides the bubble, restores
click-through, and emits `bubble_dismissed`. The daemon does **not** track or terminate any
process — if a background watcher (e.g. a CI watch) should stop when the bubble is clicked,
that watcher subscribes to the socket, matches `bubble_dismissed` for its ghost, and exits
itself. See `skills/medium-rituals/SKILL.md` for the full pattern.

## Key components

- **Frontend (TypeScript)** — sprite rendering, bubble coordination, ghost manifest loading
- **Daemon (Rust)** — CLI, IPC socket server, window lifecycle management
- **MCP bridge** — exposes daemon commands to agents and Claude Code
- **Ghost manifests** — TOML-based format for frame size, animations, metadata, and provenance

See [Development](development.md#key-implementation-files) for a detailed file map.
