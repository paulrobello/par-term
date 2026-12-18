//! Tests for URL and file path detection utilities.

use super::*;

#[test]
fn test_detect_http_url() {
    let text = "Visit https://example.com for more info";
    let urls = detect_urls_in_line(text, 0);
    assert_eq!(urls.len(), 1);
    assert_eq!(urls[0].url, "https://example.com");
    assert_eq!(urls[0].start_col, 6);
    assert_eq!(urls[0].end_col, 25); // Exclusive end position
}

#[test]
fn test_detect_www_url() {
    let text = "Check out www.example.com";
    let urls = detect_urls_in_line(text, 0);
    assert_eq!(urls.len(), 1);
    assert_eq!(urls[0].url, "www.example.com");
}

#[test]
fn test_detect_multiple_urls() {
    let text = "See https://example.com and http://test.org";
    let urls = detect_urls_in_line(text, 0);
    assert_eq!(urls.len(), 2);
    assert_eq!(urls[0].url, "https://example.com");
    assert_eq!(urls[1].url, "http://test.org");
}

#[test]
fn test_find_url_at_position() {
    let text = "Visit https://example.com for more";
    let urls = detect_urls_in_line(text, 5);

    // Position within URL
    assert!(find_url_at_position(&urls, 10, 5).is_some());

    // Position outside URL
    assert!(find_url_at_position(&urls, 0, 5).is_none());
    assert!(find_url_at_position(&urls, 30, 5).is_none());

    // Wrong row
    assert!(find_url_at_position(&urls, 10, 6).is_none());
}

#[test]
fn test_no_urls() {
    let text = "This line has no URLs at all";
    let urls = detect_urls_in_line(text, 0);
    assert_eq!(urls.len(), 0);
}

#[test]
fn test_url_schemes() {
    let text = "ftp://files.com ssh://git.com file:///path git://repo.com";
    let urls = detect_urls_in_line(text, 0);
    assert_eq!(urls.len(), 4);
}

#[test]
fn test_detect_relative_file_path() {
    let text = "./src/lambda_check_sf_status/.gitignore";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1, "Should detect exactly one path");
    assert_eq!(paths[0].url, "./src/lambda_check_sf_status/.gitignore");
    assert_eq!(paths[0].start_col, 0);
    assert_eq!(paths[0].end_col, text.len());
}

#[test]
fn test_detect_nested_path_no_double_match() {
    // This test ensures we don't match /src/handler.py inside ./foo/src/handler.py
    let text = "./src/lambda_sap_po_to_zen/src/handler.py";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(
        paths.len(),
        1,
        "Should detect exactly one path, not multiple overlapping ones"
    );
    assert_eq!(paths[0].url, text);
    assert_eq!(paths[0].start_col, 0);
}

#[test]
fn test_detect_home_path() {
    let text = "~/Documents/file.txt";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "~/Documents/file.txt");
}

#[test]
fn test_detect_path_with_line_number() {
    let text = "./src/main.rs:42";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "./src/main.rs");
    if let DetectedItemType::FilePath { line, column } = &paths[0].item_type {
        assert_eq!(*line, Some(42));
        assert_eq!(*column, None);
    } else {
        panic!("Expected FilePath type");
    }
}

#[test]
fn test_detect_path_with_line_and_col() {
    let text = "./src/main.rs:42:10";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "./src/main.rs");
    if let DetectedItemType::FilePath { line, column } = &paths[0].item_type {
        assert_eq!(*line, Some(42));
        assert_eq!(*column, Some(10));
    } else {
        panic!("Expected FilePath type");
    }
}

#[test]
fn test_absolute_path_with_multiple_components() {
    let text = "/Users/probello/.claude";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(
        paths.len(),
        1,
        "Should match absolute path at start of string"
    );
    assert_eq!(paths[0].url, "/Users/probello/.claude");
    assert_eq!(paths[0].start_col, 0);
}

#[test]
fn test_absolute_path_after_whitespace() {
    let text = "ls /Users/probello/.claude";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(
        paths.len(),
        1,
        "Should match absolute path after whitespace"
    );
    assert_eq!(paths[0].url, "/Users/probello/.claude");
    assert_eq!(paths[0].start_col, 3);
}

#[test]
fn test_no_match_single_component_absolute_path() {
    // Single-component paths like /etc are too likely to be false positives
    let text = "/etc";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(
        paths.len(),
        0,
        "Should not match single-component absolute paths"
    );
}

#[test]
fn test_no_false_absolute_match_inside_relative() {
    // Absolute path branch should NOT match /bar/baz inside ./foo/bar/baz
    let text = "./foo/bar/baz";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(
        paths.len(),
        1,
        "Should only match the relative path, not internal absolute"
    );
    assert_eq!(paths[0].url, "./foo/bar/baz");
}

/// Verify that regex byte offsets can be correctly mapped to column indices
/// when multi-byte UTF-8 characters precede the matched text.
/// This is the mapping that url_hover.rs applies after detection.
#[test]
fn test_byte_offset_to_column_mapping_with_multibyte() {
    // Simulate a terminal line: "★ ~/docs" where ★ is a 3-byte UTF-8 char
    // Cell layout: [★][ ][~][/][d][o][c][s]
    // Columns:      0   1  2  3  4  5  6  7
    let graphemes = ["★", " ", "~", "/", "d", "o", "c", "s"];
    let cols = graphemes.len();

    // Build line and byte-to-col mapping (same logic as url_hover.rs)
    let mut line = String::new();
    let mut byte_to_col: Vec<usize> = Vec::new();
    for (col_idx, g) in graphemes.iter().enumerate() {
        for _ in 0..g.len() {
            byte_to_col.push(col_idx);
        }
        line.push_str(g);
    }
    byte_to_col.push(cols); // sentinel

    let map = |b: usize| -> usize { byte_to_col.get(b).copied().unwrap_or(cols) };

    // Detect file path in the concatenated string
    let paths = detect_file_paths_in_line(&line, 0);
    assert_eq!(paths.len(), 1, "Should detect ~/docs");

    // The regex returns byte offsets: "★" is 3 bytes, " " is 1 byte
    // so ~/docs starts at byte 4 (not column 2)
    assert_eq!(paths[0].start_col, 4, "Byte offset should be 4");

    // After mapping, column index should be 2
    let start_col = map(paths[0].start_col);
    let end_col = map(paths[0].end_col);
    assert_eq!(start_col, 2, "Column should be 2 (after ★ and space)");
    assert_eq!(end_col, cols, "End column should be 8 (end of line)");
}

/// Verify that file path detection stops at tmux pane separator characters (box-drawing).
/// The │ (U+2502) character is used by tmux to draw vertical pane dividers. Without
/// this guard, a file path in the left pane would be detected as extending through the
/// separator into the right pane, causing the link highlight color to bleed across panes.
#[test]
fn test_file_path_stops_at_tmux_box_drawing_separator() {
    // Simulate a terminal row spanning two tmux panes:
    // left pane: "• Bash(cat /Users/probello/.claude/projects/file"
    // separator:  "│"
    // right pane: "to) Compiling..."
    let text = "cat /Users/probello/.claude/projects/file│to) Compiling";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1, "Should detect exactly one path");
    assert_eq!(
        paths[0].url, "/Users/probello/.claude/projects/file",
        "Path should not include the box-drawing separator or right-pane content"
    );
    // end_col must be at the │ character, not past it
    let end_byte = paths[0].end_col;
    assert!(
        !text[..end_byte].contains('│'),
        "Detected path must end before the tmux separator"
    );
}

/// Verify home-relative paths also stop at box-drawing separators.
#[test]
fn test_home_path_stops_at_tmux_box_drawing_separator() {
    let text = "~/Documents/file.txt│right_pane_content";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "~/Documents/file.txt");
}

// --- trailing sentence punctuation stripping ---

#[test]
fn test_file_path_strips_trailing_period() {
    // Common case: file path at end of sentence
    let text = "the file is at ~/thefile.txt.";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "~/thefile.txt");
    assert_eq!(paths[0].end_col, text.len() - 1); // excludes the trailing '.'
}

#[test]
fn test_file_path_strips_trailing_period_absolute() {
    let text = "see /Users/probello/readme.md.";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "/Users/probello/readme.md");
}

#[test]
fn test_file_path_strips_trailing_ellipsis() {
    let text = "loading ~/Documents/file.txt...";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "~/Documents/file.txt");
}

#[test]
fn test_file_path_strips_trailing_exclamation() {
    let text = "check ~/important/file.rs!";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "~/important/file.rs");
}

#[test]
fn test_file_path_strips_trailing_question() {
    let text = "did you mean ~/config/settings.yaml?";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "~/config/settings.yaml");
}

#[test]
fn test_file_path_preserves_internal_dots() {
    // Internal dots should NOT be stripped
    let text = "~/src/file.tar.gz is the archive";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "~/src/file.tar.gz");
}

#[test]
fn test_file_path_preserves_dotfiles() {
    let text = "edit ~/.gitignore";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "~/.gitignore");
}

#[test]
fn test_file_path_with_line_number_and_trailing_period() {
    let text = "error at ./src/main.rs:42.";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].url, "./src/main.rs");
    if let DetectedItemType::FilePath { line, column } = &paths[0].item_type {
        assert_eq!(*line, Some(42));
        assert_eq!(*column, None);
    } else {
        panic!("Expected FilePath type");
    }
}

#[test]
fn test_url_strips_trailing_period() {
    let text = "Visit https://example.com.";
    let urls = detect_urls_in_line(text, 0);
    assert_eq!(urls.len(), 1);
    assert_eq!(urls[0].url, "https://example.com");
}

#[test]
fn test_url_preserves_internal_dots() {
    let text = "Visit https://www.example.com/page.html for info";
    let urls = detect_urls_in_line(text, 0);
    assert_eq!(urls.len(), 1);
    assert_eq!(urls[0].url, "https://www.example.com/page.html");
}

// --- ensure_url_scheme tests ---

#[test]
fn test_ensure_url_scheme_adds_https_when_no_scheme() {
    assert_eq!(
        ensure_url_scheme("www.example.com"),
        "https://www.example.com"
    );
    assert_eq!(
        ensure_url_scheme("example.com/path"),
        "https://example.com/path"
    );
}

#[test]
fn test_ensure_url_scheme_preserves_existing_scheme() {
    assert_eq!(
        ensure_url_scheme("https://example.com"),
        "https://example.com"
    );
    assert_eq!(
        ensure_url_scheme("http://example.com"),
        "http://example.com"
    );
    assert_eq!(
        ensure_url_scheme("ftp://files.example.com"),
        "ftp://files.example.com"
    );
    assert_eq!(
        ensure_url_scheme("file:///tmp/test.html"),
        "file:///tmp/test.html"
    );
}

// --- expand_link_handler tests ---

#[test]
fn test_expand_link_handler_replaces_url_placeholder() {
    let parts =
        expand_link_handler("firefox {url}", "https://example.com").expect("should succeed");
    assert_eq!(parts, vec!["firefox", "https://example.com"]);
}

#[test]
fn test_expand_link_handler_multi_word_command() {
    let parts = expand_link_handler("open -a Firefox {url}", "https://example.com")
        .expect("should succeed");
    assert_eq!(parts, vec!["open", "-a", "Firefox", "https://example.com"]);
}

#[test]
fn test_expand_link_handler_no_placeholder() {
    // If command has no {url}, it still works - the URL just doesn't appear
    let parts = expand_link_handler("my-browser", "https://example.com").expect("should succeed");
    assert_eq!(parts, vec!["my-browser"]);
}

#[test]
fn test_expand_link_handler_errors_on_empty_expansion() {
    // A command that is only whitespace after expansion should error
    let result = expand_link_handler("   ", "https://example.com");
    assert!(result.is_err());
    assert_eq!(
        result.unwrap_err(),
        "Link handler command is empty after expansion"
    );
}

#[test]
fn test_expand_link_handler_empty_command() {
    let result = expand_link_handler("", "https://example.com");
    assert!(result.is_err());
}

// --- H1 security: URL argument injection prevention ---

#[test]
fn test_expand_link_handler_url_with_spaces_stays_single_arg() {
    // A crafted URL with spaces must NOT inject additional arguments
    let parts = expand_link_handler(
        "firefox {url}",
        "https://evil.com --new-window javascript:alert(1)",
    )
    .expect("should succeed");
    // The URL (including its spaces) must remain a single argument
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0], "firefox");
    assert_eq!(
        parts[1],
        "https://evil.com --new-window javascript:alert(1)"
    );
}

#[test]
fn test_expand_link_handler_url_with_shell_metacharacters() {
    // Shell metacharacters in URLs must not cause issues
    let parts = expand_link_handler("open {url}", "https://example.com/search?q=foo&bar=baz|cat")
        .expect("should succeed");
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[1], "https://example.com/search?q=foo&bar=baz|cat");
}

#[test]
fn test_expand_link_handler_quoted_template_preserved() {
    // A template that uses shell quoting should be parsed correctly
    let parts = expand_link_handler("open -a 'Google Chrome' {url}", "https://example.com")
        .expect("should succeed");
    assert_eq!(
        parts,
        vec!["open", "-a", "Google Chrome", "https://example.com"]
    );
}

// --- H2 security: shell_escape tests ---

#[test]
fn test_shell_escape_basic_path() {
    assert_eq!(shell_escape("/tmp/file.txt"), "'/tmp/file.txt'");
}

#[test]
fn test_shell_escape_path_with_single_quotes() {
    assert_eq!(
        shell_escape("/tmp/it's a file.txt"),
        "'/tmp/it'\\''s a file.txt'"
    );
}

#[test]
fn test_shell_escape_path_with_backticks() {
    // Backticks inside single quotes are safe (not interpreted)
    assert_eq!(
        shell_escape("/tmp/`rm -rf /`/file.txt"),
        "'/tmp/`rm -rf /`/file.txt'"
    );
}

#[test]
fn test_shell_escape_path_with_dollar_expansion() {
    // $(cmd) inside single quotes is safe (not interpreted)
    assert_eq!(
        shell_escape("/tmp/$(whoami)/file.txt"),
        "'/tmp/$(whoami)/file.txt'"
    );
}

// --- Bare relative path detection (docs/foo.html) ---

#[test]
fn test_detect_bare_relative_path_with_extension() {
    let text = "see docs/guide.html for details";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1, "unexpected match count: {}", paths.len());
    assert_eq!(
        paths[0].url, "docs/guide.html",
        "unexpected url: {:?}",
        paths[0].url
    );
}

#[test]
fn test_detect_bare_relative_multi_component() {
    let text = "mockup: docs/art-direction/mockups/B-painted-diorama.html";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1, "unexpected match count: {}", paths.len());
    assert_eq!(
        paths[0].url, "docs/art-direction/mockups/B-painted-diorama.html",
        "unexpected url: {:?}",
        paths[0].url
    );
}

#[test]
fn test_no_match_bare_relative_without_extension() {
    let text = "the word/word pair and a/b stay plain";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 0, "unexpected matches: {:?}", paths);
}

#[test]
fn test_no_match_bare_relative_inside_url() {
    // A path-shaped tail inside a URL is owned by the URL arm; the file-path
    // regex must not re-match it as a bare relative path.
    let text = "see https://example.com/docs/spec.html";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 0, "unexpected matches: {:?}", paths);
}

#[test]
fn test_detect_bare_relative_with_line_number() {
    let text = "check src/lib/mod.rs:42 first";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1, "unexpected match count: {}", paths.len());
    assert_eq!(
        paths[0].url, "src/lib/mod.rs",
        "unexpected url: {:?}",
        paths[0].url
    );
    assert_eq!(
        paths[0].item_type,
        DetectedItemType::FilePath {
            line: Some(42),
            column: None
        },
        "unexpected item_type: {:?}",
        paths[0].item_type
    );
}

#[test]
fn test_detect_bare_relative_internal_dots() {
    let text = "dist/app.bundle.tar.gz uploaded";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1, "unexpected match count: {}", paths.len());
    assert_eq!(
        paths[0].url, "dist/app.bundle.tar.gz",
        "unexpected url: {:?}",
        paths[0].url
    );
}

#[test]
fn test_detect_bare_relative_stops_at_box_drawing() {
    // U+2502 (box drawing) terminates the match, and because it is not
    // whitespace the right-hand path cannot start a new bare-relative match.
    let text = "docs/left.html│docs/right.html";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1, "unexpected match count: {}", paths.len());
    assert_eq!(
        paths[0].url, "docs/left.html",
        "unexpected url: {:?}",
        paths[0].url
    );
}

#[test]
fn test_detect_bare_relative_strips_trailing_period() {
    let text = "open docs/notes.html.";
    let paths = detect_file_paths_in_line(text, 0);
    assert_eq!(paths.len(), 1, "unexpected match count: {}", paths.len());
    assert_eq!(
        paths[0].url, "docs/notes.html",
        "unexpected url: {:?}",
        paths[0].url
    );
}

// --- Bare relative path filtering (filter_bare_relative_paths) ---

/// Build a FilePath DetectedUrl with placeholder geometry; only `url` and
/// `item_type` matter to filter_bare_relative_paths.
fn make_file_path_item(url: &str) -> DetectedUrl {
    DetectedUrl {
        url: url.to_string(),
        start_col: 0,
        end_col: 5,
        row: 0,
        hyperlink_id: None,
        item_type: DetectedItemType::FilePath {
            line: None,
            column: None,
        },
    }
}

#[test]
fn test_filter_bare_relative_requires_existence() {
    let dir = tempfile::tempdir().expect("tempdir should create");
    std::fs::create_dir_all(dir.path().join("docs")).expect("create docs/ dir");
    std::fs::write(dir.path().join("docs/real.html"), b"test").expect("write docs/real.html");
    let cwd = dir.path().to_string_lossy().to_string();

    let paths = vec![
        make_file_path_item("docs/real.html"),
        make_file_path_item("docs/missing.html"),
        make_file_path_item("./missing.txt"),
    ];
    let kept = filter_bare_relative_paths(paths, Some(&cwd));
    assert_eq!(kept.len(), 2, "unexpected kept count: {}", kept.len());
    assert_eq!(
        kept[0].url, "docs/real.html",
        "unexpected first kept url: {:?}",
        kept[0].url
    );
    assert_eq!(
        kept[1].url, "./missing.txt",
        "unexpected second kept url: {:?}",
        kept[1].url
    );
}

#[test]
fn test_filter_bare_relative_drops_bare_without_cwd() {
    let paths = vec![
        make_file_path_item("docs/guess.html"),
        make_file_path_item("/tmp"),
    ];
    let kept = filter_bare_relative_paths(paths, None);
    assert_eq!(kept.len(), 1, "unexpected kept count: {}", kept.len());
    assert_eq!(
        kept[0].url, "/tmp",
        "unexpected kept url: {:?}",
        kept[0].url
    );
}

#[test]
fn test_filter_bare_relative_keeps_unambiguous_arms() {
    let dir = tempfile::tempdir().expect("tempdir should create");
    let cwd = dir.path().to_string_lossy().to_string();

    let paths = vec![
        make_file_path_item("./nope.txt"),
        make_file_path_item("../nope.txt"),
        make_file_path_item("~/nope.txt"),
        make_file_path_item("/no/such/dir/nope.txt"),
    ];
    let kept = filter_bare_relative_paths(paths, Some(&cwd));
    assert_eq!(kept.len(), 4, "unexpected kept count: {}", kept.len());
}

#[test]
fn test_bare_relative_click_chain_resolves() {
    let repo_root = env!("CARGO_MANIFEST_DIR");
    let text = "open docs/CONFIG_REFERENCE.md";

    let detected = detect_file_paths_in_line(text, 0);
    assert_eq!(
        detected.len(),
        1,
        "unexpected match count: {}",
        detected.len()
    );
    assert_eq!(
        detected[0].url, "docs/CONFIG_REFERENCE.md",
        "unexpected url: {:?}",
        detected[0].url
    );

    let kept = filter_bare_relative_paths(detected, Some(repo_root));
    assert_eq!(kept.len(), 1, "unexpected kept count: {}", kept.len());

    let resolved = render::resolve_clickable_path(&kept[0].url, Some(repo_root));
    assert!(
        std::path::Path::new(&resolved).is_absolute(),
        "resolved path should be absolute: {:?}",
        resolved
    );
    assert!(
        std::path::Path::new(&resolved).exists(),
        "resolved path should exist: {:?}",
        resolved
    );
}

#[test]
#[ignore = "spawns the OS file handler on a real file; run deliberately"]
fn test_open_bare_relative_path_system_default() {
    let repo_root = env!("CARGO_MANIFEST_DIR");
    open_file_in_editor(
        "docs/CONFIG_REFERENCE.md",
        None,
        None,
        crate::config::SemanticHistoryEditorMode::SystemDefault,
        "",
        Some(repo_root),
    )
    .expect("open with repo-root cwd should succeed");
}

// --- resolve_clickable_path ---

#[test]
fn test_resolve_bare_relative_uses_cwd() {
    let dir = tempfile::tempdir().expect("tempdir should create");
    std::fs::create_dir_all(dir.path().join("a")).expect("create a/ dir");
    std::fs::write(dir.path().join("a/b.txt"), b"test").expect("write a/b.txt");
    let cwd = dir.path().to_string_lossy().to_string();

    let resolved = render::resolve_clickable_path("a/b.txt", Some(&cwd));
    assert!(
        std::path::Path::new(&resolved).is_absolute(),
        "resolved path should be absolute: {:?}",
        resolved
    );
    assert!(
        std::path::Path::new(&resolved).exists(),
        "resolved path should exist: {:?}",
        resolved
    );
}

#[test]
fn test_resolve_bare_relative_without_cwd_unchanged() {
    let resolved = render::resolve_clickable_path("a/b.txt", None);
    assert_eq!(
        resolved, "a/b.txt",
        "unexpected resolved path: {:?}",
        resolved
    );
}

#[test]
fn test_resolve_dot_relative_still_resolves() {
    let dir = tempfile::tempdir().expect("tempdir should create");
    std::fs::create_dir_all(dir.path().join("a")).expect("create a/ dir");
    std::fs::write(dir.path().join("a/b.txt"), b"test").expect("write a/b.txt");
    let cwd = dir.path().to_string_lossy().to_string();

    let resolved = render::resolve_clickable_path("./a/b.txt", Some(&cwd));
    assert!(
        std::path::Path::new(&resolved).exists(),
        "resolved path should exist: {:?}",
        resolved
    );
}

#[test]
fn test_resolve_absolute_unchanged() {
    let dir = tempfile::tempdir().expect("tempdir should create");
    let cwd = dir.path().to_string_lossy().to_string();

    let resolved = render::resolve_clickable_path("/tmp", Some(&cwd));
    assert_eq!(resolved, "/tmp", "unexpected resolved path: {:?}", resolved);
}

/// An OSC 8 hyperlink whose label text is not URL-shaped must still be
/// cmd+clickable end-to-end: real TerminalManager, real core OSC 8 parse,
/// the production map builder, the production detector. (Paul's sighting:
/// "unable to cmd click a link in the terminal when its text differs from
/// the url".)
#[test]
fn osc8_labeled_link_is_detected_end_to_end() {
    use par_term_terminal::TerminalManager;

    let tm = TerminalManager::new(80, 24).expect("terminal manager");
    tm.process_mux_output(
        b"\x1b]8;;https://example.com/some/very/long/link\x1b\\Open the docs\x1b]8;;\x1b\\\r\n",
    );

    let cells = tm.get_cells_with_scrollback(0, None, false, None);
    assert_eq!(cells.len(), 80 * 24, "snapshot must cover the viewport");
    let all = tm
        .try_get_all_hyperlinks()
        .expect("no lock contention in this test");
    assert!(!all.is_empty(), "the core must report the OSC 8 link");

    let map = crate::app::window_state::url_hover::build_hyperlink_url_map(&cells, 80, &all);
    assert!(!map.is_empty(), "the id->url map must be non-empty");

    let detected = crate::url_detection::detect_osc8_hyperlinks(&cells[0..80], 0, &map);
    assert_eq!(detected.len(), 1, "one labeled link on row 0");
    assert_eq!(detected[0].url, "https://example.com/some/very/long/link");
    assert_eq!(detected[0].start_col, 0, "label starts at col 0");
    assert_eq!(detected[0].end_col, 13, "label 'Open the docs' is 13 cells");
}

/// Card 01a28ab0: the attach TUI re-emits OSC 8 (core 25d5f888) — every
/// linked run is bracketed by an open carrying `id=p<pane>i<link>` and a
/// close, both ST-terminated, per crates/par-mux/src/mux/attach/render/
/// hyperlinks.rs `push_link`. A label wrapped across two rows re-opens with
/// the SAME id key, so downstream both fragments are one link. Feed those
/// composite bytes and assert each fragment detects with the shared URI.
#[test]
fn osc8_attach_composite_wrapped_link_is_detected() {
    use par_term_terminal::TerminalManager;

    let tm = TerminalManager::new(80, 24).expect("terminal manager");
    const URI: &str = "https://example.com/very/long/doc";
    // Row 0: label fragment "Open the"; row 1: fragment "docs page". Both
    // runs bracketed with the same id key p0i1, exactly as the attach
    // composite emits a link that wraps.
    tm.process_mux_output(
        b"\x1b]8;id=p0i1;https://example.com/very/long/doc\x1b\\Open the\x1b]8;;\x1b\\\r\n\
          \x1b]8;id=p0i1;https://example.com/very/long/doc\x1b\\docs page\x1b]8;;\x1b\\\r\n",
    );

    let cells = tm.get_cells_with_scrollback(0, None, false, None);
    let all = tm
        .try_get_all_hyperlinks()
        .expect("no lock contention in this test");
    assert!(!all.is_empty(), "the core must report the OSC 8 link");
    let map = crate::app::window_state::url_hover::build_hyperlink_url_map(&cells, 80, &all);
    assert!(!map.is_empty(), "the id->url map must be non-empty");

    let row0 = crate::url_detection::detect_osc8_hyperlinks(&cells[0..80], 0, &map);
    let row1 = crate::url_detection::detect_osc8_hyperlinks(&cells[80..160], 1, &map);
    assert_eq!(row0.len(), 1, "one linked run on row 0");
    assert_eq!(row1.len(), 1, "one linked run on row 1");
    assert_eq!(row0[0].url, URI);
    assert_eq!(row1[0].url, URI, "both fragments carry the same URI");
    assert_eq!(row0[0].start_col, 0);
    assert_eq!(row0[0].end_col, 8, "'Open the' is 8 cells");
    assert_eq!(row1[0].start_col, 0);
    assert_eq!(row1[0].end_col, 9, "'docs page' is 9 cells");
    assert_eq!(
        row0[0].hyperlink_id, row1[0].hyperlink_id,
        "one shared id across the wrap: the fragments are one link"
    );
}
