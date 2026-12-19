# Medium rituals patterns

## Default stance

Use one ghost unless the user clearly wants a cast of characters. Keep behavior legible:

1. summon
2. speak
3. animate for the current phase
4. face toward work or toward delivery

## Good speech style

Prefer lines like:

- "On it."
- "Found the issue."
- "Making the change now."
- "Done."

Avoid lines that read like tool logs, plans, or file-path dumps.

## Animation choices

Map one animation to one phase when possible:

- `idle` for steady work
- `talk` for visible response
- ghost-specific emphasis animations for celebrations or alerts

Do not change animation on every tool call.

## Facing choices

Use simple defaults:

- face right while working
- face left while presenting or acknowledging the user

Keep the choice stable unless there is a meaningful shift in scene or tone.

## Multi-ghost scenes

Use multiple ghosts sparingly. When using them:

1. summon each ghost intentionally
2. target every action with `ghost=<name>`
3. keep one ghost primary so the scene stays readable

## Silence and dismissal

Not every step needs speech. Skip speech for trivial internal progress.

Dismiss a ghost only when the user asks or when the interaction clearly benefits from an exit beat.

### Sticky bubbles and background watchers

A sticky bubble (`speak(text, sticky=True, voice=False)`) stays visible until the user clicks it.
Clicking it emits a `bubble_dismissed` event over the IPC socket for the owning ghost, then hides
the bubble and restores click-through. This is a user-gesture acknowledgment, distinct from the
MCP `dismiss` tool, which removes a ghost persona entirely.

When your work outlives the current turn and reports asynchronously (for example, watching a CI
run), let the watcher own its own lifecycle rather than expecting the daemon to clean it up:

1. Post the sticky bubble: `speak(text, sticky=True, voice=False, ghost=...)`
2. Spawn your watcher detached, with its own connection to the daemon's command socket
   (`/tmp/medium_ghost_<instance>_cmd.sock`), and read newline-delimited JSON events.
3. When the user clicks the bubble, match `bubble_dismissed` for your ghost and the text you
   posted, then clean up and exit.

The daemon never tracks or kills your process. Without a subscriber, the watcher simply keeps
running until it finishes on its own (for example, `gh run watch --exit-status` returns when the
run ends).
