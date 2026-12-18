# 9. Sharing a band, inviting and joining

Sharing puts your band on a **server** so that every member can have the same songs, sets and
shows on their own computer. Centerstage never shows you the technical details; you sign in, press
**Share this band…**, and later invite people.

**Which server?** The beta uses the public server `https://git.neuf.wtf`. Your band leader or the
beta team gives you an account there. GitHub (`github.com`) is also supported. Ask your band
leader which one your band uses. You sign in through your web browser; Centerstage never sees
your password.

> **Privacy:** the band's songs and files are stored on the server, with whoever runs it. They are
> not encrypted there. Only share material the band is allowed to put on that server.

## Sign in to a server

You need to sign in once per server and account. The easiest way is **Settings → Accounts for
sharing → Sign in…**. You are also asked to sign in when you share or join.

### Sign in with the browser (git.neuf.wtf and similar servers)

1. In **Settings**, under **Accounts for sharing**, choose **Sign in…**.
2. The server `git.neuf.wtf` is preselected under **Server**. For your own server choose **Our
   own server** and enter its **Server address**. (A **Client ID** from the server's administrator
   is needed there; the dialog has a **Copy text** button with a message to send them.)
3. Choose **Sign in with the browser**.
4. Your browser opens. Sign in to the server there and allow Centerstage access.
5. Return to Centerstage. It waits up to 5 minutes.

**What you should see:** "Signed in to git.neuf.wtf as your-user-name."

**Wrong account?** If your browser is already signed in as someone else, choose **Copy sign-in
link** while Centerstage waits and paste the link into another browser or a private window. If you
change your mind choose **Cancel sign-in** ("Sign-in cancelled.").

The sign-in lasts about 30 days on `git.neuf.wtf`; after that Centerstage asks you to sign in
again and your band is kept as it is.

### Sign in with GitHub

1. Choose **Sign in…** and pick GitHub.
2. Choose **Get a code from GitHub**. Centerstage shows a short code, for example `WDJB-MJHT`.
3. Choose **Copy code and open GitHub**. The code is copied and GitHub's page opens in your
   browser.
4. Paste the code on that page and allow access.
5. Return to Centerstage. If GitHub says you are done but nothing happens, wait a moment; the code
   works for about 15 minutes ("The code works for another 13:59") and Centerstage keeps trying.

Only enter a code that Centerstage is showing you right now.

A band leader on GitHub must also **Install the app** once on their GitHub account so that
Centerstage may create the band's library there (**Settings** shows **Install the app** and
**Manage app access**). Members only sign in.

### Other ways to sign in

Under **Other ways to sign in** you can paste an *access token* created on the server's website
instead. Use it only if the browser sign-in does not work; the dialog lists the permissions to
tick.

## Share a band

Do this as the band leader, once per band.

1. Open the band and go to **Settings**. Under "Share with your band", choose **Share this band…**.
2. In "Share “band name”" choose **Share with this account**, or sign in first ("Sign in to the
   server your band will use").
3. Read the note about where the data is stored. Drafts that are not finished stay on your
   computer.
4. Choose **Share now**.
5. Centerstage shows its progress: Account checked, Name for the band library chosen, Private
   band library created, Protection against overwriting set up, You are in the band as its
   administrator, Songs and files uploaded, Band library downloaded, Done.

**What you should see:** "“Band” is shared. Invite your band members on the Members page." and, in
the top bar, "Up to date · last synchronized …". The band stays linked after you restart.

If something goes wrong or you press **Stop**, sharing continues where it stopped next time
(**Continue sharing**), or you can **Cancel sharing**; the band stays on your computer unchanged.

If the server shows "not protected": some servers (for example a free GitHub account for private
libraries) cannot protect against overwriting. Centerstage then watches for unexpected changes
itself.

## Invite a member

A member is invited with a link and a short code. You can invite someone who already has an
account on the server, or tell them to create one first.

1. Open **Members**. If the band is not shared yet you see "Share this band first to invite
   members."
2. Choose **Invite a member…** (or **Invite…** next to an existing member).
3. Enter **Name in the band** and **Their user name** on the server. If they have no account yet
   they can create a free one on the server first.
4. Choose **Check**. Centerstage asks the server and shows "Name (user name) on server. Is that
   them?"
5. Choose **Yes, invite them**. (If the server cannot find the account you can still choose
   **Invite anyway**, but only if you are sure.)
6. Centerstage shows a message to send, for example in your band chat: "Hi …, join “Band” in
   Centerstage: open Centerstage, choose “Join a band…” and paste this whole message." with the
   **Link** and a **Short code**. Use **Copy message**, **Copy link** or **Copy code**.

**What you should see:** the member is listed as invited, and the note "The new member reaches the
band with the next synchronization."

Use **Send the invite again** if they lose the message. With GitHub the person must also accept
the invitation on GitHub ("Invitation sent, not accepted yet"); you can **Invite again** if it
expired.

## Join a band

Do this as a member who received an invitation.

1. Install Centerstage and start it.
2. Choose **Join a band…** (top bar, or on the welcome screen).
3. Paste the **whole message** you received (or just the link) into **Invitation** and choose
   **Read invitation**.
4. Check the facts shown: **Band**, **Invited by**, **Server**, **For the account**. Join only if
   your band leader sent it.
5. If you are not signed in, choose **Sign in** to the server with the account named in the
   invitation. Centerstage can then also show who owns the library and warns if it is public.
6. Choose **Join with this account**, then **Join “Band”**.
7. If asked "Who are you in “Band”?" choose your name, or **I am new in the band**.

**What you should see:** a progress list, then "Welcome to “Band”! The band is now on this
computer." with **Open the band**. Songs, sets and shows match your band leader's.

### Joining with only the short code

If you only have the short code, paste it into **Invitation**, sign in to the band's server, then
choose **Find the band**. On GitHub a short code finds nothing until you have accepted the
invitation: paste the whole invitation link instead.

### Large libraries and interruptions

A very large library asks "Large download … Continue?" before it starts. You can **Stop** at any
time. When you reopen Centerstage it says "Joining this band stopped earlier. It continues where
it stopped." Choose **Continue joining**, or **Discard…** to remove the partial download from
this computer only.

## Troubleshooting

| Message | What it means and what to do |
| --- | --- |
| "This is not a valid invitation." | Copy the whole message again, or ask for a new one. |
| "This invitation is for X, you are signed in as Y." | Sign in with the invited account. |
| "No band with this code was found for your account." | You are signed in with another account, or the invitation was not accepted yet. Ask for the whole message. |
| "This invitation needs a newer version of Centerstage." | Update Centerstage. |
| "Your invitation to this band library has expired." | Ask the band leader to invite you again. |
| "This band library is public" | Join only if you are sure; a band's library should be private. |
| "The server does not show you this band library." | Wrong account, wrong link or not invited. |
| "The server created a public band library, so nothing was uploaded." | The server does not allow private libraries. Ask its administrator. |
| "This name is already taken" / "No free name … was found" | Rename the band and try again. |
| "Signing in did not work" / "The browser did not come back within 5 minutes" | Try again. Check you allowed access in the browser. |
| "The server has an older permission for Centerstage." | In the server's **Applications** page remove Centerstage, then sign in again. |
| "No connection to server" | Check your network. Nothing is lost; it continues where it stopped. |
| "The connection … is not secure (its certificate was refused)" | Nothing was sent. Do not continue unless your band leader confirms the server. |
