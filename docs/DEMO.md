# Demo mode

NoteTypeSys can record a short film of itself for a website or store. The app really runs: tools switch, ink lands in a notebook and the notebook is saved.

```powershell
notesys --make-demo tools
```

| Story | Shows |
| :--- | :--- |
| `tools` | Pen, highlighter and eraser on lecture notes |
| `cloud` | A line is drawn and the note is saved into a cloud folder |
| `splash` | The start of the app |

You need `ffmpeg` on the PATH. The result is in `demo-<story>`: an MP4, a GIF, a poster picture, the single frames and `report.txt`.

`DEMO_THEME` can be `light` or `dark`, and `DEMO_SIZE` a size such as `1280x800`.

## What is staged

- The cursor is drawn. The tools follow the script, not a real pen.
- The cloud is an ordinary temporary folder.
- The see-through start is placed on a drawn background.

## Writing a story

A story in `src/demo/mod.rs` is a list of steps: move to a control, click, draw, type, take the poster. It must last 5 to 20 seconds. `src/demo/lint.rs` looks at every frame and stops the recording if controls overlap or stick out of their bar.
