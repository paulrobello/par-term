# Measuring Performance

How to measure par-term's frame path before and after a rendering change, so performance claims are backed by numbers instead of impressions. For the list of known limits and their current state, see [Known performance limits](TROUBLESHOOTING.md#known-performance-limits) in the Troubleshooting guide.

## Prerequisites

- A par-term build with your change and, for comparison, the same build of the parent commit
- `DEBUG_LEVEL` support is compiled in on all builds; timings are only meaningful in optimized builds (`make build` or `make build-full`), not debug builds
- The full-release profile is the honest default for A/B comparisons: `make build-full`

## Frame Timing Log

par-term's own debug macros emit per-frame timing when `DEBUG_LEVEL` is 2 or higher. `--log-level`, `log_level`, and `RUST_LOG` do not enable these lines — they control the `log` crate bridge only (see [LOGGING.md](../LOGGING.md) for the two logging systems):

```bash
DEBUG_LEVEL=2 par-term
grep -i "FRAME_TIMING\|EVENT_LOOP" "${TMPDIR:-/tmp}"/par_term_debug.log
```

`FRAME_TIMING` lines appear for any frame whose total exceeds 16 ms, with per-phase milliseconds for animation, layout, gather, GPU, and post-render. `EVENT_LOOP` lines appear for any event-loop gap exceeding 100 ms. Both thresholds are fixed constants.

On development builds, `make run-debug` and `make run-trace` set `DEBUG_LEVEL=3` and `4` for the same log file.

Separately, the app writes one `PERF` line to the debug log at the default log level, once per 60 submitted frames. It needs no `DEBUG_LEVEL`:

```text
PERF: FPS=60.0 Frame=3.1ms CellGen=0.4ms(MISS) URLDetect=0.1ms Anim=0.0ms Build=0.3ms egui=0.2ms UpdateCells=0.1ms ActualRender=1.2ms Total=1.8ms Cells=8131 Gen=48 Cache=YES LockMiss=0
```

| Field | Meaning |
|-------|---------|
| `CellGen(..)` | Time spent converting cells for the frame, and whether the cell cache was hit |
| `Build` | Time spent building pane instance buffers in the frame; `0.00ms` when every pane reused its instances |
| `ActualRender`, `Total` | Time in the GPU render call and in the whole submission |
| `Gen` | Terminal content generation of the frame; it does not advance while nothing changes |
| `LockMiss` | Gathers since window start that fell back to a previous snapshot or cells because a terminal lock was contended; a value that climbs during output means the frame path is losing races with the PTY reader |

## Headless Extraction Bench

`make bench-frame-path` times viewport cell extraction (`try_get_cells_with_scrollback`) without a window, at 200x50 and 400x120, for the live view, a history view and a history view with a rectangular selection. It prints one JSON line per grid size, in nanoseconds per call (the median of 200 calls). `PAR_TERM_COMPACT_SCROLLBACK=1` stores the history compactly first.

It is a timing, not a pass/fail check: run it on a quiet host and compare medians between builds. The instance build has no headless bench, because the cell renderer needs a window surface to be constructed; read `Build=` from the `PERF` line for that number.

## FPS Overlay

For a no-log diagnosis, press **F3** (`toggle_fps_overlay`, also `Ctrl+Alt+B`) to show the app's rolling FPS counter (a 60-frame average) and reproduce the workload.

## Shader-Only Bench Harness

The bundled-shader snapshot harness doubles as a GPU timing bench. It drives each bundled shader through the production `CustomShaderRenderer::new` path and times frames at a fixed 2560x1600, reporting per-shader GPU-timestamp (where the adapter supports them) or wall-clock median and p90, written to `bench.txt` in the snapshot directory:

```bash
PAR_TERM_SHADER_SNAPSHOT_DIR=/tmp/par-term-bench \
PAR_TERM_SHADER_SNAPSHOT_BENCH=300 \
  cargo test -p par-term-render shader_snapshot -- --ignored --nocapture
```

Variables that move the harness's pinned inputs (all optional):

| Variable | Purpose |
|----------|---------|
| `PAR_TERM_SHADER_SNAPSHOT_DIR` | Output directory for PNGs, `diff.txt`, and `bench.txt` |
| `PAR_TERM_SHADER_SNAPSHOT_BENCH` | Set to a frame count to run the timing bench instead of writing snapshots |
| `PAR_TERM_SHADER_SNAPSHOT_ONLY` | Restrict the run to one shader by stem |
| `PAR_TERM_SHADER_SNAPSHOT_TIME` | Override `iTime` |
| `PAR_TERM_SHADER_SNAPSHOT_CURSOR_STYLE` | Cursor style: `block`, `bar`, or `underline` |
| `PAR_TERM_SHADER_SNAPSHOT_PREVIOUS_CURSOR_STYLE` | Previous cursor style, for style-change effects |
| `PAR_TERM_SHADER_SNAPSHOT_CURSOR_CHANGE_AGE` | Seconds since the cursor last changed |
| `PAR_TERM_SHADER_SNAPSHOT_CURSOR_SHADER_COLOR` | `cursor_shader_color` as `r,g,b` (0-255) |
| `PAR_TERM_SHADER_SNAPSHOT_UNIFORMS` | Control overrides as `key=value,...` |
| `PAR_TERM_SHADER_SNAPSHOT_BASELINE` | Compare every PNG against same-named baseline images and write `diff.txt` |

**Scope:** this times one shader pass in isolation — the post-processing or cursor pass only. It does not exercise the pane path (cell extraction, instance building, compositing), so it measures neither whole-frame cost nor the many-pane case. Use it to compare shader implementations against each other; use the frame timing log for whole-frame numbers.

The bench harness lives in `par-term-render/src/custom_shader_renderer/snapshot_tests.rs` as `#[ignore]`d tests; the same harness also produces the per-shader PNG snapshots and baseline diffs used for shader regression testing.

## CPU Profiling

```bash
make profile
```

Runs the release build with debug symbols under cargo-flamegraph (install separately with `cargo install flamegraph`), then writes `flamegraph.svg` when you quit par-term. Sample during the workload you care about; the widest frames are the hot path.

The functions that dominate the frame path, and therefore the stack frames to look for first:

- `gather_panes` (`src/app/render_pipeline/pane_gather.rs`) — cell extraction per pane, including per-cell overlays
- `build_pane_instance_buffers` (`par-term-render/src/cell_renderer/pane_render/mod.rs`) — instance buffer assembly
- `composite_panes` (`par-term-render/src/renderer/rendering.rs`) — the multi-pane draw orchestration, including custom-shader compositing

## PTY Throughput Stress Test

`make benchmark-shaping` runs `scripts/benchmark_text_shaping.sh`, which times a shell `echo` loop writing to the pty while par-term is attached. Despite its name and its Makefile description ("text shaping performance benchmark"), it measures shell-to-PTY write throughput and the terminal's ability to keep up under continuous output — it does not measure par-term's shaping or render cost. Treat it as a stress generator for lag diagnosis, not a benchmark of a par-term change.

## Baselines

Record a baseline before a change so the comparison has an anchor. The only recorded whole-frame baseline to date:

| Date | Build | Conditions | Frame work | Frame gaps | App-reported FPS |
|------|-------|-----------|------------|------------|------------------|
| 2026-11-24 | Installed release build | Apple Silicon Mac (M4); ordinary use, one par-mux tab streaming output, Settings window open for part of the capture; no load generated | median 2.72 ms, p90 5.02 ms, p99 6.64 ms | 39.5% under 20 ms; 26.4% in the 52-58 ms band | p10 17.9, median 27.9, p90 59.5 (60-frame average) |

The 52-58 ms band is dominated by known causes identified in the frame-path review (the idle sleep after externally triggered frames, the Settings window re-applying config per frame) and remediation was in progress when this baseline was taken. Re-run the frame timing log on the same workload after landing changes and update this table.

One automated timing check exists in the test suite: `detach_with_four_mux_tabs_completes_under_100ms` (`src/app/tmux_handler/notifications/mux_detach_tests.rs`) asserts a detach with four attached tabs completes under 100 ms. It guards that one operation, not the frame path.

## Related Documentation

- [Troubleshooting - Performance Issues](TROUBLESHOOTING.md#performance-issues) — high CPU, slow rendering, memory, and known limits
- [Logging](../LOGGING.md) — the two logging systems and `DEBUG_LEVEL` gating
- [Custom Shaders Guide](../features/CUSTOM_SHADERS.md) — shader development and the snapshot harness inputs
