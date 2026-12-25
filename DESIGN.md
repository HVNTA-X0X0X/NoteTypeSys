# Design

Notes come first. Everything around them is quiet, easy to reach and gone when it is not needed.

## Type

- **Allo** is the only typeface of the interface. Text is weight 400 at 14, headlines 600 at 28. Settings can change weight and roundness.
- **JetBrains Mono** is for code, tags and numbers in columns.

## Icons

Outline, one weight, from `src/ui/icons.rs`. An icon must be recognisable at 16 points in both themes. If it needs explaining, it needs a label.

## Colour

One accent colour, chosen by the user, marks what is selected and the most important button. Everything else is neutral. Red is for deleting. Colour is never the only sign of a state.

## Shape and depth

- Corners have continuous curvature. A corner inside another has a smaller radius, so both run in parallel.
- Shadows are black at 8 % and soft. A raised surface has either a shadow or a border that is strong, not both.
- One highest layer at a time: a menu over a sheet closes with it.

## Liquid Glass

Optional. Glass is for what floats over content: bars, menus, sidebars, sheets. It is never used for the content itself, and glass does not lie on glass. Text on it must stay readable over a white and a black page. With low power or reduced transparency, surfaces are plain.

## Layout

- The grid is 4 points. Controls are 32 high, 24 where space is short, and at least 40 to the touch.
- Nothing may be cut off or overlap between 85 and 200 % size.
- Settings stand in groups with the name at the left and the control at the right.

## Words

Say what happens: "Save as one PDF…", not "Proceed". An error says what to do next. No exclamation marks, no blame.

## Motion

See [docs/MOTION.md](docs/MOTION.md).

## Colours in numbers

Made from `src/ui/theme.rs`; do not edit by hand.

<!-- tokens:begin (generated: UPDATE_DESIGN=1 cargo test design_md) -->
| token | light | dark |
|---|---|---|
| text | `#09090b` | `#f5f5f5` |
| text, secondary | `#52525b` | `#a3a3a3` |
| text, muted | `#63636c` | `#808080` |
| icon | `#09090b` | `#f5f5f5` |
| card | `#ffffff` | `#111111` |
| soft fill | `#f4f4f5` | `#121212` |
| control fill | `#ebebec` | `#1b1b1b` |
| border | `#c8c8d0` | `#222222` |
| panel | `#ffffff` | `#090909` |
| popover | `#ffffff` | `#181818` |
| sidebar | `#f5f5f7` | `#080808` |
| canvas backdrop | `#f4f4f5` | `#000000` |
| tab bar | `#f0f0f2` | `#060606` |
| toolbar | `#ffffff` | `#0c0c0c` |
| active tab | `#ffffff` | `#181818` |
| segmented track | `#f4f4f5` | `#121212` |
| segmented pill | `#ffffff` | `#181818` |

Default accent `#007aff` (with vibrancy 1.0). Grid unit 4 pt; control 32 pt; compact 24 pt.

<!-- tokens:end -->
