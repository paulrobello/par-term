# par-mux Integration

> A **window** holds **tabs**; a tab holds **panes**. A window can be **attached** to one par-mux **session**, in which case its tabs live in the daemon and survive quitting par-term. **Detach** leaves them running; **End session** ends them.

par-term can attach to [par-mux](https://github.com/paulrobello/par-mux) sessions: a par-term window becomes a client of a session owned by the par-mux daemon, with one tab per session window, so your windows, panes, and running programs keep running when you close the window, detach, or quit par-term itself. Reattach later — even after a crash — and every pane is reseeded with its live screen before new output arrives. Closing a **tab** closes its session window (the tmux semantic — the session itself survives while any window or the daemon lives); closing the **last attached tab** instead asks first — **Detach** (the default) leaves the session running in the daemon for reattach, **End session** kills every window and pane in it, and Cancel keeps the tab. Closing a tab's last **pane** instead closes just the tab and leaves the session window running for reattach.

On top of sessions, par-mux carries an **agent roster**: what coding agents (Claude Code, Codex, Grok, pi, omp, …) are running inside the session's panes and whether each is working, blocked, asking a question, or idle. par-term surfaces that roster in a status-bar widget and a command-palette picker.

## Table of Contents

- [What par-mux gives you](#what-par-mux-gives-you)
  - [How par-mux maps onto par-term](#how-par-mux-maps-onto-par-term)
- [Requirements](#requirements)
- [Setup](#setup)
- [Shell completions](#shell-completions)
- [Attaching](#attaching)
- [Working in a mux pane](#working-in-a-mux-pane)
- [Inline graphics and file drops](#inline-graphics-and-file-drops)
- [Pane environment](#pane-environment)
- [Detach and reattach](#detach-and-reattach)
- [Daemon lifecycle and the stale-daemon check](#daemon-lifecycle-and-the-stale-daemon-check)
- [Agent roster](#agent-roster)
- [Socket location contract](#socket-location-contract)
- [Troubleshooting](#troubleshooting)

## What par-mux gives you

| | par-mux session | ordinary par-term tab |
|---|---|---|
| Panes survive closing the tab/window | Yes — the daemon owns the session | No |
| Panes survive quitting par-term | Yes | No |
| Splits, focus, and resize negotiated with other clients | Yes | n/a |
| Agent roster (who is running, blocked vs working) | Yes | Detected working only |

A par-mux session is the direct analogue of a tmux session: the daemon is the counterpart of the tmux server, and the integration reuses par-term's tmux control-mode sync layer. If you know tmux sessions, you know the model.

**New tabs default to par-mux** (`use_mux_by_default`, off by default): a new tab in an unattached window is a plain local shell unless you attach explicitly. Turning the setting on (Settings → Sessions → par-mux) changes this: the tab still opens as a local shell immediately, and at the same time starts (or joins) the default par-mux session — `main` — so the window attaches and every further new tab is a daemon window that survives closing par-term and comes back on the next attach. Once the attach lands, the untouched local first tab is replaced by the session's first daemon window in the same tab slot; if you already typed into it (or split or renamed it), it stays local and the daemon window opens beside it. Restored windows follow the same setting: a saved window that recorded no session reopens through the default session, with a placeholder shell that the first daemon window replaces. A profile can opt out per profile — the profile editor's **Session** sub-tab has a **Use Mux By Default** chooser (`use_mux_by_default` on the profile; the empty choice inherits the global setting) — and a plain profile's own tab stays local either way, so its shell and working directory still apply. When the daemon cannot start or the create fails, the window stays unattached and the tab is simply the local shell (the failure is logged); there is never a dead tab. Tab creation itself — the chords, the position, the profile a new tab runs — is in [TABS.md](TABS.md#new-tabs-and-the-default-par-mux-session).

### How par-mux maps onto par-term

par-mux has three levels, session → window → pane (tmux's model, with ids `$N`, `@N`, `%N`). par-term maps them the same way as its tmux integration:

| par-mux | par-term |
|---|---|
| daemon (one per socket name) | nothing — it runs outside par-term and outlives it |
| session `$N` | one par-term **window** (the connection lives on the window) |
| window `@N` | a **tab** in that window |
| pane `%N` | a split pane in that tab |

par-term's own labels always say **tab** for a daemon window, and use **session** only for a par-mux or tmux session. The same bridging table, seen from par-term's side:

| par-term says | par-mux / tmux says |
|---|---|
| Window (attached) | Client |
| Tab | Window |
| Pane | Pane |
| Session | Session |

The full vocabulary, including which old labels were renamed, is in the [documentation style guide](../DOCUMENTATION_STYLE_GUIDE.md#par-term-vocabulary-uxmd-t1-t8).

The **session chip** at the start of the tab bar (top of a vertical bar) shows the attached session's name, `N hidden` for tabs whose last pane you closed (they keep running daemon-side), and the daemon's health when it is not plain connected (attaching, not responding, out of date). A par-mux error — a failed split, a lost daemon connection, a refused attach — also stays on the chip, in red, until you dismiss it with its ×, so a two-second toast cannot hide it. Click the chip to open the session picker. Each attached tab carries its own 🔗 badge (hover names the session); a local tab in the same window has none.

Opening a profile with `mux_session_name` in a window starts the attach; every window in the session then gets its own tab in that par-term window, and new session windows arrive as new tabs. While attached, tab operations map onto daemon windows: **Cmd+T / New Tab** asks the daemon for a `new-window` (the tab arrives as the daemon's `%window-add`), a tab's title carries the daemon window's name (renaming a tab sends `rename-window`, so names survive detach; clearing the name sends the tab's automatic title, since the daemon keeps no empty name), reordering a tab moves its daemon window (`move-window`, so the order survives reattach), **Clear Scrollback** clears the pane you see (the daemon has no command to drop its own history, so a reattach brings that history back), and **Move Tab to Another Window** is blocked for mux tabs — the tab is a mirror with no transport of its own, so moving it would strand the mirror (detach first). An attached tab shows a link glyph between its icon and title (hover names the session), decided per tab, so mux tabs are distinguishable from local ones at a glance; it appears and disappears on the frame after attach or detach.

A par-term window holds one par-mux session at a time. Opening a second mux profile in a window that is already attached (or still attaching) explains itself with a toast naming the attached (or attaching) session; open it in a new par-term window instead. On a current daemon, sessions are grouped into **workspaces** (daemon › workspace › session › window › pane), and the session picker manages that layer — see [Setup](#setup). To keep groups of sessions apart at the daemon level, run separate daemons (`par-mux <name>` gives each its own socket).

A par-term launched **from inside a par-mux pane** refuses to attach to the session that owns that pane (it would render the session inside itself — a display feedback loop); the refusal surfaces as a toast. Attaching to a *different* daemon from inside a pane is allowed when that daemon is already running; starting one there follows the core's nesting rule (`PAR_MUX_ALLOW_NESTED=1` overrides, same as for the daemon itself).

## Requirements

- **The `mux` feature** — on by default in every par-term build since the core library's 0.50 release.
- The **par-mux daemon binary** (`par-mux`), looked up next to the par-term executable first, then on `PATH`. Release packages bundle it (inside the macOS `.app`, and in the `par-term-bundle-*` archives on Linux and Windows); for a from-source run, `scripts/build-par-mux.sh target/dev-release/par-mux` stages it (see `CLAUDE.md`, "par-mux daemon for local runs"). The attach surfaces a visible error when it is missing or stale.
- Agents reporting into the roster is optional and needs the installers under [Agent roster](#agent-roster).

## Setup

No setup is needed to attach: the **session picker** (`toggle_session_picker`, `Cmd + Ctrl + S` on macOS, `Ctrl + Alt + S` elsewhere) lists every running par-mux session and attaches, switches, creates, renames, ends, or detaches without touching a profile. The command palette lists the same sessions as **Attach par-mux Session: <name>** rows, plus **New par-mux Session** and **Detach from par-mux Session**. From the command line, `par-term --attach <session>` attaches a window at launch (creating the session when it does not exist), and the `mux_auto_attach: <session>` config key does the same on every launch (Settings → Sessions → par-mux). With windows restored on launch, it attaches the focused window unless that window is already reattaching its own session, in which case it takes the first window that is not; when every restored window is reattaching, nothing more is attached.

The **agent-state integrations** (session hooks for claude/codex/grok/muse/droid/copilot/cursor, extensions for pi/omp) are owned by the par-mux binary too: `par-term install-mux-hooks` / `uninstall-mux-hooks` / `install-mux-extensions` / `uninstall-mux-extensions`, the Settings > Sessions status rows, and the startup self-heal all invoke the shipped par-mux (`--install-agent-hooks`, `--uninstall-agent-hooks`, `--agent-hooks-status`, `--heal-agent-hooks`, `--install-agent-extensions`, `--uninstall-agent-extensions`), and the hook script assets now live under par-mux's config directory instead of par-term's.

The **par-mux Agent Skill** integration (welcome dialog) installs the skill by running `par-mux --install-skill`: the skill is embedded in the shipped par-mux binary itself, so what lands in `~/.claude/skills/par-mux/` always documents the CLI you actually have — par-term no longer ships its own copy.

The picker is workspace-aware on a current daemon: a **Workspaces** subsection per daemon lists each workspace with its session count, marks the active one, and offers **Switch** (this window follows the daemon's resumed session), **Rename**, and **End** (the workspace dies with its sessions), plus a per-daemon **New** prompt that creates a workspace with its first session. On the same current daemons, each workspace row carries an **exit** chooser (`remove` / `hold` / `shell`): what the daemon does when one of the workspace's panes' processes exits, and a **restore** chooser (`start-command` / `agent-resume` / `none`): how the daemon rebuilds the workspace's panes after a restart, both with the effective value shown and the current choice disabled. Workspaces backed by a repo show a git badge (` main`, ` feature ↑2 ↓3`; zero renders as silence) fed by the daemon's client-snapshot git rows — an older daemon, a non-repo, or a detached HEAD draws no badge. Session rows carry their owning workspace, and an older daemon that has no workspace commands simply shows session rows only.

A **Layouts** subsection per daemon (a daemon predating named layouts shows none) saves and restores the daemon's whole pane tree: type a name into the **Save layout** prompt to capture the live tree (`save-layout`), and each saved layout row offers **Load** (asks **Confirm Replace**, because loading kills the daemon's live panes that the layout does not cover) and **Delete**. The command palette's **Open the session picker's saved par-mux layout manager** row lands here. Names accept letters, digits, dots, dashes, and underscores.

Sessions are grouped by daemon: par-term starts one daemon per session it creates, named after it. A session held by a differently named daemon (created by `par-mux` itself, say) still attaches through that daemon; the picker marks it with its daemon's name because such a session is not reattached on the next launch.

par-mux attach can also be a **profile** property. In Settings → Profiles → Profiles → the profile editor's **Session** sub-tab, the **par-mux Auto-Attach** section (separate from the tmux section) has one field, **Session Name** (empty = disabled):

| Setting | Config key | Meaning |
|---|---|---|
| Session Name | `mux_session_name` | Session to create-or-attach when this profile opens |

`mux_session_name` is independent of the profile's `tmux_session_name`, so one profile can carry both a tmux and a par-mux session without them interfering.

In `config.yaml`:

```yaml
profiles:
  - name: Dev
    mux_session_name: dev
```

Window arrangements also persist `mux_session_name`, so restoring an arrangement reattaches the session rather than opening a plain tab.

## Shell completions

The `par-mux` CLI prints a completion script for its shells (`par-mux completion <shell>` — bash, zsh, fish, powershell, elvish). `make completions-install` writes the bash, zsh, and fish scripts into the per-user completion directories, and prints exactly the one-liners below when no completion-capable `par-mux` is on `PATH`:

```bash
par-mux completion bash > "${BASH_COMPLETION_USER_DIR:-$HOME/.local/share/bash-completion}/completions/par-mux"
par-mux completion zsh  > "$HOME/.zfunc/_par-mux"
par-mux completion fish > "$HOME/.config/fish/completions/par-mux.fish"
```

On zsh, make sure `~/.zfunc` is in your `fpath` (`fpath=(~/.zfunc $fpath)` before `compinit` in `~/.zshrc`), then restart the shell for the new script to load.

## Attaching

Opening a profile with `mux_session_name` set attaches:

1. **Stale-daemon check** — attach first queries the daemon's build; a daemon that predates the client is reported up front, because a version mismatch is the cheapest explanation for everything downstream misbehaving.
2. **Create-or-attach** — a missing session is created; an existing session is joined.
3. **Tabs for existing windows** — the daemon's existing windows each get a par-term tab.
4. **Seed** — each pane is seeded with the pane's current screen (a clear plus a replay), so you see the live state rather than a blank pane or stale bytes. The replay carries the pane's scrollback too, so the scrollbar and mouse wheel reach history written while you were detached, up to your `scrollback_lines` limit (the newest lines are kept when the daemon holds more).
5. **Roster fill** — the initial agent roster is read with `list-agents`.

## Working in a mux pane

While attached, the pane is daemon-driven:

- Input goes to the daemon's **focused** pane; splits, divider drags, and pane closes are routed **daemon-side** so the layout stays negotiated with the session, not just local.
- With `confirm_close_running_jobs` on, closing a pane asks the daemon what is running in it, and closing a tab asks about every pane in the tab (on a connection of its own, so a slow command already in flight does not delay the answer); either close asks first when it finds a job. If the daemon does not answer within a second, the close asks anyway, saying the check could not be made, instead of closing unchecked.
- **Right-clicking a pane shows who is watching it.** The pane context menu leads with the pane's viewer count (`1 viewer`, `3 viewers`), read from the daemon's pane-info presence tail (core 0.72+). A daemon without the tail — or one that misses a quarter-second budget — opens the menu without the row, and a local pane never shows one. The pane's cumulative CPU time rides the same tail into the debug log (`DEBUG_LEVEL=2+`, see [LOGGING.md](../LOGGING.md)).
- Paste is routed daemon-side, mouse reports reach mouse-aware TUIs (htop, vim with mouse support), and resizes push to the daemon.
- The scrollbar draws in a reserved strip, so pane content never renders under it.
- **Exited panes are held, not closed.** When a pane's process exits, the daemon keeps the pane with its frozen screen, and par-term shows a **Process exited (code N)** banner over it (no code for a signal death). Press **Enter** in the pane, click **Restart** on the banner, or pick **Restart Pane Process (par-mux)** in the command palette to run it again in place (`respawn-pane`; on a pane whose process is still running, the palette row restarts it with `-k`). Other keys are ignored while the pane is held. Close a held pane like any other, with one difference: closing the last pane of a tab normally hides the tab and keeps its daemon window running, but when every pane in that tab is held the close ends the daemon window instead (`kill-window`), so no window of dead panes is left behind. If that window is the session's only one, the close opens the last-tab dialog (**Detach** / **End session** / **Cancel**) rather than ending the session. A session whose panes have all exited keeps its windows, so it is saved and restored like a live one, and its panes come back as fresh shells. A daemon older than the held-pane surface still closes the pane on exit. A daemon running with pane auto-remove (`remain-on-exit = false`) never holds panes: an exited pane is removed outright, no respawn affordance appears, and the removal cascades (a tab's last pane closes the tab, a session's last pane can end the session) while the rest of the session view lives on.
- **Promote Pane to Tab** moves the focused pane into its own daemon window (`break-pane`), and **Demote Tab to Pane** joins a single-pane mux tab's pane into another mux tab (`join-pane`), so both keep the pane's process and daemon link. Demote is refused, and greyed out in the tab menu with the reason on hover, for a mux tab with several panes, and between a mux tab and a local tab.
- Moves made elsewhere (the `par-mux` CLI, another client) are mirrored the same way: a window that appears gets its tab and panes, and a pane that moves between windows follows into the right tab with its screen.

## Inline graphics and file drops

**Graphics replay.** Inline images a program placed in a pane before you attached are drawn again after the attach. Every pane seed (the attach seed, and the re-seed a pane gets when it arrives in a new window or moves between windows mid-session) asks the daemon for `refresh-client -t %N -G`. The reply's screen part seeds the pane as before; the placements after its last `%graphics-begin` marker (`split_graphics_seed` in `par-term-mux`) are re-encoded on the background worker as OSC 1337 inline images (PNG), each wrapped in save-cursor / cursor-position / restore-cursor so the seeded cursor stays where the screen replay left it. The finished bytes wait in a per-pane map (`mux_graphics_osc`) and are fed through the pane's own emulator right after its screen seed, so a replayed image goes through the same parser as a live one. Placements are replayed oldest first, keeping the daemon's paint order, and a placement whose pixel data does not match its declared size is skipped. A daemon older than core 0.69 rejects `-G`; par-term then re-seeds the pane without graphics.

**Dropping a file on a mux pane uploads it.** A local path means nothing on the daemon's host, so a file dropped on a daemon pane is sent through the daemon's upload verbs instead of having its path pasted: the background worker runs `upload-begin`, streams the file with `upload-chunk`, and finishes with `upload-commit`, which writes the file on the daemon side and pastes its materialized path into the pane. The daemon's own limits are enforced before anything is sent: chunks of 64 KiB, at most 100 MiB per file, and file names of at most 200 bytes. A success shows a toast (**Uploaded** *local path* **→** *daemon path*); a refusal or failure aborts the staged upload and is reported as a par-mux error (a persistent toast, and red on the session chip) naming the step that failed. Drops on a tmux gateway tab or a local tab keep pasting the path. A daemon older than core 0.68 has no upload verbs, so a drop on its pane reports the refused `upload-begin` instead of pasting the path.

## Pane environment

A mux pane gets the same shell environment a local tab does. On attach, par-term hands the daemon the environment it builds for local tabs, and the daemon applies it on top of its own environment for every pane spawned in that session:

- `TERM_PROGRAM=iTerm.app`, `TERM_PROGRAM_VERSION`, `LC_TERMINAL=iTerm2`, `LC_TERMINAL_VERSION`, and `__PAR_TERM=1` — these replace the daemon's `TERM_PROGRAM=kitty` default, since par-term is the renderer.
- A UTF-8 locale (`LANG` falls back to `en_US.UTF-8` when none is inherited).
- par-term's augmented `PATH` (the extra tool directories added for Finder/Dock launches).
- Everything in your `shell_env` config.
- `ITERM_SESSION_ID`, unique per pane: par-term restamps it before every split it requests.

When it is sent and refreshed:

- **Creating a session** sends the environment with `new-session -e`, so the session's first pane already has it.
- **Every attach and reattach** resends it with `set-environment`. Panes created afterwards see the current values, so a par-term update or a `shell_env` change reaches new panes after a reattach. Panes already running keep the environment they started with (tmux semantics) — restart the shell in a pane to pick up a change.
- A variable you **remove** from `shell_env` stays in the session environment: reattach only sets values, it never unsets them. Kill and recreate the session to drop one.
- `ITERM_SESSION_ID` is only fresh for panes par-term asks for. A pane spawned by something else — an agent running `par-mux` itself, or the daemon restoring panes after a restart — reuses the most recent value.

A daemon older than the session-environment protocol ignores all of this, and its panes get the daemon's own environment. Creating a session on such a daemon is silent (it drops `-e` without complaint). Reattaching logs a warning naming the refused variables (names only, never values). Restart the daemon to fix it (see [the stale-daemon check](#daemon-lifecycle-and-the-stale-daemon-check)). A `shell_env` value containing a newline cannot travel over the line-based protocol, so it is skipped with its own warning.

Values can carry secrets (tokens in `shell_env`). They travel over the owner-only daemon socket, persist in the daemon's owner-only (`0600`) env sidecar store beside the state file (env left the state JSON in daemon format v4), and are never logged.

## Detach and reattach

Detach closes the par-term side and leaves the session running in the daemon:

- **Command palette** — **Detach from par-mux Session** in the palette.
- **Action** — `detach` is a bindable action (`action: detach` in your keybindings config); the older id `mux-detach` still works.
- Windows arrangements that captured `mux_session_name` reattach on restore.

When the explicit Detach leaves the window with no tabs (every tab was a daemon window), the window would otherwise sit empty. With **Settings → Sessions → par-mux → Open a local tab when detaching the last tab** (`mux_detach_opens_local_tab`, default off) enabled, par-term opens a fresh local shell tab in that window instead. A daemon death keeps the current behavior — only the explicit Detach action triggers this.

Reattach by opening the profile (or restoring an arrangement) again: the stale-daemon check runs, existing windows become tabs, and every pane is reseeded. Sessions also survive a par-term crash for the same reason — the daemon kept them.

Reattach also replays the daemon's event ring (`events --since`, core 0.72+): every lifecycle broadcast the daemon made while no client was attached — a pane that exited, an agent that changed state, a window that moved — is parsed through the same path as live pushes and applied with them, so the reopened view lands current without polling. The replay position is scoped to the daemon it was learned from: a reattach to the same daemon applies only the missed interval; a first attach applies nothing (the ring is daemon-wide and may hold other sessions' events); a different daemon re-baselines from the reply's current head. A daemon older than the verb cannot answer the query, and the reattach proceeds on seeding and state re-registration alone.

## Daemon lifecycle and the stale-daemon check

The daemon (`par-mux`) outlives clients and can serve multiple clients at once. The build tooling stages it next to the app binary, so it does not have to be on `PATH`.

par-term queries the daemon's build when attaching. If the daemon predates the client (an old daemon left running from before an upgrade), attach **surfaces the stale daemon** instead of attaching into mysterious breakage — quit the old daemon and retry.

### When the daemon dies

If the daemon stops while a window is attached, its sessions die with it (panes are its children), and par-term reports the loss on the session chip while the attached tabs close. With **Settings → Sessions → par-mux → Reconnect when the daemon is lost** (`mux_auto_reconnect`) enabled, par-term instead relaunches the daemon, re-creates the session, and restores the window set — the same tabs, with their names, back in the window. The restored windows hold fresh shells: pane content cannot survive the daemon's death. A crash-looping daemon is capped at 3 reconnects per 60 s, after which par-term gives up and reports on the chip.

## Agent roster

While attached, par-term shows what agents are running in the session (and detects agents in local panes too, see the last bullet):

- **Agent Roster status-bar widget** (`status_bar: agent_roster`, enabled by default; the status bar itself is off until `status_bar_enabled: true`): a summary like `👥 2 blocked, 1 done, 1~ working`, self-hides when nothing is in scope (no attached session and no detected local agents), hover lists each agent with its provenance (reported by the agent itself vs detected), click opens the command palette.
- **Roster picker in the command palette**: runtime rows, question first, then blocked and done-unseen, each jumping to that agent's pane.
- **Badges on tabs and pane title bars**: a tab shows its most urgent agent (blue ? = question, amber circle = blocked, green check-circle = done and not yet seen, ⋯ working), and a pane's title bar leads with its own agent's badge.
- **Next agent needing attention** (`focus_next_attention_agent`, `Cmd + Opt + A` / `Ctrl + Alt + A`): jumps to the next agent asking a question, then the next blocked agent, then to agents that finished while you were elsewhere, across tabs and in tab order. Focusing a finished agent marks it seen, so the next press moves on. A superseded claim (see below) is skipped.
- **Done, unseen**: when an agent goes from `working` to `idle` in a pane you are not looking at, the roster shows it as `done` (widget), `done (unseen)` (hover), and `done ✓` (palette) until you focus that pane. Focusing the pane clears the mark; an agent that finishes in the pane you are watching is never marked.
- **Presence in the summary**: on a core 0.72+ daemon each roster row carries two presence tokens — `last_input_at`, the timestamp of the last keystroke or paste a client sent to the pane (the mark of a human driving it), and `stalled`, the daemon's derived hung signal for a `working` agent with no activity for five minutes. A stalled agent is its own group in the widget summary (`👥 1 stalled`) and its own state word in the hover, outranking a lingering done-unseen mark; a group containing a human-driven pane gains a keyboard glyph after its count, and the hover appends `· human input`. An older daemon's rows carry neither token and render exactly as before, and a state change away from `working` ends a stall — the daemon derives the flag for `working` agents only.
- **Superseded claims**: on a core 0.100.3+ daemon, when two panes run the same agent and one takes over a conversation the other still names, the daemon keeps the older pane's row and marks it `superseded=1` — the pane keeps its state and stays on the roster; only the conversation's ownership moved. par-term sets the pane apart from attention and keeps it reachable: the widget summary counts it in its own `superseded` group (`👥 1 superseded`) instead of under blocked, stalled or done; the pane and its tab carry no question, blocked or done-unseen badge, only the working marker while the agent still runs; the next-agent shortcut skips it; and the hover appends `· superseded` while the palette row reads `claude: blocked (superseded)`, keeps the state the pane reported, still jumps to that pane, and is listed after every row that still owes you a look. The marker rides `list-agents` rows only, so a state push between same-agent panes (or from a displaced pane) queues a background roster re-fetch instead of reattaching, at most one at a time; the re-fetch keeps your done-unseen marks. An older daemon's rows carry no marker and render as before.
- **Feed the roster honestly**: install the par-mux session hooks for Claude Code, Codex, Grok, Muse, Droid, Copilot, or Cursor (`par-term install-mux-hooks`), or agent-state extensions for pi/omp (`par-term install-mux-extensions`) — see [INTEGRATIONS.md](INTEGRATIONS.md#par-mux-agent-extensions) for details. A pane you launched an agent in by hand needs no hooks: **Adopt as Agent...** in the pane context menu (or **Session** menu) opens a kind picker and sends the daemon `adopt-pane -t %N <kind>` (core 0.66+), which labels the pane and joins it to the roster at once; a kind without scrape patterns is refused.
- **Agents in local panes are detected, not reported**: panes the daemon does not map — tabs in an unattached window, a plain profile's tab beside an attached one — join the roster through process detection. At most every 3 s, off the UI thread, par-term reads each such pane shell's children (the same process-table inspection the close confirmation uses) and matches exact executable names (`claude`, `codex`, `grok`, `pi`, `omp`, and the rest of the adoptable kinds). Detection sees a running binary and nothing else, so a local row is always `working` and detected-sourced — never `blocked`, `question`, or `done` — and the surfaces say so in plain words (palette row: `detected working (local pane; no hook states)`; widget hover: `local panes: detected working only (hook states need a par-mux pane)`). A local row never shadows the daemon's row for the same pane, survives detach and roster resets, and leaves the roster when the pane closes or the daemon claims it.

States are shown as the daemon reports them (`working`, `blocked`, `question`, `idle`); `done` is derived by the daemon (core 0.62+) for an idle report on a pane you are not viewing, and demotes to `idle` when you view the pane. Roster data is push-fed: `%agent-telemetry-changed` (core 0.64+) re-fetches the roster immediately when a pane's host-attributed project changes. The roster is passive: a state change updates the widget and palette, but par-term sends no desktop notification, toast, or bell for an agent that blocks or finishes. An agent that wants a desktop notification must emit one itself (OSC 9/777/99, see [NOTIFICATIONS.md](NOTIFICATIONS.md)).

Daemon rows are scoped to the attached session; detected local rows show wherever their pane is still live and unclaimed, so the widget and the picker also work in an unattached window. An entry disappears as soon as its pane closes, or when the agent itself exits — the hooks and extensions send `pane.release_agent` on claude `SessionEnd` and pi/omp shutdown (the codex and grok hooks have no release, so those entries stay until the pane closes), so a quit agent leaves the roster at once instead of showing "working" until the pane dies. The widget and picker never count a closed pane or offer a row they cannot focus.

## Socket location contract

The daemon's socket lives at a stable, per-user path that does not depend on the par-mux or par-term version, so a par-term upgrade never re-homes a live daemon:

| Platform | Default path | Notes |
|---|---|---|
| Linux | `$XDG_RUNTIME_DIR/par-mux-<name>.sock`, else `$TMPDIR/par-mux-<uid>/par-mux-<name>.sock` | The per-UID directory (tmux's `/tmp/tmux-<uid>` defense) keeps the socket out of the shared temp dir. |
| macOS | `$TMPDIR/par-mux-<uid>/par-mux-<name>.sock` | `$XDG_RUNTIME_DIR` is usually unset on macOS, so the per-UID temp dir is the norm. |
| Windows | `%TEMP%\par-mux-<name>.sock` | The file is the marker the named pipe name is derived from; the transport itself is a named pipe. |

An explicit `--socket <path>` always wins. For par-term's own attach (`--attach`/`mux_auto_attach`), an exported `PAR_MUX_SOCKET` pointing at a live daemon wins over the session-name directory scan — no second daemon is spawned while it names a live one, a missing session is created on it, and a dead socket surfaces a toast instead of silently spawning. Inside a par-mux pane (`PAR_MUX_ENV=1`) the inherited socket names the hosting pane, not an operator choice, so the name scan applies there. An upgrade never strands a live daemon: `connect_or_spawn` probes the pre-0.52 legacy path (`$TMPDIR/par-mux-<name>.sock`, Unix only) before spawning a replacement, and only follows a socket file it owns — a planted regular file or symlink is never probed. When the daemon and client build stamps disagree, par-term attaches anyway and toasts `par-mux --restart` (all platforms, bundles inside the .app / `par-term-bundle-*` archives), which stops the daemon, saves its state, starts a fresh one, and restores the tree. On macOS, a launchd-managed default-instance daemon restarts through its `com.paulrobello.par-mux` job (kickstart), so the fresh daemon stays launchd-managed and keeps its TCC and Local Network grants.

## Troubleshooting

| Symptom | Fix |
|---|---|
| Attach reports a stale daemon | Run `par-mux --restart` (works on all platforms; `pkill -f par-mux` is macOS/Linux only). Your session tree is restored. |
| Attach fails with a visible error | Check the daemon binary next to the par-term executable and on `PATH`; for a from-source build see `CLAUDE.md`, "par-mux daemon for local runs". |
| Roster is empty | Install the hook/extension installers (see [Agent roster](#agent-roster)); roster entries only exist for agents reporting through par-mux. |
| Pane looks frozen | The daemon owns the pane; unfocused panes redraw as data arrives. If a pane stops updating, reattach to force a reseed. |
