# Retrace

**See everywhere you have been in GTA VI, drawn on the game's own map, and watch it play back.** It is the Hero's Path of
Zelda, for Jason and Lucia.

![Animation: the route appears on the map, then a small Lucia and a small Jason replay it in turn](docs/replay.gif)

*Drawn outside the game by the mod's own code, on a made-up map. In the game, it is on the real map.*

## What it does

- **Records your route while you play** story mode, on foot, by car, by boat or in the air.
- **Draws it on the pause menu's map** when you press a button. It stays hidden the rest of the time.
- **Replays it** in the order you played it, with a small figure walking the line.
- **Tells Jason from Lucia.** Jason is blue, Lucia is peach, and each has their own figure.

![The figures and the effects: Lucia on foot, Jason in a vehicle, the part already replayed, a character switch, a death, a respawn](docs/effects.png)

- What is left to replay is bright. What has been replayed is see-through.
- When a character dies, the figure blinks red and breaks in two. A teleport or a respawn shows rings.
- When you switch characters, one leaves and the other comes.

## How to use it

Open the map. The hint at the bottom of the screen shows the button.

| Button | What it does |
|---|---|
| Y on a controller (Triangle), or T on the keyboard | Shows the whole route, then plays or pauses it. Once the replay is over, hides it |
| Hold it during the replay | Faster, by small steps then bigger ones. The speed shows on screen: let go at the one you want, it stays |
| Hold it the rest of the time | Hides the route |
| Hold X on a controller (Square), or G on the keyboard, during the replay | Slower, down to the speed of the game |

A circle around a button means that it is to be held. It fills up to the next step.

On a controller, X is kept from the game only while the replay runs. When it is paused or over, X places a marker as usual.

The words on the map are in French when the game is in French, and in English in any other language.

## Requirements

- GTA VI 1.0.2.1 with VODKA 0.8 or 0.9 (0.9 needs Retrace 0.10.2 or later). On any other version of the game, nothing is drawn.
- ViceHook 0.9.0 for the recorder, and VISE 0.9.5 or later for the map.
- An Xbox controller or a compatible one, or a keyboard. A PlayStation controller must show up as an Xbox one (Steam, DS4Windows).

## Install

Download the zip from the [releases](https://github.com/JGtm/Retrace/releases). With the game closed:

1. Copy the zip's `mods` and `plugins` folders next to `vodka.exe`. They add `mods\Retrace.asi` and `plugins\RetraceMap.asi`.
2. In `vise.ini`, add `overlay_init_delay_ms = 0`. Without it, the words on the map are not in the game's font. If the game
   hangs when it starts, remove that line.

There is nothing else to set. To remove the mod, delete those two files.

Your route is saved in `Retrace.trk`, next to `Retrace.asi`: in `mods` with this install. Delete that file to start again from
nothing.

If something goes wrong, look for `[Retrace]` in `mods\ViceHook.log` and `[RetraceMap]` in `vise.log`. The logs are in French.

## Settings

Optional. Copy `optional\ReglagesMods.ini` from the zip to the `mods` folder and edit it with a text editor. If you already
have that file, add the lines to it instead. The mod reads it again within 2 seconds. The names are in French: the mod was
first called Trajet.

| Setting | Default | What it does |
|---|---|---|
| `trajet_actif` | 1 | 0 stops recording |
| `trajet_trace` | 1 | 0 never shows anything on the map |
| `trajet_personnage_joue` | 0 | 0 shows both characters, 1 only the one you are playing |
| `trajet_animation` | 0 | 1 starts the replay as soon as the route is shown |
| `trajet_vitesse` | 0 | How many times faster than in the game. 0 fits the whole route in 45 seconds at most |
| `trajet_tolerance_pied`, `trajet_tolerance_vehicule` | 1 and 2.5 | How far the line may be from your real path, in metres, on foot and in a vehicle |

## Known limits

- There is one route for all your saves. If you load an older save, what you did since then stays on the map.
- A taxi ride or a move made by a mission looks like a teleport.
- A jump of less than 15 m on foot, or 50 m in a vehicle, is joined by a straight line.
- Points recorded before version 0.5.0 of the recorder do not say who was played. They are drawn in blue.
- `trajet_carte = 1` puts pink dots on the map. It is an old experiment, off by default.

## How it works

| Folder | Installed as | Role |
|---|---|---|
| `enregistreur/` | `mods\Retrace.asi` (ViceHook) | The recorder. Writes the route every 10 seconds, and at each break |
| `carte/` | `plugins\RetraceMap.asi` (VISE) | Draws and replays the route on the map |
| `commun/` | | Shared code: calls to the game, settings |
| `verif/` | | Loads the recorder outside the game, to test it before installing |
| `menu/` | | The optional settings file, in English and in French |

- **A point when the path bends, not when time passes.** A straight road at 300 km/h takes a point every 250 m, a hairpin
  takes many. In a simulated hour of play: 1,253 points, 14 KB, and never more than 2.5 m from the real path.
- **Breaks.** Fast travel, a loading screen, a character switch or a death cuts the line, so no straight line crosses the map.
- **Crossings.** All the dark edges are drawn under all the lines, and the see-through part is drawn once at each place.
  Above 20,000 shapes in a frame the edge is left out, to keep the game smooth.
- **Placed on the map.** Each point is drawn at its real altitude. The view of the map is read from the game's memory.
- **File format.** Described at the top of `enregistreur/src/track.rs`: a 32-byte header, then 14 bytes per point.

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
