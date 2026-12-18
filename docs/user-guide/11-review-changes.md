# 11. Review changes

When Centerstage cannot combine changes by itself it stops and asks you. **Nothing is lost**: both
versions are kept until you choose. Two situations lead here: different versions of the same
item, and many removals at once.

The synchronization row shows a **Review changes** button together with a message such as "1 song
has different versions" or "Many removals from the band wait for your decision". Choose it to open
the window "Review changes – band name".

## Different versions

This happens when you and a band member changed the same thing in different ways, for example both
renamed the same set while one of you was offline.

![Different versions](images/review-versions.png)

Each case shows:

- the kind of item (Song, Arrangement, Page, Set, Show, Member, Band) and its name;
- what differs ("What differs: name", "the whole item", "page 2");
- why: "Both of you changed the same value", "One of you removed it while the other changed it", or
  "Both of you moved it in the list";
- **Your version** (marked **In use now**) and **Their version** with who changed it and when.

Choose one of:

| Button | Result |
| --- | --- |
| **Keep mine** | Your version stays; it is sent to the others at the next synchronization. |
| **Keep theirs** | The other version is used. |
| **Keep both** | The other version is kept as a **copy** next to the original. You may give the copy a name in **Name for the copy (optional)**; without a name it gets the same name. |

After your choice you see "Decision saved." and "Sharing your decision with the band…". The other
computers receive the result at their next synchronization. If someone already decided on another
computer you see "“X” was already decided (maybe on another computer). The list is up to date now."

If **Keep theirs** would break something else (for example the other version removes a song that
a set still uses) Centerstage refuses and says so: choose another option.

If a case says "was removed in the meantime", restore the item from the [trash](12-trash-undo-export.md)
first and try again.

**Tip:** when in doubt choose **Keep both**. You can delete the copy later.

## Many removals

As a safety net, Centerstage stops when a synchronization would remove a large part of your
band at once, for example if someone deleted most of the songs by accident.

![Many removals](images/review-removals.png)

The window says "Member Rao removed 12 items from the band on … Centerstage stopped before removing
them here." and lists how many songs, arrangements and so on would be removed ("6 of 21") with some
names. Choose:

- **Accept the removal**: they go to your trash too and you can restore them from there.
- **Restore them**: they stay on your computer and are sent back to the band.

The decision is carried out at the next synchronization ("You accepted the removal. The next
synchronization carries it out.").

## When nothing is left to review

"Nothing to review. Everything is up to date." Close the window.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| "This choice would break other items" | A set or show still uses what would be removed. Choose another option. |
| "The other version cannot be used in this band." | The other computer has data this version cannot read. Choose **Keep mine** and ask them to update Centerstage. |
| "The decision could not be saved. Nothing was changed." | Try again; check [Diagnostics](13-settings-account.md#diagnostics) if it repeats. |
| The button is not there but you expected changes | Press **Synchronize now** first. |
