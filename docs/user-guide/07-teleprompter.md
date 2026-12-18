# 7. The teleprompter on your computer

The teleprompter window shows a show page by page, the way the stage display would. In the beta
you can use it on your own computer to rehearse or to perform from a laptop. It needs no network.

## Start a show

1. Open **Sets & Shows** and then the show.
2. Optionally choose **as** Band or a member (see [Members](06-members.md)).
3. Choose **Start teleprompter**. If the show does not fit the stage, it will not open; run
   **Check for stage** and fix the listed pages first.

**What you should see:** a separate window, on the first page of the show, with the message
"“Show” is open. The first Next starts it." The status reads "Show · ready".

You can also choose **Teleprompter** in the top bar to reopen the window on whatever it showed
last. With no show open it says "No show is open" and lists your shows with **Open**.

![The teleprompter window](images/teleprompter.png)

If a show is already open and you start another one, Centerstage asks whether to replace it
("Replace the show in the teleprompter?"). For the same show you choose **Continue where it is**
or **Start from the first page**.

## Move through the show

| Action | Keys | Button |
| --- | --- | --- |
| Next page | Page Down or Right arrow | **Page ▶** |
| Previous page | Page Up or Left arrow | **◀ Page** |
| Next song | hold Page Down or Right arrow for about 0.6 seconds | **Song ▶▶** |
| Previous song | hold Page Up or Left arrow for about 0.6 seconds | **◀◀ Song** |
| Pause / resume | | **Pause** / **Resume** |
| Blackout | | **Blackout** / **Screen on** |
| Fullscreen | F11 (Esc leaves) | **Fullscreen** |

The first **Next** starts the show on page 1. There is no wrap-around: at the first or last page
a short hint says "First page of the show" or "Last page of the show". While **paused**, pages do
not move. During a **blackout** the screen is dark and a step only turns the screen on again.

The right-hand column of the stage layout shows the songs of the current set, with the current
song highlighted, a clock, and the page, key and tempo.

### Jump to a song or start a set

Choose **Songs…** to see the show's sets and songs with the current one marked. Choose a song to
show its first page, or **Start this set** to start the set from its first song.

## Ending the show

- **End show…** (running or paused) asks first. A "Show ended" box then covers the dimmed last
  page. The keys cannot end a show by accident.
- **Close show…** makes the teleprompter forget the show and its position. The show stays in
  the library.

## The position is never lost

Every step is saved before it is shown. If you close the window, quit Centerstage, or the power
fails, the next start returns to the same show and page.

## If the library changed

If someone edits the show or its songs while it is open, the teleprompter never jumps by itself.
A banner says "A newer version of “Show” is in the library." with **Load the new version** (the
position is kept where possible, otherwise it moves to the nearest page) or **Not now**. If the
show was deleted or no longer fits the stage, the open version keeps running and says so. Missing
or damaged files show a placeholder page; **Details** lists them.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| "Cannot be opened in the teleprompter" | The show does not pass the stage check. Use **Check for stage**. |
| "Not possible right now" | The step is not allowed, for example while paused or during a blackout. |
| "The last show could not be restored" | Its saved copy is missing or damaged. Nothing was changed. Open the show again. |
| Keys do nothing | Click inside the teleprompter window so it has the focus. |
