# Intuitiveness review

Review of PM3 Studio from the point of view of someone who has just bought a Proxmark3 Easy and has never used the client. Each finding is ranked by how often a beginner hits it and how badly it blocks them. Status says what changed and where.

## Ranked findings

| # | Finding | Impact | Status |
|---|---------|--------|--------|
| 1 | No way in for a beginner: the app opens on Device with no hint of what to do next, and terms like "autopwn", "trailer" or "gen1a" are never explained. | Blocks first use | Fixed: hands-on tutorial offered on first run, "Learn" in the sidebar, "What is this?" on ten sections and a 37-term glossary linked from the UI. |
| 2 | The MIFARE Classic editor showed everything at once: four key tables, hex with no offsets, actions in several places. | Confuses the most common task | Fixed: one toolbar, one sector strip, hex grid with offsets and ASCII, one access table with a plain-language summary. |
| 3 | Cloning was far from where the dump is made, with three methods shown as equals. | Wrong method, failed clones | Fixed: "Clone to another card" right after key recovery, one recommended method, disabled methods say why. |
| 4 | Forms that load a dump started empty, so beginners had to find a file path by hand. | Friction on every write or emulation | Fixed: the last dump read or opened is filled in, with a UID mismatch warning. |
| 5 | The dumps library was a flat list: no folders, no preview, no safe delete, names hard to change. | Library unusable past a few dozen dumps | Fixed: list, table and grid views, folders, tags, favourites, preview, rename, delete to the system trash with Undo, batch actions. |
| 6 | Simulate hid its only primary action until the form was valid, so a beginner saw an ID field and no button. | "What do I press?" | Fixed: "Start simulating" is always visible; while it cannot run, hovering it says why (fill in the ID, type a valid UID, connect the device). |
| 7 | Simulate led with a list of raw client commands (`lf awid brute`, `lf destron sim`), mixing brute force with simulation. | Command-first, intimidating | Fixed: the full list moved under "Advanced: every simulation", collapsed by default; each entry shows its description first and the command second. |
| 8 | Write confirmations printed full paths, hiding the part that matters. | Users confirm without reading | Fixed: file names in the dialog, full command on hover, and a plain statement that block 0 (UID) is overwritten. |
| 9 | There is no task-oriented home ("Read a card", "Copy a card", "Emulate a card"); the app opens on Device. | Beginners must learn the section model first | Pending. The tutorial covers this path today; a home with three task cards is the next step. |
| 10 | Commands and Console are command-first by nature. | Expected for advanced users | Kept as is: they are the advanced layer, and the palette (Ctrl K) already searches by plain description. |

## Principles applied

- One primary action per view, always visible; disabled controls explain why on hover.
- Plain words first, the client command second (in monospace, muted).
- Advanced and rarely used options sit behind a collapsed "Advanced" header.
- Empty states say what to do next.
- The same words everywhere: "dump" (volcado), "clone" (clonar), "simulate" (simular), "key" (clave).

## Screens reviewed

E2E captures (`PM3STUDIO_E2E=1`) in the three themes and both languages for Device, Simulate, Dumps, MIFARE Classic and Learn, before and after each change.
