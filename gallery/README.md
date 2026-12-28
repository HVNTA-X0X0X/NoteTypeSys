# Gallery

What **Settings › Gallery** in the app shows. Add your own with a pull request:

1. Put one file here. Everything is one small file:

| kind | file |
| :--- | :--- |
| `page` | a page for Knowledge, `.md` |
| `paper` | a paper for notebooks, `.paper.json` |
| `plugin` | a Lua script, `.lua`, or a text plugin, `.json` ([how to write one](../docs/PLUGINS.md)) |
| `style` | a style sheet for Knowledge, `.css` |

2. Add it to `index.json` with a name, one sentence, your name and the SHA-256 of the file (`certutil -hashfile file SHA256`).

The app only takes a file whose SHA-256 is the one in the list. Plugins stay off until the user turns them on, and they cannot reach files or the internet.
