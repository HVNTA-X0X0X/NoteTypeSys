# Publishing a new version

GitHub does the work: it tests the app, builds the installer and the standalone app, and publishes the release. You say when.

1. **Change the version** in `Cargo.toml` (`version = "0.7.2"` under `[package]`), and run `cargo check` once so that `Cargo.lock` follows.
2. **Write what is new** in `CHANGELOG.md`, under a heading `## [0.7.2] - 2027-01-15`. This becomes the text of the release. For a longer one, write `docs/releases/v0.7.2.md`, and it is used instead.
3. **Commit and push** to `main`.
4. **Push the tag.** This starts everything:

```powershell
git tag v0.7.2
```

```powershell
git push origin v0.7.2
```

After about an hour the release is there, marked as the latest. The website and **Check for updates** show it by themselves.

If the app has a key for updates, the release may have to be signed first: [Signing updates](SIGNING.md).

Without a terminal: on GitHub, open **Actions › Release › Run workflow**, type `v0.7.2` and press the button.

## If something is wrong

| It says | Do |
| :--- | :--- |
| `Cargo.toml says 0.7.1, and the tag says 0.7.2` | Change the version, push, then delete the tag and push it again |
| `CHANGELOG.md has no part for 0.7.2` | Add the heading |
| A test failed | Nothing was published. Open the run, read the last lines of the red step, and mend it |
| The release exists already | Delete it under Releases, then run the workflow again |

A push without a tag never publishes anything. It only runs the checks.

## The website

[notetypesys.github.io](https://notetypesys.github.io/) is published from [NoteTypeSys/notetypesys.github.io](https://github.com/NoteTypeSys/notetypesys.github.io). The source is `website/` and `docs/images/` here. `sh website/build.sh ../out` puts the pages together; copy the result into `site/` there and push.
