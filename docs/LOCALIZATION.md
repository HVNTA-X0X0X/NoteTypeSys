# Translations

The interface knows 57 regional versions of 50 languages. It takes the language of Windows, or the one chosen under **Settings › App language**.

**What is translated:** the texts in `src/i18n/catalog.rs`, which are the main names and commands. Many longer texts, among them most settings and help, are still only in English. Corrections by people who speak a language are very welcome.

Dates, numbers and plurals follow the region everywhere.

## Changing or adding a text

1. Add it to `src/i18n/catalog.rs` for every language. A test fails if one is missing.
2. Use it with `t(Key::…)`.
3. Write whole sentences with named places such as `{count}`. Do not join pieces: word order differs.

## Style

- Calm and direct, as in the English text.
- German, French and Spanish use the infinitive on buttons: Speichern, Enregistrer, Guardar.
- Swiss German has no ß, and writes 1'000.50.
- British and American English differ: Favourites and Favorites, Bin and Trash.
- Chinese for the mainland, Taiwan and Hong Kong are three texts, not one converted.
- Never translate NoteTypeSys, NoteBro or file endings.

## Right to left

In Arabic, Hebrew, Persian and Urdu the sidebar stands at the right and arrows turn around. Numbers and player controls do not.

## Trying a language

```powershell
$env:NOTESYS_LANG = "de-CH"; cargo run --release
```

Look for cut-off words, above all in German, and for lines too close together in Thai or Hindi.
