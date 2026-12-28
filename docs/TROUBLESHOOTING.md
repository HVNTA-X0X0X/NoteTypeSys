# Troubleshooting

## Starting and display

**The window stays empty or does not open.** Update the graphics driver. NoteTypeSys uses DirectX 12 and falls back to OpenGL.

**It closes right after starting.** After the second time it offers **safe mode** by itself: no plugins, the normal look, and your notes unchanged. You can also start it with `notesys --safe` or from Settings.

**It says the folder for everything is missing.** It is on a disk or in a cloud that is not there right now. Connect it and choose **Try again**, or choose the folder again. NoteTypeSys does not start with an empty library in its place.

**It feels slow, or the battery drains.** Turn on **Low power** in Settings, or turn off Liquid Glass.

**Everything is too small or too large.** Settings › Appearance › Interface size.

## Pen and touch

**The pen draws, but without pressure.** Open Settings › Pen & touch › Pen buttons & pressure and press on the pad. If nothing changes there, Windows is not getting pressure either: reinstall the pen's driver.

**My palm leaves marks.** Turn on **Only the pen writes** under Settings › Pen & touch.

**A side button does nothing.** Press it on the same page and see which lamp lights, then choose **Detect**.

## Notes

**A notebook will not open.** Press Ctrl+K and type "version" for an earlier state, or restore a [backup](USER_GUIDE.md#backups). Every file carries checksums, so damage is noticed and not passed on.

**I deleted something.** Ctrl+Z, then the trash, then an earlier version (Ctrl+K, "version"), then your backup.

**I forgot a notebook's password.** It cannot be recovered, not by us either.

## Search, recognition and dictation

**Search does not find my handwriting.** Install the pack **Handwriting** in Settings and give it some time. New pages are read in the background.

**A model will not download.** Models come from huggingface.co. Company or school networks may block it. An interrupted download can simply be started again.

**Dictation writes nothing.** Check that Windows lets desktop apps use the microphone, and that the right one is chosen under Settings › Dictation.

## PDF

**"Is not a readable PDF".** The file is damaged beyond what can be repaired. Try to get it again from where it came.

**PDF to Word gives me only pictures.** It is a scan. Use [PDF to search](PDF_TOOLS.md#convert).

**The Word file looks different.** See [what to expect](PDF_TOOLS.md#convert).

## Cloud and working together

**A file is called "(Conflict Copy)".** The notebook was changed in two places at once. Both were kept. Compare them and delete one.

**The other computer cannot join.** Both need the same local network, and the firewall must allow NoteTypeSys. Guest Wi-Fi often keeps computers apart. Typing the address shown below the code can help.

## Reporting a problem

Use the [feedback form](https://forms.gle/w8CjnG16q9DGMVwU7) or an [issue](https://github.com/HVNTA-X0X0X/NoteTypeSys/issues). Tell us your Windows version, what you did and what happened. Please do not attach private notes.
