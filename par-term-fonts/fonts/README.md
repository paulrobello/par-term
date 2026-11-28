# Font fixtures

| File | What it is | License |
|------|------------|---------|
| `DejaVuSansMono.ttf` | DejaVu Sans Mono. Embedded as the fallback font (`font_manager/loader.rs`, `font_metrics.rs`) and used by the font tests. | `LICENSE-DejaVu.txt` |
| `TwoFace.ttc` | A two-face TrueType collection built from DejaVu Sans Mono (face 0) and Hack Regular (face 1). Test fixture only, never embedded: the shaper's face-index tests in `tests/text_shaper_golden.rs` need one file with two faces that shape differently. | `LICENSE-DejaVu.txt`, `LICENSE-Hack.txt` |

`TwoFace.ttc` is built by `scripts/build_two_face_ttc.py` and committed. Rebuild it only when one of its faces changes.
