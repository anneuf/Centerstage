# 13. Settings, diagnostics, signing out and leaving a band

Open **Settings** in the navigation. It has these parts:

| Part | What it does |
| --- | --- |
| Language | The language of the program on this computer ([chapter 2](02-first-start.md#change-the-language)) |
| Library folder on this computer | Where Centerstage keeps its data |
| Version | The version of Centerstage |
| On this computer | Key notation for this computer |
| Band settings | Band name, key notation of the band, Voices, Sheets/PDFs |
| Accounts for sharing | Servers you are signed in to |
| Diagnostics | Technical details for finding problems |

## Accounts

**Accounts for sharing** lists each account as "name on server", with "Used by: band names" or
"Not used by a band yet". If the computer has no password store you see "You stay signed in only
until Centerstage closes."

### Sign out

1. Choose **Sign out** next to the account.
2. You see "Signed out of server. Everything stays on this computer; band names pause
   synchronizing until you sign in again."

Signing out removes Centerstage's access on this computer. The band, its content and your edits
stay. The synchronization row says "Sign in again to … to synchronize". Sign in again to resume;
nothing is lost.

To remove Centerstage's access completely, also remove Centerstage on the server's own
**Applications** page (**Withdraw access on server…** explains this).

## Remove a member from the band

Only the band leader. Open **Members**.

1. Choose **Remove…** next to the member.
2. Read "Remove “name” from the band?": they lose access to the band's songs on the server. They
   stay in the list as having left the band, and their own versions are kept. Nothing is deleted.
3. Choose **Remove from the band**.

The change reaches the band with the next synchronization. The removed person's computer then
says "You no longer have access to the band library"; their own copy of the band stays on that
computer.

## Leave a band

There is no "leave" button in the beta. To leave:

- Ask the band leader to mark you **Left the band** or **Remove…** you. Afterwards your computer
  keeps its copy but no longer synchronizes.
- To stop synchronizing yourself, **Sign out**. The copy stays.
- Deleting a band from your computer is not available yet. Your band leader keeps the shared
  library.

## Diagnostics

**Settings → Diagnostics** shows technical details that help to find problems. It contains no
passwords or access tokens. It lists:

- **App version** and **Data formats**;
- **Password store** (whether the computer's password store is in use) and the **Accounts**;
- a table of **Bands** with: Server, Band library, Last synchronized, Last attempt, Last problem,
  Pending changes and Setup step.

Choose **Refresh** to update it. When you [report a problem](15-reporting-problems.md) copy this
text. Look through it first: it names your user name, the server and your band's library name.
Remove anything you do not want to publish.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| "The password store of this computer could not be used." | Try again or restart the computer. |
| After signing out the band says "Sign in again" | That is expected. Sign in to resume. |
| I removed a member by mistake | Invite them again with **Send the invite again**. Their own versions were kept. |
