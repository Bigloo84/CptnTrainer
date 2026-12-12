<div align="center">

[🇬🇧 English](README.md) | [🇹🇷 Türkçe](README.tr.md)

# CptnTrainer

**A standalone in-game trainer for Windows.**

Inject, press `F4`, `INSERT`, or `RB + A` on a controller and control the game from a full in-game menu.

![Platform](https://img.shields.io/badge/platform-Windows-0078D6?style=flat-square&logo=windows&logoColor=white)
![Stars](https://img.shields.io/github/stars/CptnMathh/CptnTrainer?style=flat-square)
![Issues](https://img.shields.io/github/issues/CptnMathh/CptnTrainer?style=flat-square)

If this project helps you, please consider leaving a star. It keeps the work going.

Discord : [https://discord.gg/YJQW9bHbxh](https://discord.gg/3skm5dxXZq)

# DEMO

**[▶ See Trainer in interactive online demo](https://cptnmathh.github.io/CptnTrainer/)**

You can preview all the menu here, sorry it's doesnt give money in real life... WIP

</div>

# PROJECT IS NOW OPEN SOURCES, MAKE IT TOGETHER !!
> [!WARNING]
> For all merge request keep in mind : 
> Optimized, security about crash, working for all port, menu nav still organised and keep this logic : useful first, useless under, (don't forget [WIP] tag if need it, translate for all language)
> Explaine what is in your merge request, and how, more easy for me to understand fast what you done
---

## Table of Contents

- [Overview](#overview)
- [Usage](#usage)
- [Controller support](#controller-support)
- [Features](#features)
  - [Menu](#menu)
  - [Player](#player)
  - [NPC](#npc)
  - [Weapon](#weapon)
  - [Vehicle](#vehicle)
  - [Teleport](#teleport)
  - [World](#world)
  - [Overlay Panels](#overlay-panels)
  - [Injector](#injector)
- [Status](#status)
- [Feedback](#feedback)

---

## Overview

CptnTrainer is a standalone injector that loads a trainer DLL into a running `.exe` and opens a full menu directly inside the game.

- No game files to modify.
- No game folder touched.
- No traditional installation required.
- Settings, saved positions and logs stored separately.
- Menu languages: **English, French, Spanish, Turkish, Simplified Chinese and Traditional Chinese**. Untranslated or newly added strings fall back to English.

---

## Usage

0. Put `CptnTrainer-Injector.exe` and `CptnTrainer.dll` in the same folder — any folder, they just have to stay together. The injector is a plain injector: it reads the DLL sitting next to it, nothing is embedded inside it.
1. Run `CptnTrainer-Injector.exe`.
2. Select the running game process using the arrow keys.
3. Press `Enter` to inject `CptnTrainer.dll`.
4. Open the in-game menu:

| Device | Input |
|---|---|
| Keyboard | `F4` or `Insert` |
| Gamepad | `RB + A` |

> [!NOTE]
> All files written by the trainer (settings, saved positions, logs) are stored in:
>
> `%LOCALAPPDATA%\victory\CptnTrainer\`
>
> Settings live in `CptnTrainer-Setting.toml` — a structured, hand-editable TOML file with typed values and sections. Writes are atomic (a crash mid-save can never truncate it), a corrupted file is set aside as a backup instead of being lost, and flat `key=value` files from older versions migrate automatically on first launch — nothing is lost.

---

## Controller support

**Automatic** (the default): the first input decides. An XInput pad — Xbox controllers and anything emulating one (Steam Input, DS4Windows) — keeps the game on XInput; a pad XInput cannot see — PlayStation **DualSense**, DualShock 4, Switch Pro, over Bluetooth or USB, **no Steam Input or DS4Windows required** — is detected at its first touch and the backend switch is remembered between sessions. Keyboard and mouse players are never charged for the detection: while no pad answers it idles at one scan a second.

`Settings → Pad input` can still force a backend, live, no re-injection needed:

| Choice | What it does |
|---|---|
| **Automatic** | The detection above. |
| **DualSens Controller** | Both backends merged: XInput pads keep their correct XInput mapping, the other HID pads answer through Windows.Gaming.Input. |
| **Xbox Controller** | XInput only. |

- Inside the menu everything works with the pad: navigation, `RB + A` to open/close, right-stick click to star favourites, stick scrolling with proper deadzones.
- Plugging the controller in after injection is fine — pads are re-detected continuously.

---

## Features

### Menu

A reorganized menu designed around frequently used features:

**Favourites → Player → Vehicle → NPC → Weapon → Teleport → World → Weather & Time → Fun → Misc → Settings**

Navigation, every way you like:

- **Keyboard** — arrow keys, Enter, Backspace and Delete.
- **Gamepad** — D-pad and A/B, `Y` for favourites, `RB + A` to open/close.
- **Mouse** — full support: hover, click, wheel scrolling, sliders. Clicks meant for your other windows pass through normally — the trainer never traps your cursor.

Built-in tools:

- **Search** — `Ctrl+F` searches every cheat, vehicle, weapon and place from anywhere.
- **Favourites** — star any row with `F3`, `F`, the pad's `Y` or a middle mouse click: it leads its page and lands in the Favourites page, kept across sessions.
- **Three layouts** — the classic list, the icon-rail style made for the pad, and the PC panel (columns, sliders, mouse-first).
- **Deep customization** — colour themes, menu size, row density, opacity, banner, toggle style, and a picture-size slider (50–300%) with a live preview.
- **High-definition pictures** — vehicles, weapons, NPC portraits and animals rendered from full-resolution sources, sharp even at large sizes.
- **Six languages** — menu translations for English, French, Spanish, Turkish, Simplified Chinese and Traditional Chinese; untranslated or newly added strings fall back to English. Icons never change with the language.
- While the menu is open, only the menu's inputs are captured — clicks and keys meant for other applications keep working.

### Player

- **God Mode** — prevent player damage.
- **Heal & Armour** — restore health and armour.
- **Invisible** — hide the player model and prevent NPC reactions.
- **Noiseless** — make NPCs completely ignore the player.
- **No Ragdoll** — prevent ragdoll effects.
- **Unlimited Stamina**.
- **Wanted Level** — control the wanted level.
- **Character Attributes** — edit Lucia and Jason's attributes:
  - Max Health
  - Max Stamina
  - Max Focus
  - Values from 0 to 100, in steps of 10.
- **Noclip** — freely move around the world.
  - Keyboard controls.
  - Gamepad support: left stick for movement, right stick and triggers for vertical movement.

#### Body Shape

A complete body editor for Jason and Lucia, in `Player → Character & money → Body shape`:

- **36 individual controls** across six body-part pages — Chest, Belly & Waist, Hips & Butt, Legs, Arms & Shoulders, Back & Neck — fat and muscle per part, plus shapes the macros can't reach (breast size/height/spacing/roundness, hip width, butt size, biceps, triceps…).
- **Body fat / Body muscle macros** — one slider moves every control of its kind together; the part pages then fine-tune. The macro always shows the honest average of its kind.
- Live adjustment with Left/Right, in 5% steps from **-100% to +150%** — applied on top of the character's own shape, which is captured once and restored part by part when a slider comes back to zero.
- **Everything persists across sessions, per character** — Jason's shape and Lucia's shape are independent, written to the settings file the moment a slider moves; a reinjection never mistakes a shaped body for the natural one.
- **Reset body** — every slider of both characters back to zero in one press.
- Jason and Lucia only — a swapped model is never shaped.

#### Money Management

- **Cash balance** — the number shown is the target; Enter syncs it through the game's own native reward system.
- **Bank balance** — fully writable, up to **$999,999,999**. The number shown is the target, Enter syncs it: the trainer walks the character's real inventory with the game's own functions, validates every money stack before touching it, and reads the result back the way the game itself does. Multi-stack banks are handled — reductions are spread across stacks, never emptying one below $1.

### NPC

- **Play as NPC** — take control of any character from the catalog, including Lucia and Jason.
- **Spawn NPC** — spawn people from the catalog into the world.
- **Body swap done right** — leaving a body turns it back into an ordinary pedestrian; protagonist lookalikes are cleaned up instead of wandering the world as your double.
- **Save Body Swap** — optionally restore your swapped body the next session. Turning the toggle off wipes every saved swap immediately. Lucia and Jason themselves are never saved — they are the game's protagonists, not real swaps.
- **Bodyguards** — spawn, manage and dismiss guards.
- **Fun extras** — Big Head mode and more.
- High-definition NPC portraits in the catalog.

### Weapon

A complete weapon management system covering the game's full catalog, organized into 14 categories:

| Category | Category |
|---|---|
| Pistols | Revolvers |
| SMGs | Shotguns |
| Assault Rifles | Tactical Rifles |
| Snipers | Machine Guns |
| Launchers | Explosives |
| Special | Melee |
| Sports | Equipment |

- Actual in-game weapon names.
- High-definition weapon pictures for most of the catalog.
- Weapon slots are cleared before granting a new weapon to prevent conflicts when replacing an existing weapon.
- Ammunition options.
- Weapon damage options.

### Vehicle

#### Vehicle Spawning

- Cars
- Motorcycles & Bicycles
- Boats
- Aircraft
- Trucks, vans & utility
- Emergency vehicles
- Military vehicles

Vehicles spawn approximately 4 meters in front of the player, on the ground, for supported cars, bikes and motorcycles. Other vehicle types retain their native spawning behaviour.

#### Vehicle Mods

Everything for your ride in one submenu:

- **Car indestructible** — the all-in-one protection: while active, the vehicle is continuously repaired (bodywork, parts), cleaned (dirt, decals, wetness), kept at full engine/body/petrol health and re-flagged invincible every second — it genuinely stays factory-new, and it applies even to a vehicle you enter *after* turning it on.
- **Remove tracker** — strips the anti-theft tracker from the car you are in or next to: it is yours to keep or sell.
- **Unlock Top speed** — a simple ON/OFF: on multiplies the vehicle's top-speed cap by ten — effectively uncapped — applied continuously, so it follows you into every new vehicle; off restores the game's own cap in one pass.
- **Speed boost** — acceleration multiplier with real choice: Off / x1.5 / x2 / x3 / x5, independent of the top-speed cap. Combine them your way: punchy but capped, or rocket ship.
- **Nitro, Seatbelt, Infinite fuel, Tyres never burst**.
- **Drift tyres & Drift Level** — arcade drift handling with a tunable intensity, for the vehicles that accept it.
- **Bring nearest vehicle** — the closest vehicle within 60 m is moved in front of you, on its wheels.
- **Doors open/shut** — any door open shuts them all, otherwise they all open — hood and trunk too.

### Teleport

Bundled coordinate lists, organized by category:

- Cities
- Collection Cards
- WAiNK Scan Spots
- Unique Vehicles
- Vice City Shops
- Easter Eggs

Additional options:

- **10 saved position slots** — save, reload and rename your own spots.
- Teleport to the map waypoint.
- Teleport to the mission objective.
- Hop forward.
- Collection progress tracking, saved between sessions.

### World

- **ESP** — see pawns and vehicles through walls, with several modes and ranges.
- **Clear area** — remove traffic, pedestrians or everything around you.
- Time of day and world speed.
- Weather control.
- Disable traffic and pedestrians.
- Moon gravity.
- Reveal map.
- Additional world options.

### Overlay Panels

Found in `Settings → Overlay`:

| Panel | Description |
|---|---|
| **FPS** | Real in-game frame rate, plus frame-generation rate while generation is active. |
| **CptnTrainer Details** | CPU, GPU and RAM usage, GPU 3D load and VRAM, console and build information, upscaler, frame-generation and ray-tracing state, window resolution and panel performance cost. |
| **Speedometer** | A responsive speed bar while driving. |
| **Logs** | Writes `CptnTrainer.log` while enabled. |
| **Save Screenshot** | Captures the next frame as a PNG, without the trainer menu. |

The Details panel automatically adjusts to its content and is always rendered underneath the main menu.

The trainer menu and overlay panels are excluded from supported screen-capture methods.

### Injector

A plain, honest injector — 350 KB, no embedded payload:

- Reads `CptnTrainer.dll` from its own folder, wherever that folder is — move the pair anywhere, they just stay together.
- If the DLL is missing, it says so instead of silently injecting a stale embedded copy.
- Select the running game process using `↑ / ↓`, press `Enter` to inject.
- Only visible application windows are listed; system and background processes are excluded.
- Double-injection protection — refuses to inject twice into the same process, or into a second process while one already runs the trainer.
- Precise error codes (`INJ-01` to `INJ-11`) written to the log when something fails.
- Built-in log viewer: `CptnTrainer-Injector.exe logs`.
- Supports different game ports and loaders, including FoxHound and Darner.
- Uninject and reinject support without restarting the game — the shutdown sequence is hardened: worker threads are properly joined, hooks are restored, and the DLL would rather stay loaded-but-inert than unload under running code.

---

## Status

> [!WARNING]
> This project is a work in progress. Some features are experimental and may change between game builds.

- Features marked **[WIP]** rely on assumptions about the game's internals. They may have no effect or, in rare cases, cause the game to crash.
- Features known to cause crashes are greyed out, but unexpected issues may still occur.
- Some panels may display `-` when the game does not expose the required information to an injected trainer (for example, scene/output resolution or live GPU counters).
- Game updates may break existing features or require compatibility fixes.
- The **DualSens Controller** backend is newly shipped — if your PlayStation pad stays silent in that mode, please report it (see below), it helps more than anything.

---

## Feedback

If something crashes, misbehaves or looks wrong, please [open an issue](../../issues) describing:

- What you were doing.
- Which feature you were using.
- What you expected to happen.
- What actually happened.

### Logs

Including your log file helps considerably.

First, enable logging in:

`Main Menu → Settings → Other → Logs`

Then attach the following file to your issue:

```text
%LOCALAPPDATA%\victory\CptnTrainer\CptnTrainer.log
```
- Selecting and injecting the game process.
- Uninjecting and reinjecting the trainer.

Feedback and bug reports help improve CptnTrainer and its compatibility with future game builds.
