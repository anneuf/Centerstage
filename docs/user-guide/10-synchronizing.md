# 10. Synchronizing

**Synchronizing** exchanges changes between your computer and the band's server so that all
members end up with the same material. Your computer always keeps a full copy; you can work with
no connection at all.

## The synchronization row

For a shared band the top bar shows a status next to **Synchronize now**:

| You see | Meaning |
| --- | --- |
| Only on this computer | The band is not shared. |
| Not synchronized yet | Shared, but nothing has been exchanged yet. |
| Synchronizing… | An exchange is running. Large uploads show "Uploading 12 of 80 MB". |
| Up to date · last synchronized 03:39 PM | Everything you have is on the server and the other way round. |
| 3 changes pending | You have changes that will be sent at the next synchronization. |
| Offline – everything is saved on this computer. | No connection. Nothing is lost. |
| Offline – 2 changes pending. They are saved on this computer and will be sent later. | Same, with unsent changes. |
| 2 songs have different versions · **Review changes** | You and someone else changed the same thing. See [Review changes](11-review-changes.md). |
| Sign in again to server to synchronize | Your sign-in expired. Sign in again in Settings. |
| You no longer have access to the band library | The band leader removed you. Your copy stays. |

![Up to date](images/library-and-sync.png)

## Automatic synchronization

You normally do nothing. Centerstage synchronizes by itself:

- when you bring its window back into focus;
- about five minutes after you make changes, while changes are pending;

## Synchronize now

Choose **Synchronize now** in the top bar to start immediately, for example before you leave
home, or when a band member says they just changed something.

## Stop

While a synchronization runs a **Stop** button appears. Choose it if the connection is slow or
you must leave. You see "Stopped. Everything is saved; the next synchronization continues." Nothing
is lost and the next one picks up where it left off.

## Working offline

Everything except sharing, inviting, joining and synchronizing works offline, including the
teleprompter. Edit as usual. The status shows how many changes are pending; they are sent when
you are online again. If Centerstage closes or the computer loses power while you work, your
changes are still there at the next start.

## What gets synchronized

Songs, arrangements, pages, sets, shows, members, band settings and the files (PDFs and images).
Your **drafts** (unfinished pages) and your language and similar preferences stay on your computer.
Members' own versions are part of the band data and are synchronized.

## What happens when two people change the same thing

If different things were changed, both changes are simply combined. If the *same* thing was
changed in different ways, Centerstage keeps both versions and shows **Review changes**. It never
silently throws one away. See the next chapter.

## Troubleshooting

| Message | What to do |
| --- | --- |
| "Synchronizing stopped. Your data is safe on this computer; details are in Settings → Diagnostics." | Try **Synchronize now** later. If it repeats, open [Diagnostics](13-settings-account.md#diagnostics) and [report it](15-reporting-problems.md). |
| "Sign in again to … to synchronize" | Settings → Accounts for sharing → Sign in…. |
| "The server refused the upload (too large). Your changes are kept." | A file is too large for the server. Ask the server's administrator, or use smaller files. |
| "The band library on this computer cannot be written (disk full or blocked)" | Free disk space and retry. |
| "Another synchronization is running. Try again in a moment." | Wait a moment. |
| "This band library needs a newer version of Centerstage. You can read it but not change it." | Update Centerstage. |
| "The connection … is not secure (its certificate was refused). Nothing was sent." | Check the server address; ask your band leader. |
| "The band library on server was replaced by another one." | Nothing was uploaded. Ask your band leader before doing anything. |
