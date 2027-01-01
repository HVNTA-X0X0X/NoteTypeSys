# Privacy Policy

NoteTypeSys v0.7.2 · Effective December 27, 2026

**Your notes stay on your computer. There is no account, no tracking and no advertising, and we receive nothing about you or your notes.**

## What is stored, and where

| What | Where |
| :--- | :--- |
| Notebooks, Knowledge, calendar, settings | `Documents\NoteTypeSys`, the folder you chose in the settings, or the one in `NOTESYS_DATA_DIR` |
| Previews, downloaded models, temporary data, cloud sign-ins | `%LOCALAPPDATA%\NoteTypeSys`. Sign-ins are encrypted by Windows for your user |
| Short pieces of sound during Windows dictation | The temporary folder. Deleted once they are written down |

The name and picture you enter at the start stay on the computer too.

## When something leaves your computer

NoteTypeSys goes online only for the things below. The other side sees your internet address, as with any website.

| When you | It talks to | What is sent |
| :--- | :--- | :--- |
| Look for updates: once a day, or when you press **Check for updates** | github.com | The request for the newest version, and for the file with it |
| Download a model for recognition or dictation | huggingface.co | Only the request for the file |
| Download TinyASR for dictation | raw.githubusercontent.com | Only the request for the file |
| **Translate** | api.mymemory.translated.net | **The text you translate** |
| Connect a cloud | Google, Microsoft, Apple or your WebDAV server | Your notebooks. Encrypted first, if you turn that on |
| Use the folder of a cloud's desktop app | That app | It uploads the files NoteTypeSys puts there |
| Save a web page | That website | The request for the page and its pictures |
| Use the buttons for public archives | archive.is, web.archive.org | The address of the page. Saving there makes the copy public |
| Make notes from a video | youtube.com | The address of the video, to read its title |
| Subscribe to a calendar | The address you typed | The request for the calendar, again from time to time |
| Connect a calendar account | The CalDAV server you typed | Your name and password for it, and the events, in both directions |
| Look for more in the **Gallery** | raw.githubusercontent.com | The request for the list and for the files you add |
| Use **Edit Together** | Computers in your local network | The notebook, its changes and the name you typed, encrypted with the code |
| Get currency rates in the calculator | ecb.europa.eu | The request for the daily list, only when you press the button |
| Click a link | Your browser | The address |

**Edit Together** listens only between **Share** and **Stop**. During that time it answers computers in the network that ask whether a notebook is shared, without saying which.

Text recognition, dictation, summaries, quizzes, picture enhancement and all PDF tools work on your computer. There is one exception, for experts: text recognition looks for a PaddleOCR-VL server on this computer (`127.0.0.1:8088`) and uses it if there is one. If you set `NOTESYS_VLM_ENDPOINT`, pictures of the text are sent to that address.

Under **Settings › Storage & speed** you can turn **Automatic updates** off. Then NoteTypeSys asks only when you press the button.

## Services of others

What you send to one of the services above falls under its own privacy policy. Please do not translate confidential text with MyMemory.

## Encryption

Notebooks can have a password, and cloud copies can be encrypted. Both use Argon2id and ChaCha20-Poly1305. With Windows Hello, the password is kept on this computer, encrypted with a key that Windows releases only after your face, finger or PIN. No outside expert has audited this. We cannot recover a lost password.

## Deleting everything

Uninstall the app and delete the folders in the first table. We have nothing to delete, because nothing reached us. Copies in a cloud have to be deleted there.

## Changes

They are listed in the changelog that comes with each version.
