# 5. Sets and shows

A **set** is an ordered list of songs, like a half of an evening. A **show** is a performance: an
ordered list of sets with a date and venue. A set can be in several shows; changing it changes it
everywhere.

Open **Sets & Shows** in the navigation.

## Create a set

1. In **Sets** choose **New set…**.
2. Enter **Name of the set**, then **Create set**.
3. The list shows Set, Songs, Duration and In shows. A badge says **Fits the stage** or **Does
   not fit the stage (pages …)**.

![A set with its songs](images/set.png)

## Add and arrange songs

1. Open the set (choose its name).
2. Choose **Add songs…**, search in **Search songs**, and choose **Add to the set** for each song.
   Songs are added at the end. A song may be in a set more than once.
3. Change the order with **Up** and **Down**, or drag a song with the mouse. The message says
   "Moved to position 3."
4. **Change…** on a song sets, for this set only: the **Arrangement** (default: "Follow the song's
   default"), the **Key in this set**, **BPM in this set** and a **Note**. Empty fields use the
   arrangement or song values.
5. **Remove** takes a song out of the set (the song itself stays in the library).

The total duration is shown as "Total: 21:28". Songs without a duration are counted: "+ songs
without length: 1".

**Rename…**, **Duplicate…** and **Delete set…** are available at the top of the set. Deleting
moves it to the trash and removes it from the shows that use it; undo or restoring it puts it
back there too.

## Create a show

1. In **Shows** choose **New show…**, enter a **Name of the show**, then **Create show**.
2. Open the show. Under **Show details** set **Date**, **Venue** and **Notes** (all optional), then
   **Save details**.
3. Under **Sets in this show** choose a set in **Set to add** and **Add set**. Use **Up**, **Down**
   and **Remove** to arrange.
4. Optionally give a set a **Label on stage**, for example "Encore". Without a label the stage
   shows the set's name.

![A show with its sets](images/show.png)

## Check a show for the stage

The stage will only load a show whose pages all fit. **Check for stage** tells you in advance:

- "Ready for the stage."
- "Ready for the stage. Notes: 2." The notes do not block, for example an empty set, an
  arrangement without pages, or a page with a local draft (the stage shows the library version).
- "The stage cannot load this show yet." The list names each page that does not fit; **Open
  pages** goes to them. Other causes: a missing page or file, or a voice the band does not have.

## Delete

**Delete show…** moves the show to the trash; its sets stay in the library.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| "Create a set first" | You need at least one set before you can add one to a show. |
| "Does not fit the stage" on a set or show | Open the pages named in **Check for stage** and fix them. |
| "It was changed elsewhere in the meantime" | A synchronization or undo changed it. The current version is shown; repeat your change. |
