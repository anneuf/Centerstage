# 1. Installing

Centerstage for Windows is a normal installer program. The beta was tested on Windows 11.
It works offline; it only uses the internet when you share or synchronize a band.

## Install

1. Download `Centerstage_0.1.0-beta.1_x64-setup.exe` from
   <https://github.com/anneuf/Centerstage/releases> (under **Assets**), together with
   `SHA256SUMS.txt`.
2. Optional but recommended: check the download. In PowerShell run
   `Get-FileHash .\Centerstage_0.1.0-beta.1_x64-setup.exe -Algorithm SHA256` and compare the
   result with the line for this file in `SHA256SUMS.txt`.
3. Double-click the file. Windows may show a blue **SmartScreen** window, see below.
4. Follow the installer's steps. Centerstage installs for your own Windows user; you do not need
   administrator rights. The first installation needs an internet connection: if the Microsoft
   WebView2 runtime is missing on your computer, the installer downloads it.
5. Start **Centerstage** from the Start menu.

**What you should see:** a window titled "Centerstage". With no band yet it shows
"Welcome to Centerstage" (see [First start](02-first-start.md)).

## The SmartScreen warning

The beta installer is **not signed** with a certificate that Windows already trusts, so Windows
shows **"Windows protected your PC"**. This is expected for this beta.

If you downloaded the installer from the link above and the checksum matches:

1. Choose **More info**.
2. Choose **Run anyway**.

If you are not sure where the file came from, do not run it.

## Update to a newer beta

Close Centerstage, then run the newer installer. It installs over the old version and keeps your
bands and their content.

## Uninstall

Use **Settings → Apps → Installed apps** in Windows. Your bands are kept in the folder
`%APPDATA%\de.centerstage.desktop` (shown in Centerstage under **Settings → Library folder on
this computer**). If your organization uses roaming profiles, Windows may synchronize this folder.

The uninstaller offers **Delete the application data**. Leave it **unticked** to keep your
bands. Tick it only if you want to remove everything from this computer.

## One window per computer user

Centerstage runs once per Windows user. If you start it a second time you see "Centerstage is
already running" and the second start ends. Switch to the window that is already open.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| The installer will not start | Right-click the file, choose **Properties**, tick **Unblock** if shown, then try again. |
| "Windows protected your PC" | See above. Only continue if you trust the source. |
| Centerstage will not open | Restart the computer and try again. If it still fails, [report the problem](15-reporting-problems.md). |
| "Centerstage is already running" | It is open already, perhaps minimized. Check the taskbar. |
