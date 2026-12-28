# Cloud sync

Sync is optional and goes straight from your computer to your own cloud. Choose it under **Settings › Sync & backup**. The cloud button at the top pauses it, and changes are sent when you go online again.

## Which way is easiest

**The desktop app of your cloud.** If iCloud, Google Drive, OneDrive, Dropbox or Proton Drive is installed, NoteTypeSys saves notebooks into its folder and that app uploads them. No keys are needed. Start here.

**WebDAV,** for Nextcloud and similar servers. Type the server's address, your name and an app password.

**A direct sign-in** to Google Drive, OneDrive or iCloud. This version comes without registered keys, so you have to register your own as described below.

## Encryption

**Encrypt cloud copies** encrypts notebooks and their names on your computer before they are uploaded. You choose a password and get a recovery code.

> Without the password and the recovery code, the copies in the cloud cannot be read by anyone, including you.

The service can still see how many files there are, how large they are and when they change.

## When both computers changed a notebook

NoteTypeSys merges what it can. Otherwise it keeps both, and one is called "(Conflict Copy)".

## Your own keys

Paste them under **Settings › Sync & backup › Own keys, folders & tags**. The websites of these companies change, so names may differ slightly.

### Google Drive

1. On console.cloud.google.com, make a project and enable the **Google Drive API**.
2. On the OAuth consent screen, add yourself as a test user with the scope `drive.file`.
3. Under Credentials, create an OAuth client ID of the type **Desktop app**.
4. Paste the client ID and secret, then connect.

### OneDrive

1. On entra.microsoft.com, open App registrations and make a new one for any directory and personal Microsoft accounts.
2. Under Authentication, add the platform **Mobile and desktop** with the redirect address `http://localhost`, and allow public client flows.
3. Under API permissions, add the delegated Microsoft Graph permissions **Files.ReadWrite** and **offline_access**.
4. Paste the application (client) ID, then connect.

### iCloud

This needs an Apple developer account. The folder of the iCloud app is much simpler.

1. On developer.apple.com, make an iCloud container such as `iCloud.com.yourname.notesys`.
2. On icloud.developer.apple.com, open the container and add the record type **NoteSysNote** with `name` (String), `size` (Int64), `modified` (Timestamp) and `data` (Asset).
3. Make `recordName` and `name` queryable, and add a metadata index on `modified`.
4. Make an API token with the sign-in callback **postMessage** and the allowed address that NoteTypeSys shows, normally `http://127.0.0.1:17420`.
5. Paste the container and token, then connect. A browser tab opens. iCloud syncs while it stays open.

Deploy the schema to Production before you switch the environment.

## What has been tested

Merging, encryption and the services' interfaces are tested against stand-ins. The real services were not used in tests, and neither were the folder names of every desktop app. Try it with an unimportant notebook first.
