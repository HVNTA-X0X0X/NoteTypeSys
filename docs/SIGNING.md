# Signing updates

Every release has a list with the checksums of its files, `SHA256SUMS.txt`. When you sign that list, NoteTypeSys installs an update only if the signature is yours. Then nobody can send out a program in your name, not even somebody who takes over the GitHub page.

This is **not switched on yet**. `SIGNING_KEY` in `src/engine/updater.rs` is empty, and updates are checked by their checksum alone, as before.

Signing here is for the updates inside the app. It does not stop the warning of Windows SmartScreen about an unknown publisher; that needs a paid code-signing certificate.

## Once: make the two keys

Do this **on your own computer**, in PowerShell. Git for Windows brings OpenSSL along.

```powershell
$openssl = "C:\Program Files\Git\usr\bin\openssl.exe"
```

```powershell
cd $HOME
```

```powershell
& $openssl genpkey -algorithm ed25519 -aes256 -out notetypesys-signing.pem
```

It asks for a password twice. Choose a long one.

```powershell
& $openssl pkey -in notetypesys-signing.pem -pubout -out notetypesys-signing.pub
```

```powershell
Get-Content notetypesys-signing.pub
```

| File | What to do with it |
| :--- | :--- |
| `notetypesys-signing.pem` | **The private key. Never put it into the repository, a chat or a cloud.** Keep two copies on USB sticks in different places |
| `notetypesys-signing.pub` | The public key. Everybody may see it |

Copy the line in the middle of the public key. It begins with `MCowBQYDK2VwAyEA`. Put it between the quotes in `src/engine/updater.rs`:

```rust
const SIGNING_KEY: &str = "MCowBQYDK2VwAyEA...";
```

The first version with this line is still fetched by its checksum alone. From then on, that version and every later one ask for the signature.

> **If you lose the private key**, copies that ask for it can never update by themselves again. People then have to download the installer once by hand.

## At every release: sign the list

Choose one of the two ways.

### A. On your own computer (safest)

The private key never leaves your computer. Without the secret of way B, the workflow publishes the release as a **draft**, which nobody is offered. Then, with the version you publish:

```powershell
gh release download v0.8.0 --repo HVNTA-X0X0X/NoteTypeSys --pattern "*" --dir release
```

```powershell
cd release
```

```powershell
Get-FileHash *.exe, *.zip | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" }
```

```powershell
Get-Content SHA256SUMS.txt
```

Both must show the same checksums. Start the installer from this folder and try the app. Then sign:

```powershell
& $openssl pkeyutl -sign -rawin -inkey ..\notetypesys-signing.pem -in SHA256SUMS.txt -out SHA256SUMS.txt.sig
```

```powershell
& $openssl pkeyutl -verify -rawin -pubin -inkey ..\notetypesys-signing.pub -in SHA256SUMS.txt -sigfile SHA256SUMS.txt.sig
```

It must say `Signature Verified Successfully`. Upload it and publish:

```powershell
gh release upload v0.8.0 SHA256SUMS.txt.sig --repo HVNTA-X0X0X/NoteTypeSys
```

```powershell
gh release edit v0.8.0 --repo HVNTA-X0X0X/NoteTypeSys --draft=false --latest
```

### B. By GitHub (easier)

The workflow signs by itself. The key then lies with GitHub as a secret: whoever can change the workflows of the repository can sign with it, so this protects less than way A.

Take the password off a copy, hand the copy to GitHub, and delete it:

```powershell
& $openssl pkey -in notetypesys-signing.pem -out for-github.pem
```

```powershell
Get-Content for-github.pem -Raw | gh secret set NOTETYPESYS_SIGNING_KEY --repo HVNTA-X0X0X/NoteTypeSys
```

```powershell
Remove-Item for-github.pem
```

The step **Sign the checksums** in `.github/workflows/release.yml` does the rest. It stops the release if the secret does not belong to the key in the app.

## What is checked

The app fetches `SHA256SUMS.txt` and `SHA256SUMS.txt.sig` and checks the Ed25519 signature. The list must have the installer or portable file with exactly the name of the new version, such as `NoteTypeSys-Setup-v0.8.0.exe`, and the checksum of the file that was fetched. An old, signed program can therefore not be offered as a new one. Do not rename the files of a release.
