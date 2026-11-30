# Cell Borders

par-term draws the draft cell-border protocol (`DCS 1 + b`): an application
declares a set of styled lines on cell edges and centrelines, interned in the
terminal's border set table, and points cells at a set id. The renderer turns
each bordered cell and its four neighbours into rectangles via the shared
geometry engine in `par-term-emu-core-rust` — par-term adds no borders of its
own and no second engine.

## The setting

One toggle: **Advanced › Terminal Emulation › Cell Borders › Draw cell
borders** (`cell_borders`, default **on**).

- **On** — the terminal parses `DCS 1 + b`, stores border ids in cells, and
  answers the capability query with the full feature list (`pen rect half
  center palette priority style round outside radius`). The geometry engine
  draws everything the list names. The one exception is `outside =
  default-background`, which stays the viewport fill's job: the painted result
  is the default background either way.
- **Off** — no capability reply is sent, so a well-behaved app never sends
  border commands. Borders already stored in cells stop being drawn but stay
  in the grid, so switching back on redraws them without new input.
  Applies live to running panes.

The toggle lives in the settings dialog (searchable as `cell_borders`) and in
`~/.config/par-term/config.yaml` under `cell_borders:` (top-level key).

## Draw order

Border geometry renders in three dedicated phases between the background and
text phases of the pane compositor:

1. `BorderFill` — outside fills (the corner a rounded joint cuts off),
   painted after cell backgrounds.
2. `BorderBelow` — strokes that sit under text (the default layer).
3. `BorderAbove` — above-text strokes (`above: true`), drawn as solid-pixel
   text-pipeline quads so they participate in text blending and survive
   custom background shaders.

See [COMPOSITOR.md](../architecture/COMPOSITOR.md) for the full layer stack,
and the protocol design in par-term-emu-core-rust
(`docs/superpowers/plans/2026-11-29-cell-border-protocol.md`).
