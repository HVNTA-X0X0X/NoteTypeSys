# Translations

NoteTypeSys speaks twenty languages, and every text in the app exists in all of them: English, German, French, Italian, Portuguese, Spanish, Dutch, Polish, Russian, Turkish, Chinese, Japanese, Korean, Arabic, Urdu, Hindi, Punjabi, Telugu, Tamil and Afrikaans. It takes the language of Windows, or the one chosen under **Settings › Editing › App language**.

Swiss German has no ß and writes 1'000.50. Brazilian Portuguese and traditional Chinese start from the European and the simplified text and change what is said differently. Dates, numbers and currencies follow the region.

## Where the texts are

`src/i18n/phrases/` has one file for each language. **The same line in every file is the same phrase**, with English in `en.txt`. To correct a translation, find the English line and change the line with that number. `src/i18n/catalog.rs` has a few names that differ by region, such as Favourites and Favorites.

## Using a text in the code

```rust
use crate::i18n::{Said, fill, say};

say("Open the page");                       // a fixed text
fill("{} moved to {to}", &[&title, &to]);   // with places to fill
date.said("%A, %-d %B");                    // Monday, 7 December, in the order of the language
```

- Write whole sentences. Do not join pieces, since the order of words differs.
- Constants keep the English text. Translate where it is drawn.
- Files that `notesys-core` shares (`src/engine`, `src/model`) have no access to translations. They return English, and the interface translates it.
- Add the English line and all nineteen others. A test fails if a line is missing, empty, or has other places to fill.

**Plurals** are one phrase with the forms separated by `¦`. The first number that is filled in decides.

| Language | Forms |
| :--- | :--- |
| Polish, Russian | one ¦ few ¦ many |
| Arabic | one ¦ two ¦ few ¦ many |
| All others | one ¦ more |

## Style

- Say it as somebody would who grew up with the language. A translation that follows the English word for word is a mistake.
- Calm and direct. The app says *du*, *tu*, *je* and *jy*. Polish avoids forms that assume a man or a woman.
- Russian, Hindi, Punjabi, Telugu, Tamil and Urdu use the polite form of *you*, Korean the friendly polite one. Turkish says *sen*.
- Buttons in German, French, Spanish, Italian and Portuguese are in the infinitive: Speichern, Enregistrer, Guardar.
- One word for one thing: what is called Knowledge in the sidebar has the same name in the help.
- Never translate NoteTypeSys, NoteBro, Focus Flight or file endings. Languages with their own letters may write Focus Flight in their own letters.

## Right to left

Arabic and Urdu run from right to left with numbers and Latin names inside it, after the Unicode Bidirectional Algorithm. `vendor/epaint` orders the letters, and `vendor/egui` the selection. A paragraph takes the direction it starts with, or the one most of its letters have. The glyphs of a row stay in reading order, so `Row::x_offset` and `Row::char_at` answer for the cursor.

The library's sidebar stands at the right. The rest of the window is not mirrored, and neither are pages, canvases and player controls.

Chinese, Japanese and Korean write many characters differently. `text_outline::HAN_SHAPES` picks the Windows font that fits the language.

## Trying a language

```powershell
$env:NOTESYS_LANG = "ar"; cargo run --release
```

Look for cut-off words, above all in German, Dutch and Polish.

The website has its own files in `website/lang/`.
