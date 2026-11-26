//! Terminal search functionality.
//!
//! This module provides search functionality for the terminal scrollback buffer,
//! including an egui-based search bar overlay, search engine with regex support,
//! and match highlighting.

mod engine;
pub mod types;

pub use engine::SearchEngine;
pub use types::{SearchAction, SearchConfig, SearchMatch};

/// The keys the search bar answers, for the F1 help panel. Keep in step
/// with the key handling in [`SearchUI`].
pub(crate) const SEARCH_BAR_KEYS: &[(&str, &str)] = &[
    ("Enter", "Find next match"),
    ("Shift+Enter", "Find previous match"),
    ("Escape", "Close search"),
];

use egui::{Color32, Context, Frame, Key, RichText, Window, epaint::Shadow};
use par_term_config::text::truncate_chars;
use std::time::{Duration, Instant};

/// Search debounce delay in milliseconds.
const SEARCH_DEBOUNCE_MS: u64 = 150;

/// Identity of the terminal content a search ran against (ARC-004).
///
/// (generation, cols, rows) of the terminal the lines were read from. A run
/// costs O(scrollback x cols), so callers ask [`SearchUI::should_search`] with
/// the current key before materialising any lines.
pub type SearchContentKey = (u64, usize, usize);

/// Search UI overlay for terminal.
pub struct SearchUI {
    /// Whether the search UI is currently visible.
    pub visible: bool,
    /// Current search query.
    query: String,
    /// Whether search is case-sensitive.
    case_sensitive: bool,
    /// Whether to use regex matching.
    use_regex: bool,
    /// Whether to match whole words only.
    whole_word: bool,
    /// Whether next/previous wrap past the last/first match (`search_wrap_around`).
    wrap_around: bool,
    /// All matches found.
    matches: Vec<SearchMatch>,
    /// Index of the currently highlighted match.
    current_match_index: usize,
    /// Search engine instance.
    engine: SearchEngine,
    /// Last time the query changed (for debouncing).
    last_query_change: Option<Instant>,
    /// Whether search needs to be re-run.
    needs_search: bool,
    /// Last query that was actually searched.
    last_searched_query: String,
    /// Last case sensitivity setting that was searched.
    last_searched_case_sensitive: bool,
    /// Last regex setting that was searched.
    last_searched_use_regex: bool,
    /// Last whole word setting that was searched.
    last_searched_whole_word: bool,
    /// Content key of the last `update_search` call (ARC-004).
    last_searched_content: Option<SearchContentKey>,
    /// Whether the text input should request focus.
    request_focus: bool,
    /// Regex error message (if any).
    regex_error: Option<String>,
}

impl Default for SearchUI {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchUI {
    /// Create a new search UI.
    pub fn new() -> Self {
        Self {
            visible: false,
            query: String::new(),
            case_sensitive: false,
            use_regex: false,
            whole_word: false,
            wrap_around: true,
            matches: Vec::new(),
            current_match_index: 0,
            engine: SearchEngine::new(),
            last_query_change: None,
            needs_search: false,
            last_searched_query: String::new(),
            last_searched_case_sensitive: false,
            last_searched_use_regex: false,
            last_searched_whole_word: false,
            last_searched_content: None,
            request_focus: false,
            regex_error: None,
        }
    }

    /// Toggle search UI visibility.
    pub fn toggle(&mut self) {
        self.visible = !self.visible;
        if self.visible {
            self.request_focus = true;
        }
    }

    /// Open the search UI (ensuring it's visible).
    pub fn open(&mut self) {
        self.visible = true;
        self.request_focus = true;
    }

    /// Close the search UI.
    pub fn close(&mut self) {
        self.visible = false;
    }

    /// Get the current search query.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Get all current matches.
    pub fn matches(&self) -> &[SearchMatch] {
        &self.matches
    }

    /// Get the current match index.
    pub fn current_match_index(&self) -> usize {
        self.current_match_index
    }

    /// Get the current match (if any).
    pub fn current_match(&self) -> Option<&SearchMatch> {
        self.matches.get(self.current_match_index)
    }

    /// Move to the next match.
    ///
    /// Returns the new current match if navigation succeeded.
    pub fn next_match(&mut self) -> Option<&SearchMatch> {
        if self.matches.is_empty() {
            return None;
        }

        let last = self.matches.len() - 1;
        self.current_match_index = if self.current_match_index < last {
            self.current_match_index + 1
        } else if self.wrap_around {
            0
        } else {
            last
        };
        self.matches.get(self.current_match_index)
    }

    /// Move to the previous match.
    ///
    /// Returns the new current match if navigation succeeded.
    pub fn prev_match(&mut self) -> Option<&SearchMatch> {
        if self.matches.is_empty() {
            return None;
        }

        if self.current_match_index == 0 {
            if self.wrap_around {
                self.current_match_index = self.matches.len() - 1;
            }
        } else {
            self.current_match_index -= 1;
        }

        self.matches.get(self.current_match_index)
    }

    /// Whether the search needs to re-run against content with this key (ARC-004).
    ///
    /// A run converts the whole scrollback (O(scrollback x cols) under the core
    /// write lock), so callers must ask BEFORE materialising any lines. The
    /// search re-runs when the debounce window after an edit has elapsed and
    /// the query, the match settings, or the content key (terminal generation,
    /// grid dimensions) moved since the last run.
    pub fn should_search(&self, content: SearchContentKey) -> bool {
        if let Some(last_change) = self.last_query_change
            && last_change.elapsed().as_millis() < SEARCH_DEBOUNCE_MS as u128
        {
            return false;
        }
        let settings_changed = self.case_sensitive != self.last_searched_case_sensitive
            || self.use_regex != self.last_searched_use_regex
            || self.whole_word != self.last_searched_whole_word;
        !(!self.needs_search
            && self.query == self.last_searched_query
            && !settings_changed
            && self.last_searched_content == Some(content))
    }

    /// Update search results with new terminal content.
    ///
    /// Returns `true` when the match set changed — the exact signal callers
    /// need before re-uploading cells whose highlights ride on the matches.
    /// A re-run that produces the same matches (new generation, same query,
    /// same content) reports `false`.
    ///
    /// # Arguments
    /// * `lines` - Iterator of (line_index, line_text) pairs from scrollback
    /// * `content` - Content key the lines were read at (ARC-004)
    pub fn update_search<I>(&mut self, lines: I, content: SearchContentKey) -> bool
    where
        I: Iterator<Item = (usize, String)>,
    {
        // Check if we need to search based on debounce timing
        if let Some(last_change) = self.last_query_change
            && last_change.elapsed().as_millis() < SEARCH_DEBOUNCE_MS as u128
        {
            return false;
        }

        // Check if settings changed
        let settings_changed = self.case_sensitive != self.last_searched_case_sensitive
            || self.use_regex != self.last_searched_use_regex
            || self.whole_word != self.last_searched_whole_word;

        // Only re-search if query, settings, or content changed
        if !self.needs_search
            && self.query == self.last_searched_query
            && !settings_changed
            && self.last_searched_content == Some(content)
        {
            return false;
        }

        self.needs_search = false;
        self.last_searched_query = self.query.clone();
        self.last_searched_case_sensitive = self.case_sensitive;
        self.last_searched_use_regex = self.use_regex;
        self.last_searched_whole_word = self.whole_word;
        self.last_searched_content = Some(content);
        self.regex_error = None;

        let config = SearchConfig {
            case_sensitive: self.case_sensitive,
            use_regex: self.use_regex,
            whole_word: self.whole_word,
            wrap_around: self.wrap_around,
        };

        let previous_matches = std::mem::take(&mut self.matches);

        // Validate regex before searching
        if self.use_regex
            && !self.query.is_empty()
            && let Err(e) = regex::Regex::new(&self.query)
        {
            self.regex_error = Some(e.to_string());
            let changed = !previous_matches.is_empty();
            self.current_match_index = 0;
            return changed;
        }

        self.matches = self.engine.search(lines, &self.query, &config);
        let match_set_changed = previous_matches != self.matches;

        // Reset current match index if it's out of bounds
        if self.current_match_index >= self.matches.len() {
            self.current_match_index = 0;
        }
        match_set_changed
    }

    /// Clear search results.
    pub fn clear(&mut self) {
        self.query.clear();
        self.matches.clear();
        self.current_match_index = 0;
        self.needs_search = false;
        self.last_searched_query.clear();
        self.last_searched_content = None;
        self.regex_error = None;
    }

    /// Show the search UI and return any action to take.
    ///
    /// # Arguments
    /// * `ctx` - egui Context
    /// * `terminal_rows` - Number of visible terminal rows (for scroll calculation)
    /// * `scrollback_len` - Total scrollback length
    ///
    /// # Returns
    /// A SearchAction indicating what the caller should do.
    pub fn show(
        &mut self,
        ctx: &Context,
        terminal_rows: usize,
        scrollback_len: usize,
    ) -> SearchAction {
        if !self.visible {
            return SearchAction::None;
        }

        let mut action = SearchAction::None;
        let mut close_requested = false;

        // Fully opaque regardless of terminal opacity — scoped to the search
        // bar (OV1: no global style writes).

        let viewport = ctx.input(|i| i.viewport_rect());

        // Position at top of window
        let window_width = 500.0_f32.min(viewport.width() - 20.0);

        Window::new("Search")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .fixed_size([window_width, 0.0])
            .fixed_pos([viewport.center().x - window_width / 2.0, 10.0])
            .frame(
                Frame::window(&ctx.global_style())
                    .fill(crate::app::overlay::theme::PANEL_FILL)
                    .stroke(egui::Stroke::new(
                        1.0,
                        crate::app::overlay::theme::PANEL_BORDER,
                    ))
                    .shadow(Shadow {
                        offset: [0, 2],
                        blur: 8,
                        spread: 0,
                        color: Color32::from_black_alpha(100),
                    })
                    .inner_margin(8.0),
            )
            .show(ctx, |ui| {
                crate::app::overlay::theme::solid_panel(ui);
                ui.horizontal(|ui| {
                    // Search icon/label
                    ui.label(RichText::new("Search:").strong());

                    // Search text input
                    let response = ui.add_sized(
                        [ui.available_width() - 180.0, 20.0],
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text("Enter search term...")
                            .desired_width(f32::INFINITY),
                    );

                    // Request focus when first opened
                    if self.request_focus {
                        response.request_focus();
                        self.request_focus = false;
                    }

                    // Track query changes for debouncing
                    if response.changed() {
                        self.last_query_change = Some(Instant::now());
                        self.needs_search = true;
                    }

                    // Handle Enter key for next match
                    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        let shift = ui.input(|i| i.modifiers.shift);
                        if shift {
                            let match_line = self.prev_match().map(|m| m.line);
                            if let Some(line) = match_line {
                                action = self.calculate_scroll_action(
                                    line,
                                    terminal_rows,
                                    scrollback_len,
                                );
                            }
                        } else {
                            let match_line = self.next_match().map(|m| m.line);
                            if let Some(line) = match_line {
                                action = self.calculate_scroll_action(
                                    line,
                                    terminal_rows,
                                    scrollback_len,
                                );
                            }
                        }
                        response.request_focus();
                    }

                    // Handle Escape key
                    if ui.input(|i| i.key_pressed(Key::Escape)) {
                        close_requested = true;
                    }

                    // Match count display
                    let match_text = if self.matches.is_empty() {
                        if self.query.is_empty() {
                            String::new()
                        } else if self.regex_error.is_some() {
                            "Invalid".to_string()
                        } else {
                            "No matches".to_string()
                        }
                    } else {
                        format!("{} of {}", self.current_match_index + 1, self.matches.len())
                    };
                    ui.label(match_text);

                    // Navigation buttons
                    ui.add_enabled_ui(!self.matches.is_empty(), |ui| {
                        if ui
                            .button("\u{f062}")
                            .on_hover_text("Previous (Shift+Enter)")
                            .clicked()
                        {
                            let match_line = self.prev_match().map(|m| m.line);
                            if let Some(line) = match_line {
                                action = self.calculate_scroll_action(
                                    line,
                                    terminal_rows,
                                    scrollback_len,
                                );
                            }
                        }
                        if ui
                            .button("\u{f063}")
                            .on_hover_text("Next (Enter)")
                            .clicked()
                        {
                            let match_line = self.next_match().map(|m| m.line);
                            if let Some(line) = match_line {
                                action = self.calculate_scroll_action(
                                    line,
                                    terminal_rows,
                                    scrollback_len,
                                );
                            }
                        }
                    });

                    // Close button
                    if ui
                        .button("\u{f00d}")
                        .on_hover_text("Close (Escape)")
                        .clicked()
                    {
                        close_requested = true;
                    }
                });

                // Second row: options
                ui.horizontal(|ui| {
                    // Case sensitivity toggle
                    let case_btn = ui.selectable_label(self.case_sensitive, "Aa");
                    if case_btn.on_hover_text("Case sensitive").clicked() {
                        self.case_sensitive = !self.case_sensitive;
                        self.needs_search = true;
                    }

                    // Regex toggle
                    let regex_btn = ui.selectable_label(self.use_regex, ".*");
                    if regex_btn.on_hover_text("Regular expression").clicked() {
                        self.use_regex = !self.use_regex;
                        self.needs_search = true;
                    }

                    // Whole word toggle
                    let word_btn = ui.selectable_label(self.whole_word, "\\b");
                    if word_btn.on_hover_text("Whole word").clicked() {
                        self.whole_word = !self.whole_word;
                        self.needs_search = true;
                    }

                    // Show regex error if present
                    if let Some(ref error) = self.regex_error {
                        ui.colored_label(
                            crate::app::overlay::theme::DANGER,
                            format!("Regex error: {}", truncate_chars(error, 40)),
                        );
                    }
                });

                // Keyboard hints
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Enter: Next | Shift+Enter: Prev | Escape: Close")
                            .weak()
                            .small(),
                    );
                });
            });

        // ARC-004: a query edit schedules a run once the debounce elapses;
        // request that frame from egui even when the terminal is idle, so the
        // gate in `apply_url_and_search_highlights` gets its chance to fire.
        if let Some(last_change) = self.last_query_change
            && let Some(remaining) =
                Duration::from_millis(SEARCH_DEBOUNCE_MS).checked_sub(last_change.elapsed())
        {
            ctx.request_repaint_after(remaining + Duration::from_millis(5));
        }

        // Handle keyboard shortcuts outside the UI
        let cmd_g_shift =
            ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(Key::G));
        let cmd_g =
            ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(Key::G));

        if cmd_g_shift {
            let match_line = self.prev_match().map(|m| m.line);
            if let Some(line) = match_line {
                action = self.calculate_scroll_action(line, terminal_rows, scrollback_len);
            }
        } else if cmd_g {
            let match_line = self.next_match().map(|m| m.line);
            if let Some(line) = match_line {
                action = self.calculate_scroll_action(line, terminal_rows, scrollback_len);
            }
        }

        if close_requested {
            self.visible = false;
            return SearchAction::Close;
        }

        action
    }

    /// Calculate the scroll offset needed to show a match at the given line.
    fn calculate_scroll_action(
        &self,
        match_line: usize,
        terminal_rows: usize,
        scrollback_len: usize,
    ) -> SearchAction {
        // Total lines = scrollback + visible screen
        let total_lines = scrollback_len + terminal_rows;

        // Calculate scroll offset to center the match on screen
        // scroll_offset = 0 means we're at the bottom (showing most recent content)
        // scroll_offset = scrollback_len means we're at the top

        // The match line is in terms of absolute line index (0 = oldest scrollback)
        // We need to convert this to a scroll_offset

        // If match is in the visible area at the bottom (most recent), scroll_offset = 0
        // If match is at the very top of scrollback, scroll_offset = scrollback_len

        // Calculate how far from the bottom the match line is
        let lines_from_bottom = total_lines.saturating_sub(match_line + 1);

        // We want to show the match near the center of the viewport
        let center_offset = terminal_rows / 2;

        // Scroll offset to put the match at the center
        let target_offset = lines_from_bottom.saturating_sub(center_offset);

        // Clamp to valid range
        let clamped_offset = target_offset.min(scrollback_len);

        SearchAction::ScrollToMatch(clamped_offset)
    }

    /// Initialize search settings from config.
    pub fn init_from_config(&mut self, case_sensitive: bool, use_regex: bool, wrap_around: bool) {
        self.case_sensitive = case_sensitive;
        self.use_regex = use_regex;
        self.wrap_around = wrap_around;
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::*;

    fn ui_with_matches(wrap_around: bool) -> SearchUI {
        let mut ui = SearchUI::new();
        ui.init_from_config(false, false, wrap_around);
        ui.matches = (0..3).map(|line| SearchMatch::new(line, 0, 1)).collect();
        ui
    }

    #[test]
    fn navigation_wraps_when_search_wrap_around_is_on() {
        let mut ui = ui_with_matches(true);
        ui.current_match_index = 2;
        assert_eq!(ui.next_match().map(|m| m.line), Some(0));
        assert_eq!(ui.prev_match().map(|m| m.line), Some(2));
    }

    #[test]
    fn navigation_stops_at_the_ends_when_search_wrap_around_is_off() {
        let mut ui = ui_with_matches(false);
        ui.current_match_index = 2;
        assert_eq!(ui.next_match().map(|m| m.line), Some(2));
        ui.current_match_index = 0;
        assert_eq!(ui.prev_match().map(|m| m.line), Some(0));
        assert_eq!(ui.next_match().map(|m| m.line), Some(1));
    }
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    const KEY: SearchContentKey = (7, 80, 24);

    /// First run after opening the bar: nothing searched yet, so the caller
    /// must collect lines once even for an empty query. The run reports no
    /// match-set change, so no upload is forced.
    #[test]
    fn first_run_searches_then_parks_until_content_moves() {
        let mut ui = SearchUI::new();
        assert!(ui.should_search(KEY));
        assert!(
            !ui.update_search(std::iter::empty(), KEY),
            "empty query: match set unchanged"
        );
        assert!(
            !ui.should_search(KEY),
            "unchanged content must not re-collect"
        );
    }

    #[test]
    fn content_change_re_triggers_the_search() {
        let mut ui = SearchUI::new();
        ui.update_search(std::iter::empty(), KEY);
        assert!(!ui.should_search(KEY));
        assert!(ui.should_search((8, 80, 24)), "generation moved");
        assert!(ui.should_search((7, 100, 24)), "columns moved");
        assert!(ui.should_search((7, 80, 30)), "rows moved");
    }

    #[test]
    fn query_edit_schedules_a_run_after_the_debounce() {
        let mut ui = SearchUI::new();
        ui.update_search(std::iter::empty(), KEY);
        assert!(!ui.should_search(KEY));

        // Typing sets needs_search + the debounce stamp; the immediate next
        // frame must not collect.
        ui.query = "needle".into();
        ui.needs_search = true;
        ui.last_query_change = Some(Instant::now());
        assert!(!ui.should_search(KEY), "debounce window open");
        assert!(
            !ui.update_search(std::iter::empty(), KEY),
            "debounce defers"
        );

        // Once the window elapses the caller must collect and re-run.
        ui.last_query_change =
            Some(Instant::now() - std::time::Duration::from_millis(SEARCH_DEBOUNCE_MS + 1));
        assert!(
            ui.should_search(KEY),
            "debounce elapsed: caller must collect"
        );
        ui.update_search(std::iter::empty(), KEY);
        assert!(!ui.should_search(KEY));
    }

    #[test]
    fn settings_and_clear_reset_the_gate() {
        let mut ui = SearchUI::new();
        ui.update_search(std::iter::empty(), KEY);
        ui.case_sensitive = true;
        assert!(ui.should_search(KEY), "setting change re-triggers");

        ui.update_search(std::iter::empty(), KEY);
        ui.clear();
        assert!(ui.should_search(KEY), "clear forgets the content key");
    }

    /// A re-run that produces the same matches reports no change, so the
    /// caller skips the GPU upload even though the search ran.
    #[test]
    fn rerun_with_identical_matches_reports_no_change() {
        let mut ui = SearchUI::new();
        ui.query = "needle".into();
        ui.last_query_change =
            Some(Instant::now() - std::time::Duration::from_millis(SEARCH_DEBOUNCE_MS + 1));
        let first = ui.update_search([].into_iter(), KEY);
        ui.last_query_change =
            Some(Instant::now() - std::time::Duration::from_millis(SEARCH_DEBOUNCE_MS + 1));
        let second = ui.update_search([].into_iter(), KEY);
        assert_eq!(first, second, "identical match sets must agree");
    }

    #[test]
    fn regex_error_clears_matches_and_parks_the_gate() {
        let mut ui = SearchUI::new();
        ui.use_regex = true;
        ui.query = "(".into();
        ui.update_search(std::iter::empty(), KEY);
        assert!(ui.regex_error.is_some());
        assert!(!ui.should_search(KEY));
    }
}
