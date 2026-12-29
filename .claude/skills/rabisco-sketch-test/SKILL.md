---
name: rabisco-sketch-test
description: Guide a volunteer through a Rabisco photo search on Linux. Use this for a quick usability test comparing a 20-second sketch with the same sketch plus a few words. Collect ranks without seeing the volunteer's photos.
---

# Rabisco sketch test

Guide the volunteer in their language, one step at a time. They operate
Rabisco. Never request or inspect their files, photos, paths or search terms.
Only ask for the two positions and, optionally, what felt awkward.

## Set up

1. Check that [Rabisco](https://github.com/oyogi/rabisco) is installed on
   x86-64 Linux. Offer the [Flatpak guide](https://github.com/oyogi/rabisco/blob/main/docs/guide.md#install-and-update)
   if needed. Leave installation and folder selection to the volunteer.
2. Wait for the first scan to finish. Ask them to think of a photo they know
   is indexed in the selected folder and keep it out of sight.
3. Offer the optional [offline timer and scorecard](assets/test.html).
   The volunteer can save the HTML file and open it in a browser, or use
   their own timer and report the positions in chat.

## Run two searches

1. **Sketch.** Start with a blank canvas, no reference picture and no text.
   Ask them to draw the scene from memory for 20 seconds, then wait for
   the results to settle. Ask where the **exact photo** appears in the
   first ten results, counting left to right and then down.
2. **Sketch plus words.** Keep the folder, target and drawing unchanged.
   Ask them to add two or three words in their own language, then report
   the position again once results settle.
3. Accept each position as an integer from 1 to 10 or an explicit `miss`
   for a photo outside the first ten. Clarify missing or invalid values.
   If the target was unindexed or the folder or drawing changed, mark the
   attempt incomplete and offer to start over.

## Summarize

For two numeric positions, subtract the second from the first. A positive
difference means the photo moved up, a negative one means it moved down,
and zero means the rank stayed the same. Report the absolute number of places.

With one miss, say “entered the top ten” or “left the top ten”. With two,
say “outside the top ten both times”. Never assign a numeric rank to a miss.

Give one line the volunteer can choose to share.

```text
Rabisco | sketch 7 | sketch + words 2 | up 5 places
```

If they volunteered a difficulty, append just the relevant category
(installation, first scan, drawing or search). Omit identifying details.
Leave posting to the volunteer. Treat a single trial as individual feedback.
