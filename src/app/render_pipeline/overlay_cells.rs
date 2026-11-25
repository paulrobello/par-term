//! Final text overlay helpers for pane-rendered cells.
//!
//! These run after terminal cell generation so transient overlays
//! (URL hover/underline, search highlights) are applied as the final text layer.

use crate::config::Cell;
use crate::url_detection::{DetectedItemType, DetectedUrl};

use std::sync::Arc;

use super::pane_render::PaneRenderData;
use crate::pane::render_cache::{PaneOverlayCache, PaneOverlayParams};

pub(super) fn decorate_pane(
    pane: &mut PaneRenderData,
    tab: &mut crate::tab::Tab,
    search: &crate::search::SearchUI,
    config: &crate::config::Config,
) {
    let matches = search.matches();
    let mouse = tab.active_mouse();
    let semantic = &config.semantic_history;
    let [r, g, b] = semantic.link_highlight_color;
    let params = PaneOverlayParams {
        grid: pane.grid_size,
        scroll_offset: pane.scroll_offset,
        scrollback_len: pane.scrollback_len,
        current_match: search.current_match_index(),
        search_color: config.search.search_highlight_color,
        current_search_color: config.search.search_current_highlight_color,
        url_scroll_offset: mouse.url_detect_scroll_offset,
        hovered_bounds: mouse.hovered_url_bounds,
        url_color: [r, g, b, 255],
        url_do_color: semantic.link_highlight_color_enabled,
        url_do_underline: semantic.link_highlight_underline,
    };
    let focused = tab
        .pane_manager
        .as_mut()
        .and_then(|pm| pm.focused_pane_mut());
    let Some(focused) = focused else {
        return;
    };
    let urls = &focused.mouse.detected_urls;
    decorate_cells(
        &mut focused.cache.pane_overlay,
        &mut pane.cells,
        matches,
        urls,
        params,
    );
}

fn decorate_cells(
    cache: &mut PaneOverlayCache,
    source: &mut Arc<Vec<Cell>>,
    matches: &[crate::search::SearchMatch],
    urls: &[DetectedUrl],
    params: PaneOverlayParams,
) {
    if matches.is_empty() && (urls.is_empty() || !(params.url_do_color || params.url_do_underline))
    {
        if cache.params.is_some() {
            *cache = Default::default();
        }
        return;
    }

    if cache.source.as_ptr() != Arc::as_ptr(source)
        || cache.params != Some(params)
        || cache.search != matches
        || cache.urls != urls
    {
        let mut cells = source.as_ref().clone();
        use crate::app::window_state::search_highlight::{
            SearchHighlightParams, apply_search_highlights_to_cells,
        };
        apply_search_highlights_to_cells(SearchHighlightParams {
            cells: &mut cells,
            cols: params.grid.0,
            scroll_offset: params.scroll_offset,
            scrollback_len: params.scrollback_len,
            visible_lines: params.grid.1,
            matches,
            current_match_idx: params.current_match,
            highlight_color: params.search_color,
            current_highlight_color: params.current_search_color,
        });
        apply_url_overlays_to_cells(UrlOverlayParams {
            cells: &mut cells,
            cols: params.grid.0,
            detected_urls: urls,
            url_scroll_offset: params.url_scroll_offset,
            hovered_bounds: params.hovered_bounds,
            url_color: params.url_color,
            do_color: params.url_do_color,
            do_underline: params.url_do_underline,
        });
        cache.source = Arc::downgrade(source);
        cache.decorated = Arc::new(cells);
        cache.params = Some(params);
        cache.search.clear();
        cache.search.extend_from_slice(matches);
        cache.urls.clear();
        cache.urls.extend_from_slice(urls);
    }
    *source = Arc::clone(&cache.decorated);
}

/// Parameters for [`apply_url_overlays_to_cells`].
pub(super) struct UrlOverlayParams<'a> {
    /// Mutable cell grid for the current pane/frame.
    pub(super) cells: &'a mut [Cell],
    /// Number of columns in the pane grid.
    pub(super) cols: usize,
    /// URLs detected in the viewport snapshot.
    pub(super) detected_urls: &'a [DetectedUrl],
    /// Scroll offset used when `detected_urls` were computed.
    pub(super) url_scroll_offset: usize,
    /// Optional hovered URL bounds: `(absolute_row, start_col, end_col)`.
    pub(super) hovered_bounds: Option<(usize, usize, usize)>,
    /// Foreground color to apply to the hovered URL when enabled.
    pub(super) url_color: [u8; 4],
    /// Whether to color the hovered URL foreground.
    pub(super) do_color: bool,
    /// Whether to underline detected URL cells.
    pub(super) do_underline: bool,
}

/// Apply URL underline/hover styling to the final pane cell buffer.
pub(super) fn apply_url_overlays_to_cells(params: UrlOverlayParams<'_>) {
    let UrlOverlayParams {
        cells,
        cols,
        detected_urls,
        url_scroll_offset,
        hovered_bounds,
        url_color,
        do_color,
        do_underline,
    } = params;

    if detected_urls.is_empty() || cols == 0 {
        return;
    }

    for url in detected_urls {
        if url.row < url_scroll_offset {
            continue;
        }
        let viewport_row = url.row - url_scroll_offset;
        let is_hovered = hovered_bounds == Some((url.row, url.start_col, url.end_col));
        for col in url.start_col..url.end_col {
            if col >= cols {
                break;
            }
            let cell_idx = viewport_row * cols + col;
            if cell_idx < cells.len() {
                if do_color && is_hovered && matches!(url.item_type, DetectedItemType::Url) {
                    cells[cell_idx].fg_color = url_color;
                }
                if do_underline {
                    cells[cell_idx].underline = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{UrlOverlayParams, apply_url_overlays_to_cells};
    use crate::config::Grapheme;
    use crate::url_detection::{DetectedItemType, DetectedUrl};

    fn detected_url(row: usize, start_col: usize, end_col: usize) -> DetectedUrl {
        DetectedUrl {
            url: "https://example.com".to_string(),
            start_col,
            end_col,
            row,
            hyperlink_id: None,
            item_type: DetectedItemType::Url,
        }
    }

    fn detected_path(row: usize, start_col: usize, end_col: usize) -> DetectedUrl {
        DetectedUrl {
            url: "~/Repos/par-term".to_string(),
            start_col,
            end_col,
            row,
            hyperlink_id: None,
            item_type: DetectedItemType::FilePath {
                line: None,
                column: None,
            },
        }
    }

    #[test]
    fn stable_overlay_reuses_cells_and_changed_hover_does_not_mutate_handed_out_cells() {
        use super::{Arc, PaneOverlayCache, PaneOverlayParams, decorate_cells};
        let source = Arc::new(vec![crate::config::Cell::default(); 3]);
        let urls = [detected_url(0, 0, 2)];
        let mut cache = PaneOverlayCache::default();
        let mut params = PaneOverlayParams {
            grid: (3, 1),
            scroll_offset: 0,
            scrollback_len: 0,
            current_match: 0,
            search_color: [0; 4],
            current_search_color: [0; 4],
            url_scroll_offset: 0,
            hovered_bounds: Some((0, 0, 2)),
            url_color: [1, 2, 3, 255],
            url_do_color: true,
            url_do_underline: true,
        };
        let mut first = Arc::clone(&source);
        decorate_cells(&mut cache, &mut first, &[], &urls, params);
        let mut second = Arc::clone(&source);
        decorate_cells(&mut cache, &mut second, &[], &urls, params);
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first[0].fg_color, params.url_color);
        assert!(!source[0].underline);

        params.hovered_bounds = None;
        let mut third = Arc::clone(&source);
        decorate_cells(&mut cache, &mut third, &[], &urls, params);
        assert!(!Arc::ptr_eq(&first, &third));
        assert_eq!(third[0].fg_color, source[0].fg_color);
        assert_eq!(first[0].fg_color, params.url_color);
        assert!(third[0].underline);
    }

    #[test]
    fn url_overlay_applies_to_final_cells_after_substitution() {
        let mut cells = vec![crate::config::Cell::default(); 10];
        for (idx, ch) in "rendered".chars().enumerate() {
            cells[idx].grapheme = Grapheme::from(ch);
        }

        apply_url_overlays_to_cells(UrlOverlayParams {
            cells: &mut cells,
            cols: 10,
            detected_urls: &[detected_url(5, 2, 6)],
            url_scroll_offset: 5,
            hovered_bounds: Some((5, 2, 6)),
            url_color: [1, 2, 3, 255],
            do_color: true,
            do_underline: true,
        });

        for (idx, cell) in cells.iter().enumerate().take(6).skip(2) {
            assert!(cell.underline, "cell {idx} should be underlined");
            assert_eq!(cell.fg_color, [1, 2, 3, 255]);
        }
        assert_eq!(cells[0].grapheme, "r");
    }

    #[test]
    fn url_overlay_uses_detection_scroll_offset() {
        let mut cells = vec![crate::config::Cell::default(); 20];

        apply_url_overlays_to_cells(UrlOverlayParams {
            cells: &mut cells,
            cols: 10,
            detected_urls: &[detected_url(7, 1, 3)],
            url_scroll_offset: 6,
            hovered_bounds: None,
            url_color: [1, 2, 3, 255],
            do_color: false,
            do_underline: true,
        });

        assert!(cells[11].underline);
        assert!(cells[12].underline);
        assert!(!cells[1].underline);
    }

    #[test]
    fn file_path_hover_does_not_overwrite_existing_prompt_color() {
        let mut cells = vec![crate::config::Cell::default(); 10];
        cells[2].fg_color = [9, 8, 7, 255];

        apply_url_overlays_to_cells(UrlOverlayParams {
            cells: &mut cells,
            cols: 10,
            detected_urls: &[detected_path(5, 2, 5)],
            url_scroll_offset: 5,
            hovered_bounds: Some((5, 2, 5)),
            url_color: [1, 2, 3, 255],
            do_color: true,
            do_underline: true,
        });

        assert!(cells[2].underline);
        assert_eq!(cells[2].fg_color, [9, 8, 7, 255]);
    }
}
