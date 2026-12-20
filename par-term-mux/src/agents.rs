//! The agent roster wire tier (A2b task 1): the `list-agents` query and
//! the `%agent-state-changed` push payload.
//!
//! The daemon owns agent state (the Phase 5 ruling: hook-fed or
//! scrape-labelled, never inferred); these types are what a client READS,
//! not a collector. Wire shapes:
//!
//! - `list-agents` replies one line per pane a hook has CLAIMED or a rule
//!   has MATCHED: `%N <agent> <state> <source>` (fixed positions; source
//!   `hook` or `scrape`), then zero or more whitespace-free trailing
//!   tokens — `key=value` per the ARC-060 grammar (`reason=<standard
//!   base64>`, `telemetry=`, `host_telemetry=`, …) or free reason words
//!   from a pre-ARC-060 daemon. Panes without either are absent outright
//!   — `unknown` means no report ever happened, never "idle".
//! - `%agent-state-changed` pushes `{pane} {agent} {state} source={s}`
//!   with an optional `msg=<standard base64>` blocked reason; core's parser
//!   extracts the fields (the pane id keeps its `%` sigil, the state may
//!   be multi-word, `source` and `msg` are empty when their tokens are absent).
//!
//! Malformed shapes are skipped and logged, never guessed into entries:
//! a wrong roster entry would render a false state with a claim's
//! confidence.

use crate::client::MuxSessionClient;
use par_term_tmux::TmuxPaneId;
use std::io;

/// Who asserted an agent state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSource {
    /// The agent claimed the state about itself (a hook report).
    Hook,
    /// A pattern guessed the state from pane content (a scrape match).
    Scrape,
}

impl AgentSource {
    /// Parse the wire token. Anything else is `None` so the caller skips
    /// the line rather than defaulting — defaulting would relabel a guess
    /// as a claim (or vice versa).
    fn parse(token: &str) -> Option<Self> {
        match token {
            "hook" => Some(Self::Hook),
            "scrape" => Some(Self::Scrape),
            _ => None,
        }
    }
}

/// One pane's rostered agent state — a `list-agents` row and a
/// `%agent-state-changed` payload in one shape, so the app-side cache
/// upserts from either without conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentEntry {
    /// The pane the agent runs in (the `%N` id, parsed).
    pub pane: TmuxPaneId,
    /// The agent label (`claude`, `kimi`, …) as the daemon recorded it.
    pub agent: String,
    /// The reported state (`working` / `blocked` / `idle`), verbatim —
    /// par-term renders what it is told and infers nothing.
    pub state: String,
    /// Provenance: a hook CLAIM or a scrape GUESS. Surfaces render them
    /// differently; a guess never shows with a claim's confidence.
    pub source: AgentSource,
    /// Why a blocked agent is waiting. `list-agents` rows carry it as
    /// `reason=<standard base64>` (the ARC-060 grammar; decoded here) or,
    /// from a pre-ARC-060 daemon, as free trailing words. Pushes carry it
    /// as `msg=<standard base64>`. Missing or malformed push messages
    /// produce `None`.
    pub reason: Option<String>,
    /// The last CLIENT-sent keystroke/paste to the pane (epoch-ms, core
    /// 0.72) — stamped on a different clock than the agent's own hook
    /// reports, so a supervisor can tell a human is driving. `None` when
    /// the row lacks the token (pre-0.72 daemon, or no client ever wrote
    /// the pane).
    pub last_input_at: Option<u64>,
    /// The daemon's derived hung signal (core 0.72): `stalled=1` when a
    /// `working` agent shows no activity for five minutes. `None` when the
    /// row carries no token.
    pub stalled: Option<bool>,
    /// The pane's claim was displaced (core 0.100.3): another pane of the
    /// same agent holds the conversation this claim still names. The pane
    /// stays rostered with its state; only the ownership moved. Rides a
    /// `list-agents` row as `superseded=1` — the daemon emits the token
    /// only when displaced. `None` when the row carries no token (a
    /// pre-0.100.3 daemon, or any row that is not displaced), and always
    /// `None` on a push, whose grammar carries no marker.
    pub superseded: Option<bool>,
}

impl AgentEntry {
    /// Parse a `list-agents` row: `%N <agent> <state> <source>` with
    /// fixed positions (the state is a single validated token on the
    /// wire), then zero or more trailing tokens: `key=value` tokens
    /// (`reason=<standard base64>`, `telemetry=`, `host_telemetry=`,
    /// `last_input_at=<epoch-ms>`, `stalled=1`, …) per the ARC-060
    /// grammar, or — from a pre-ARC-060 daemon — free reason words. Fixed
    /// positions mean no trailing token can be mistaken for a column;
    /// unknown `key=value` tokens are tolerated and ignored; `reason=`,
    /// `last_input_at=`, `stalled=`, and `superseded=` are consumed. Tokens
    /// from a daemon that lacks them are simply absent, and their fields
    /// stay `None` — an old daemon's rows parse exactly as before.
    pub fn parse_list_line(line: &str) -> Option<Self> {
        use base64::Engine as _;
        use base64::engine::general_purpose::STANDARD;

        let mut parts = line.split_whitespace();
        let pane = parse_pane_id(parts.next()?)?;
        let agent = parts.next()?.to_string();
        let state = parts.next()?.to_string();
        let source = AgentSource::parse(parts.next()?)?;
        let mut reason = None;
        let mut last_input_at = None;
        let mut stalled = None;
        let mut superseded = None;
        let mut words: Vec<&str> = Vec::new();
        for token in parts {
            if let Some(encoded) = token.strip_prefix("reason=") {
                reason = match STANDARD.decode(encoded) {
                    Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
                    Err(e) => {
                        log::warn!("[MUX] undecodable reason token {token:?}: {e}");
                        None
                    }
                };
            } else if let Some(value) = token.strip_prefix("last_input_at=") {
                last_input_at = match value.parse() {
                    Ok(ms) => Some(ms),
                    Err(e) => {
                        log::warn!("[MUX] unparseable last_input_at token {token:?}: {e}");
                        None
                    }
                };
            } else if let Some(value) = token.strip_prefix("stalled=") {
                // The daemon derives only `stalled=1`; `0` and unknown
                // values degrade to their truth rather than dropping the row.
                stalled = Some(value == "1");
            } else if let Some(value) = token.strip_prefix("superseded=") {
                // Same shape as `stalled`: the daemon emits only
                // `superseded=1`, and `0` or an unknown value reads as
                // explicitly not displaced rather than dropping the row.
                superseded = Some(value == "1");
            } else if !token.contains('=') {
                words.push(token);
            }
        }
        if reason.is_none() && !words.is_empty() {
            reason = Some(words.join(" "));
        }
        Some(Self {
            pane,
            agent,
            state,
            source,
            reason,
            last_input_at,
            stalled,
            superseded,
        })
    }

    /// Build the entry a `%agent-state-changed` push carries, from the
    /// fields core's parser already extracted. Returns `None` for shapes
    /// that cannot be trusted as-is: an unparsable pane id, or a
    /// missing/unknown source — an unattributed state must not be
    /// relabelled `hook` by the reader.
    pub fn from_push(
        pane_id: &str,
        agent: &str,
        state: &str,
        source: &str,
        msg: &str,
    ) -> Option<Self> {
        use base64::Engine as _;
        use base64::engine::general_purpose::STANDARD;

        let reason = if msg.is_empty() {
            None
        } else {
            STANDARD
                .decode(msg)
                .ok()
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        };
        Some(Self {
            pane: parse_pane_id(pane_id)?,
            agent: agent.to_string(),
            state: state.to_string(),
            source: AgentSource::parse(source)?,
            reason,
            // The push grammar carries no presence tokens and no claim
            // marker: a displaced claim's flips ride `list-agents` rows.
            last_input_at: None,
            stalled: None,
            superseded: None,
        })
    }
}

impl MuxSessionClient {
    /// The roster: one [`AgentEntry`] per line of the `list-agents`
    /// reply. Malformed lines are skipped with a warn — one bad row must
    /// not blank the roster when every other row is still true — and an
    /// empty reply is a valid empty roster, not an error.
    pub fn list_agents(&mut self) -> io::Result<Vec<AgentEntry>> {
        let lines = self.send("list-agents")?;
        Ok(lines
            .iter()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| match AgentEntry::parse_list_line(line) {
                Some(entry) => Some(entry),
                None => {
                    log::warn!("[MUX] skipping malformed list-agents line: {line:?}");
                    None
                }
            })
            .collect())
    }
}

/// The agent kinds a daemon accepts for `adopt-pane`: the ids of the
/// daemon's bundled scrape pattern sets (the daemon refuses any kind whose
/// set is missing — `adopt-pane` labels a pane visible only through the
/// scrape tier's rules). pi and omp are deliberately absent: they report
/// state through hooks, carry no scrape patterns, and the daemon refuses
/// their adoption.
pub const ADOPTABLE_KINDS: &[&str] = &[
    "claude", "codex", "grok", "muse", "droid", "copilot", "cursor", "kimi", "qwen", "qodercli",
    "devin", "gemini", "amp",
];

/// The state an adopt reply carries: the third token of the single reply
/// line (`%N <kind> <state> <source>`), `None` for `unknown` — legal until
/// a rule matches, when the roster row appears with the daemon's tick,
/// never guessed. `ok` is `send_checked`'s reply-ok flag: a `false` here
/// is a refusal (no scrape patterns for the kind, exited pane, a pane
/// that already hosts an agent) and the body is the refusal text.
pub fn adopt_reply_state(ok: bool, body: &[String]) -> Result<Option<String>, String> {
    match ok {
        true => Ok(body
            .first()
            .and_then(|line| line.split_whitespace().nth(2))
            .filter(|state| *state != "unknown")
            .map(str::to_string)),
        false => Err(body.join("\n")),
    }
}

/// `%N` → `N` (pane ids carry their sigil on the wire).
fn parse_pane_id(token: &str) -> Option<TmuxPaneId> {
    token.strip_prefix('%')?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    /// The list tracks the daemon's bundled scrape sets: every kind we
    /// offer must have a set in the pinned core's bundled engine (the
    /// engine the daemon compiles at this pin), so the picker can never
    /// offer a kind the daemon refuses.
    #[test]
    fn adoptable_kinds_are_the_daemons_bundled_sets() {
        let engine = par_term_emu_core_rust::mux::scrape::ScrapeEngine::bundled();
        for kind in ADOPTABLE_KINDS {
            assert!(
                engine.set_for(kind).is_some(),
                "kind {kind:?} has no bundled scrape set — the daemon will refuse it"
            );
        }
    }

    #[test]
    fn adopt_state_parses_from_the_reply_line() {
        // The classified shape the daemon replies when a rule matched.
        assert_eq!(
            adopt_reply_state(true, &["%0 claude idle scrape".to_string()]),
            Ok(Some("idle".to_string()))
        );
        // `unknown none` is the legal not-yet-classified reply.
        assert_eq!(
            adopt_reply_state(true, &["%0 claude unknown none".to_string()]),
            Ok(None)
        );
        // A refusal: ok=false, the body is the daemon's error text.
        assert_eq!(
            adopt_reply_state(
                false,
                &["adopt-pane: no scrape patterns for \"zeta\"".to_string()]
            ),
            Err("adopt-pane: no scrape patterns for \"zeta\"".to_string())
        );
    }

    #[test]
    fn parses_list_lines_with_source() {
        let entry = AgentEntry::parse_list_line("%3 kimi working hook").unwrap();
        assert_eq!(
            (
                entry.pane,
                entry.agent.as_str(),
                entry.state.as_str(),
                entry.source
            ),
            (3, "kimi", "working", AgentSource::Hook)
        );
        assert_eq!(entry.reason, None, "no reason token on this row");
    }

    #[test]
    fn question_roster_row_and_push_keep_state_and_reason() {
        let entry =
            AgentEntry::parse_list_line("%7 claude question hook reason=QXBwcm92ZT8=").unwrap();
        assert_eq!(entry.state, "question");
        assert_eq!(entry.reason.as_deref(), Some("Approve?"));
        assert_eq!(
            AgentEntry::from_push("%7", "claude", "question", "hook", "QXBwcm92ZT8="),
            Some(entry)
        );
    }

    #[test]
    fn trailing_reason_words_survive_the_list_parse() {
        // Pre-ARC-060 daemon shape: free-text reason words after the
        // source. Positions are fixed, so they cannot collide with a
        // column the way the old last-token source parse did.
        let entry =
            AgentEntry::parse_list_line("%4 claude blocked scrape waiting for input").unwrap();
        assert_eq!(entry.state, "blocked");
        assert_eq!(entry.source, AgentSource::Scrape);
        assert_eq!(entry.reason.as_deref(), Some("waiting for input"));
    }

    #[test]
    fn reason_token_decodes_base64() {
        // ARC-060 grammar: `reason=<standard base64>`, one
        // whitespace-free token — a reason containing `telemetry=` or
        // ending in `hook` still cannot collide with a column.
        let reason = "waiting on telemetry=x hook";
        let encoded = base64::engine::general_purpose::STANDARD.encode(reason.as_bytes());
        let entry =
            AgentEntry::parse_list_line(&format!("%5 pi blocked hook reason={encoded}")).unwrap();
        assert_eq!(entry.state, "blocked");
        assert_eq!(entry.source, AgentSource::Hook);
        assert_eq!(entry.reason.as_deref(), Some(reason));
    }

    #[test]
    fn telemetry_tokens_do_not_drop_the_row() {
        let entry = AgentEntry::parse_list_line(
            "%6 claude working hook telemetry=eyJhIjoxfQ== host_telemetry=aG9zdA==",
        )
        .unwrap();
        assert_eq!(entry.state, "working");
        assert_eq!(entry.source, AgentSource::Hook);
        assert_eq!(entry.reason, None);
    }

    /// Core 0.72 presence tokens parse into their fields and leave the
    /// row intact; the other 0.72 tokens (`last_activity_at=`,
    /// `last_report_at=`, `ws=`) ride the tolerate-unknown path.
    #[test]
    fn presence_tokens_parse_into_the_entry() {
        let entry = AgentEntry::parse_list_line(
            "%8 pi working hook last_activity_at=1730000000000 last_input_at=1730000001000 stalled=1",
        )
        .unwrap();
        assert_eq!(entry.last_input_at, Some(1_730_000_001_000));
        assert_eq!(entry.stalled, Some(true));
        assert_eq!(entry.reason, None);

        // Absent tokens leave the fields None — the stale-daemon shape.
        let bare = AgentEntry::parse_list_line("%8 pi working hook").unwrap();
        assert_eq!(bare.last_input_at, None);
        assert_eq!(bare.stalled, None);

        // `stalled=0` reads as explicitly not stalled.
        let not_stalled = AgentEntry::parse_list_line("%8 pi working hook stalled=0").unwrap();
        assert_eq!(not_stalled.stalled, Some(false));
    }

    /// A malformed timestamp degrades to None with a warn — the row stays,
    /// mirroring the undecodable-reason path.
    #[test]
    fn malformed_last_input_at_degrades_to_none() {
        let entry = AgentEntry::parse_list_line("%9 pi working hook last_input_at=nope").unwrap();
        assert_eq!(entry.last_input_at, None);
        assert_eq!(entry.state, "working");
    }

    /// Core 0.100.3's claim marker parses into its field the way `stalled`
    /// does: `superseded=1` is displaced, any other value is an explicit
    /// not-displaced, an absent token (pre-0.100.3 daemon) stays `None`,
    /// and a push — whose grammar carries no marker — is always `None`.
    #[test]
    fn superseded_token_parses_into_the_entry() {
        let displaced =
            AgentEntry::parse_list_line("%3 claude blocked hook superseded=1 reason=d2FpdGluZw==")
                .unwrap();
        assert_eq!(displaced.superseded, Some(true));
        assert_eq!(
            displaced.reason.as_deref(),
            Some("waiting"),
            "neighbouring tokens still parse"
        );

        let owner = AgentEntry::parse_list_line("%4 claude working hook superseded=0").unwrap();
        assert_eq!(owner.superseded, Some(false));

        let stale = AgentEntry::parse_list_line("%4 claude working hook").unwrap();
        assert_eq!(
            stale.superseded, None,
            "an old daemon's row carries no marker"
        );

        let pushed = AgentEntry::from_push("%3", "claude", "blocked", "hook", "").unwrap();
        assert_eq!(
            pushed.superseded, None,
            "the push grammar carries no marker"
        );
    }

    #[test]
    fn malformed_list_lines_are_rejected_not_guessed() {
        assert!(AgentEntry::parse_list_line("%3 kimi working").is_none()); // no source
        assert!(AgentEntry::parse_list_line("%3 kimi working daemon").is_none()); // unknown source
        assert!(AgentEntry::parse_list_line("3 kimi working hook").is_none()); // no sigil
        assert!(AgentEntry::parse_list_line("%x kimi working hook").is_none()); // bad id
    }

    #[test]
    fn from_push_decodes_msg_reason() {
        let entry = AgentEntry::from_push(
            "%3",
            "claude",
            "blocked",
            "hook",
            "d2FpdGluZyBvbiBvd25lcg==",
        )
        .unwrap();
        assert_eq!(entry.reason.as_deref(), Some("waiting on owner"));
    }

    #[test]
    fn from_push_missing_or_malformed_msg_has_no_reason() {
        for msg in ["", "not-base64!"] {
            let entry = AgentEntry::from_push("%3", "claude", "blocked", "hook", msg).unwrap();
            assert_eq!(entry.reason, None);
        }
    }

    #[test]
    fn push_entries_parse_and_reject_the_same_way() {
        let entry = AgentEntry::from_push("%0", "claude", "blocked", "hook", "").unwrap();
        assert_eq!((entry.pane, entry.state.as_str()), (0, "blocked"));
        // An empty source (no `source=` token on the wire) must not
        // silently become a hook claim.
        assert!(AgentEntry::from_push("%0", "claude", "blocked", "", "").is_none());
    }
}
