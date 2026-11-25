# par-term Test Scripts

This directory contains test scripts for verifying and benchmarking various features of par-term.

## Text Shaping & Font Tests

### `test_fonts.sh`
Comprehensive visual test suite for font features and text shaping.

**Usage:**
```bash
# Inside par-term terminal
./scripts/test_fonts.sh

# Or use Makefile
make test-fonts
```

**Tests 21 comprehensive features:**
1. Regular ASCII characters
2. Bold text (styled fonts)
3. Italic text (styled fonts)
4. Bold+Italic text (styled fonts)
5. CJK characters (font ranges)
6. Basic emoji
7. Flag emoji (Regional Indicators) ✅ Text Shaping
8. Mathematical symbols
9. Box drawing characters
10. Arrows and symbols
11. OSC 8 hyperlinks
12. Mixed content (all features)
13. **Emoji skin tones** (Fitzpatrick modifiers) ✅ Text Shaping
14. **ZWJ sequences** (complex emoji) ✅ Text Shaping
15. **Complex scripts** (Arabic, Devanagari, Thai, Bengali, Tamil) ✅ Text Shaping
16. **Bidirectional text** (LTR + RTL mix) ✅ Text Shaping
17. **Combining diacritics** (precomposed and combining characters) ✅ Text Shaping
18. **Programming ligatures** (liga, clig features) ✅ Text Shaping
19. **Wide character rendering** (CJK, emoji cell width) ✅ Text Shaping
20. **Variation selectors** (text vs emoji style) ✅ Text Shaping
21. Performance test (shaped glyph caching)

**Verification Checklist:**
- Styled fonts: Bold/italic should use configured font families
- Emoji skin tones: Should render with correct colors (👍🏻-👍🏿)
- Flag emoji: Should combine into flags (🇺🇸 🇬🇧 🇯🇵)
- Complex emoji: ZWJ sequences should form single glyphs (👨‍👩‍👧‍👦)
- Arabic/RTL: Letters should connect contextually
- Devanagari/Thai: Complex ligatures should form
- BiDi text: Mixed LTR/RTL should reorder correctly
- Diacritics: Combining marks should overlay properly
- Wide chars: CJK/emoji should occupy 2 cells
- Performance: Should render smoothly without lag

### `benchmark_text_shaping.sh`
A shell-level PTY write stress test. Despite its name, it does **not** measure par-term's shaping or render cost: the script times a shell `echo` loop between two `date +%s%N` calls while a par-term pane is attached, so it exercises shell-to-PTY write throughput only. Use it as a stress generator for lag diagnosis (does the terminal keep up under continuous output?); to measure par-term's frame path, see [Measuring Performance](../docs/guides/MEASURING_PERFORMANCE.md).

**Usage:**
```bash
# Inside par-term terminal
./scripts/benchmark_text_shaping.sh

# Or use Makefile
make benchmark-shaping
```

**What it runs:** the script prints 14 content-type blocks (ASCII, CJK, emoji, complex scripts, and mixes) in a timed loop and reports lines per second for each. The numbers measure the writing side — the shell and the pty — not the parse, shape, or render cost on par-term's side. There is no meaningful comparison between shaping on and off: the renderer ignores `enable_text_shaping`, `enable_ligatures`, and `enable_kerning` (see [CONFIG_REFERENCE.md](../docs/CONFIG_REFERENCE.md)).

## Graphics Tests

### `test_sixel.sh`
Tests Sixel graphics rendering (if available).

**Usage:**
```bash
./scripts/test_sixel.sh
```

### `test_bells.sh`
Tests bell notification system (visual, audio, desktop notifications).

**Usage:**
```bash
./scripts/test_bells.sh
```

## Configuration

All tests assume default par-term configuration:

```yaml
# Text shaping keys — accepted in config but currently have no effect on
# rendering; the renderer always shapes with default options.
enable_text_shaping: true
enable_ligatures: true
enable_kerning: true

# Font configuration examples
font_family: "JetBrains Mono"
font_family_bold: "JetBrains Mono Bold"
font_family_italic: "JetBrains Mono Italic"
font_family_bold_italic: "JetBrains Mono Bold Italic"

# Font ranges for specific scripts
font_ranges:
  - start: 0x4E00
    end: 0x9FFF
    font_family: "Noto Sans CJK"
  - start: 0x1F600
    end: 0x1F64F
    font_family: "Noto Color Emoji"
```

See `examples/` directory for complete configuration templates.

## Requirements

### Font Requirements

For best results with comprehensive tests, install appropriate fonts:

**Monospace (programming):**
- JetBrains Mono (recommended)
- Fira Code
- Cascadia Code
- Iosevka

**CJK (Chinese, Japanese, Korean):**
- Noto Sans CJK
- Source Han Sans
- WenQuanYi Micro Hei

**Emoji:**
- Noto Color Emoji (Linux)
- Apple Color Emoji (macOS)
- Segoe UI Emoji (Windows)

**Arabic/RTL:**
- Noto Sans Arabic
- Amiri
- Scheherazade

**Devanagari:**
- Noto Sans Devanagari
- Lohit Devanagari

**Thai:**
- Noto Sans Thai
- Sarabun

### System Requirements

- par-term built in release mode (`make release`)
- Terminal with color support
- Sufficient scrollback buffer for viewing results

## Troubleshooting

### Emoji not rendering
- Check that emoji font is installed
- Verify `font_ranges` includes emoji codepoint range
- Ensure color emoji support in system

### Complex scripts not shaping correctly
- Check that the appropriate font is installed and assigned in `font_ranges`
- Try `RUST_LOG=debug` to see shaping details

### Performance issues
- Use [Measuring Performance](../docs/guides/MEASURING_PERFORMANCE.md) to measure the frame path; `benchmark_text_shaping.sh` stresses pty writes, it does not measure par-term's render cost
- Consider adjusting `font_size` or reducing content complexity

### Programming ligatures not displaying
- This is a known limitation
- Terminal cell width constraints prevent multi-char ligatures
- OpenType features are activated but glyphs don't fit in cells
- Future enhancement pending

## Contributing

To add new tests:

1. Add test to appropriate script (`test_fonts.sh` or create new script)
2. Update this README with test description
3. Add Makefile target if needed
4. Test on all supported platforms (macOS, Linux, Windows)

## See Also

- `examples/` - Configuration file examples
- `docs/guides/QUICK_START_FONTS.md` - 5-minute font setup guide
- `docs/architecture/ARCHITECTURE.md` - Technical architecture reference
- `README.md` - Main project documentation
