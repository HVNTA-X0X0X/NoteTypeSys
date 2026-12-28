# Pen input

How a movement of the pen becomes ink, and how to check it on a real computer.

## The way of a point

1. Windows reports the pen through `WM_POINTER` messages. `engine/pen_native.rs` reads them together with their history, so no report is lost between two frames.
2. `engine/pen.rs` works out whether the pen hovers, touches or has a button pressed.
3. `engine/input.rs` separates pen, fingers and palm.
4. `ui/canvas/tools.rs` hands the points to the tool, and `engine/smoothing.rs` makes them a stroke.

**Pressure** comes straight from the pen where possible, with up to 4096 levels. Otherwise the 1024 levels of Windows are used. The settings page shows which of the two you have.

**Tilt** changes the width of pencil, brush and fountain pen.

**Hovering** shows where the pen will land and makes the app ignore fingers and palm.

**Prediction** draws the end of a stroke a little ahead, 8 milliseconds unless changed. The guess is never saved.

## Side buttons

Pens report their buttons in different ways: as barrel switch, eraser switch, right-click or middle-click. At the start:

| Button | Held | Clicked |
| :--- | :--- | :--- |
| 1 | Eraser | |
| 2 | Lasso | Menu around the tip |
| Eraser end | Erases whole strokes | |

If a button does nothing, open **Settings › Pen & touch › Pen buttons & pressure**, press it and watch which lamp lights. **Detect** then learns it.

## Check a new device

1. Hold the pen close to the screen: **In range** lights up, and a line says how many levels there are.
2. Press firmly: the highest level climbs close to that number.
3. Tilt it: the dot in the dial follows.
4. Press each button: a lamp lights.
5. In a notebook, hold button 1 over ink. It erases, and your pen is back when you let go.
6. Rest your palm beside the hovering pen. Nothing may happen.
7. Zoom with two fingers. It must still work.

## Not tested yet

The steps above are tested with made-up pen data, not with real devices. If yours behaves differently, a [report](TROUBLESHOOTING.md#reporting-a-problem) with the name of the pen and computer helps a lot.
