# Security

NoteTypeSys v0.7.2. What is protected, and what is not. No outside expert has checked this.

## Protected

- **Locked notebooks** are encrypted with ChaCha20-Poly1305. The key comes from your password through Argon2id (64 MB, 3 rounds). The saved versions in the history are locked too, and there is no text in the search, no picture and no PDF or Word copy.
- **Cloud copies** can be encrypted before they leave the computer. Sign-ins are encrypted by Windows for your user.
- **Edit Together** is encrypted, and wrong codes are slowed down.
- **Files from others** are read with limits, so that a crafted one is refused instead of filling the memory.
- **Updates** come from the project's GitHub page over an encrypted connection and must have the published checksum. A signature of the owner can be required as well; it is [prepared but not switched on](docs/SIGNING.md).
- **The program** uses the protections of Windows against attacks on memory (ASLR with high entropy, DEP). It is written in Rust, and stops on numbers that overflow in its own code. It loads libraries only from its own folder and from Windows, and starts the tools of Windows by their full path.

## Not protected

- **Notebooks without a password** lie readable in your folder, as do Knowledge, the calendar and tasks. Encrypt the drive with BitLocker if others can get at the computer.
- **A locked notebook that is open.** Its text is in memory, and other programs of the same user, or an administrator, can read it there. Passwords and keys are wiped where the app holds them itself, but text fields and Windows may keep copies.
- **Names.** The title of a locked notebook, the number of its pages, its tags and its folder stay readable in the library.
- **Copies from before.** Locking does not reach backups, exports, cloud copies and versions you made earlier. Deleted files can often be recovered from a drive.
- **Printing** hands a readable PDF to your PDF program. The app deletes it when it closes, or a day later.
- **A computer with malware on it.** The app runs as you, without a sandbox, and so does everything else you start.
- **Plugins** run in a limited environment, but can read and change what you let them work on. Only add ones you trust.
- **The installer is not signed** with a Windows certificate, so SmartScreen warns. Compare the checksum in `SHA256SUMS.txt` if you are unsure.
- **A forgotten password** cannot be recovered by anybody.

## Reporting a problem

Please do not write about a hole in public. Use **Security › Report a vulnerability** on [GitHub](https://github.com/HVNTA-X0X0X/NoteTypeSys/security), with the version and the steps that show it. Only the newest version gets fixes.
