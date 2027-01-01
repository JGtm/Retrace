# Retrace

![Retrace: everywhere you have been, replayed on the map](docs/poster.jpg)

**I wanted GTA VI's map to remember where I've been, like the Hero's Path in Zelda.** So now it does, and it plays the whole
trip back. Story mode only, no game files modified. Made with AI help.

![In the game: a small car, then Lucia on foot, go over her route on the map. What has been replayed turns see-through](docs/replay.gif)

*The replay, in the game.*

## What it does

- **Records your route while you play** story mode, on foot, by car, by boat or in the air.
- **Draws it on the pause menu's map** when you press a button. It stays hidden the rest of the time.
- **Replays it** in the order you played it, with a small figure walking the line, or in the vehicle you were in: a sedan,
  an SUV, a pickup, a bus, a motorcycle, a motocross, a boat, a helicopter... There are 22 of them.
- **Each story has its own route.** Start a New Game and it begins on a blank map. Load a save of the other story, and its route is back.
- **Tells Jason from Lucia.** Jason is blue, Lucia is peach, and each has their own figure.
- **Shows all of it, or only what is recent.** A setting keeps the last hours of play, or the current session. Nothing is erased.

![In the game, zoomed out: the routes of Jason, in blue, and Lucia, in peach, from Port Gellhorn to Vice City](docs/map.jpg)

*In the game, zoomed out: Jason in blue, Lucia in peach.*

![The figures and the effects: Lucia on foot, Jason on a motorcycle, the part already replayed, a character switch, a death, a respawn](docs/effects.png)

![The 22 vehicles: sedan, sports car, SUV, pickup, off-roader, buggy, van, truck, bus, police car, golf cart, motorcycle, motocross, quad, bicycle, boat, jet ski, airboat, kayak, helicopter, plane, train](docs/vehicles.png)

- What is left to replay is bright. What has been replayed is see-through.
- When a character dies, the figure blinks red and breaks in two. A teleport or a respawn shows rings.
- When you switch characters, one leaves and the other comes.

## How to use it

Open the map. The hint above the game's own, at the bottom right, shows the button.

| Button | What it does |
|---|---|
| Hold Y on a controller (Triangle), or T on the keyboard | Shows the whole route. Hold it again to play it, and once the replay is over, to hide it |
| Press it during the replay | Pauses. Hold it to go on |
| Hold it during the replay | Faster, by small steps then bigger ones. The speed shows on screen: let go at the one you want, it stays |
| Hold X on a controller (Square), or G on the keyboard, during the replay | Slower, down to the speed of the game |

A circle around a button means that it is to be held. It fills up to the next step. Closing the map hides the route at any time.

On a controller, a short press of Y still goes to the game, which uses it on some missions to take your partner along. The game
gets it when you let go. During the replay, Y and X are for the replay only. When it is paused or over, X places a marker as usual.

The words on the map are in French when the game is in French, and in English in any other language.

## Requirements

- GTA VI 1.0.2.1 with Tequila (played with 1.1.0, native engine) or VODKA 0.8 or 0.9 (0.9 needs Retrace 0.10.2 or later). On
  any other version of the game, nothing is drawn.
- ViceHook 0.9.0 for the recorder, and VISE 0.9.5 or later for the map.
- An Xbox controller or a compatible one, or a keyboard. A PlayStation controller must show up as an Xbox one (Steam, DS4Windows).

## Install

Download the zip from the [releases](https://github.com/JGtm/Retrace/releases). With the game closed:

1. Copy the zip's `mods` and `plugins` folders next to `tequila.exe` or `vodka.exe`. They add `mods\Retrace.asi` and
   `plugins\RetraceMap.asi`. Both are needed. Using VISE without a separate ViceHook? Put `Retrace.asi` in `plugins` too, not in `mods`.
2. In `vise.ini`, add `overlay_init_delay_ms = 0`. Without it, the words on the map are not in the game's font. If the game
   hangs when it starts, remove that line.

There is nothing else to set. To remove the mod, delete those two files.

To update, copy the two folders again and replace both files: they go together. From a version before 0.12, your route is
converted the first time you play, and the old file is kept next to it as `Retrace.v2.trk`. If you moved `Retrace.asi` to
`plugins`, replace it there, and do not leave a second one in `mods`.

Your route is saved in `Retrace.trk`, next to `Retrace.asi`: in `mods` with this install. Every other story you begin has a
file of its own there, `Retrace-` and eight characters. With the game closed, delete a file to start that route again from
nothing. To see only what you did lately and keep the rest, use `trajet_periode` below.

When no save of such a story is left, erased or written over, its file goes to the `Retrace-set-aside` folder beside it. Put one of
these saves back, and the route comes back too. After 30 days there, the file is erased. `Retrace.trk` and the route of the
story you are playing are never touched. Saving never makes a new file: all the saves of a story share one.

To tell the stories apart, Retrace puts a mark of 15 characters in your saves, through VISE. The game ignores it, and so it
does if you remove the mod.

If something goes wrong, look for `[Retrace]` in `mods\ViceHook.log` and `[RetraceMap]` in `vise.log`. The logs are in French.

### Linux

This is for the Windows version of the game under Proton or Wine. **It has not been tried in the game on Linux yet**: reports are welcome.

- Install as above. VISE also needs `xinput1_4=n,b` in `WINEDLLOVERRIDES`: see its Linux guide.
- Under Proton, VISE does not always draw. When it has not drawn anything for 10 seconds, Retrace draws with Vulkan by itself.
  The words are then in a plain font.
- `vise.log` says so: look for `[RetraceMap]` and `Vulkan`. Please send these lines with a report.
- `RETRACE_VULKAN=0` in the environment turns this off, if the game crashes or flickers.
- The native Linux version of VISE (`LD_PRELOAD`) is not supported.

## Settings

Optional. The width of the line and the part of the route shown can be changed in the game with Native Settings 0.2.2 or
later: open its `NativeSettings.xml` with a text editor, and paste the content of `optional\NativeSettings-retrace.en.xml`
from the zip inside a `<tab>` of type `custom`. If there is none, add `<tab type="custom" label="Mods">` and `</tab>` around
it, just above `</native-settings>`.

For all the settings, copy `optional\ReglagesMods.ini` from the zip to the folder of `Retrace.asi` and edit it with a text
editor. If you already have that file, add the lines to it instead. The mod reads it again within 2 seconds. The names are in
French: the mod was first called Trajet. If there is a `ReglagesMods.ini` in both `mods` and `plugins`, the map takes the one in
`plugins` first, where Native Settings writes.

| Setting | Default | What it does |
|---|---|---|
| `trajet_actif` | 1 | 0 stops recording |
| `trajet_trace` | 1 | 0 never shows anything on the map |
| `trajet_personnage_joue` | 0 | 0 shows both characters, 1 only the one you are playing |
| `trajet_epaisseur` | 1 | Width of the line, from 0.5 (half) to 2 (double) |
| `trajet_periode` | `tout` | Part of the route shown and replayed: `tout` (everything), `session` (since the game was started), or a number: the last hours of play |
| `trajet_animation` | 0 | 1 starts the replay as soon as the route is shown |
| `trajet_vitesse` | 0 | How many times faster than in the game. 0 fits the whole route in 45 seconds at most |
| `trajet_tolerance_pied`, `trajet_tolerance_vehicule` | 1 and 2.5 | How far the line may be from your real path, in metres, on foot and in a vehicle |

## Known limits

- If you load an older save of the same story, what you did since then stays on the map.
- **One route per story has not been tried in the game with a New Game yet**, only in test programs: reports are welcome.
- Saves made before Retrace 0.16.0 all share the route there was. What was already mixed cannot be sorted out.
- After updating, load your save once and save again before you start a New Game. Otherwise the new story may go on with the
  old route.
- If you keep saves in several folders and switch between them in the VODKA launcher, play once in each with Retrace 0.17.0 or
  later. A folder it has never seen does not count, and its routes could be erased after 30 days aside.
- A new story is recognised about 15 seconds after it begins, by its prologue. Nothing is lost meanwhile. Starting over during
  the prologue goes on with the same route.
- A taxi ride or a move made by a mission looks like a teleport.
- A jump of less than 15 m on foot, or 50 m in a vehicle, is joined by a straight line.
- What was recorded before Retrace 0.12.0 does not say which vehicle it was. It shows as a car, a motorcycle, a boat or a plane.
- Points recorded before version 0.5.0 of the recorder do not say who was played. They are drawn in blue.
- The line stops at the edge of the game's buttons on the map. Their size was measured in French and in English: in another
  language, it may stop a little too early or too late.
- `trajet_carte = 1` puts pink dots on the map. It is an old experiment, off by default.

## How it works

| Folder | Installed as | Role |
|---|---|---|
| `enregistreur/` | `mods\Retrace.asi` (ViceHook) | The recorder. Writes the route every 10 seconds, and at each break |
| `carte/` | `plugins\RetraceMap.asi` (VISE) | Draws and replays the route on the map |
| `commun/` | | Shared code: calls to the game, settings |
| `verif/` | | Loads the recorder outside the game, to test it before installing |
| `menu/` | | The optional settings file and the line for Native Settings, in English and in French |

- **A point when the path bends, not when time passes.** A straight road at 300 km/h takes a point every 250 m, a hairpin
  takes many. In a simulated hour of play: 1,253 points, 28 KB, and never more than 2.5 m from the real path.
- **Breaks.** Fast travel, a loading screen, a character switch or a death cuts the line, so no straight line crosses the map.
- **Crossings.** All the dark edges are drawn under all the lines, and the see-through part is drawn once at each place.
  Above 20,000 shapes in a frame the edge is left out, to keep the game smooth.
- **Placed on the map.** Each point is drawn at its real altitude. The view of the map is read from the game's memory.
- **Vulkan, on Linux.** Proton turns the game's Direct3D 12 into Vulkan. Retrace takes the image just before it is shown
  (`carte/src/vulkan`). A test plays the part of the game and checks the pixels. On Windows nothing of this is used.
- **Stories.** VISE keeps the mark in each save (`carte/src/histoire.rs`). The recorder asks the map which story it is, and
  holds its points back after a loading screen until it knows. In doubt, the route goes on in the same file.
- **Tidying up.** Once per game, the map looks for these marks in the saves on the disk (`carte/src/rangement.rs`). If one save
  cannot be read, or none has the mark of the story being played, nothing moves. The same goes for another folder of saves
  used before that is no longer there: its path is kept in `Retrace-set-aside`.
- **File format.** Described at the top of `enregistreur/src/track.rs`: a 32-byte header, then 23 bytes per point.

## Build

Rust (target `x86_64-pc-windows-msvc`) and the Visual Studio C++ Build Tools.

```powershell
cargo test --release
.\package.ps1
```

`package.ps1` builds the mod and makes the zip.

## Licence

MIT. The maths of the map's view come from Leonida-Map-Tracker, and the measurements of the game's interface come from VISE:
see `LICENCES-TIERCES.md`. There is no file from the game in this repository. Fan-made, not affiliated with
Rockstar Games or Take-Two Interactive.
