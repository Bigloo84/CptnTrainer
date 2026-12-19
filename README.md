<div align="center">

**English** | [Türkçe](README.tr.md) | [Français](README.fr.md) | [Español](README.es.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md)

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
  - [Mod Shop](#mod-shop)
  - [Spooner](#spooner)
  - [Sandbox](#sandbox)
  - [Emotes](#emotes)
  - [Overlay Panels](#overlay-panels)
  - [Injector](#injector)
- [Status](#status)
- [Credits](#credits)
- [Feedback](#feedback)

---

## Overview

CptnTrainer is a standalone injector — a single `.exe` (about 110 MB) that carries the trainer inside it, loads it into a running game and opens a full menu directly inside the game.

- No game files to modify.
- No game folder touched.
- No traditional installation required.
- Settings, saved positions and logs stored separately.
- Full menu in **English, French, Spanish, Turkish, Simplified Chinese and Traditional Chinese**.

---

## Usage

0. Put `CptnTrainer-Injector.exe` anywhere you like — it is the only file you need (about 110 MB: the trainer is built into it, there is no separate `.dll` to download or keep beside it). If an older `CptnTrainer.dll` lies next to it, delete it: a `.dll` beside the exe wins over the built-in trainer.
1. Run `CptnTrainer-Injector.exe`.
2. Select the running game process using the arrow keys.
3. Press `Enter` to inject the trainer.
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
- **Six languages** — the entire menu (pages, buttons, toggles, help texts, choice values) in English, French, Spanish, Turkish, Simplified Chinese and Traditional Chinese. Icons never change with the language.
- While the menu is open, the game receives nothing — keyboard, mouse and controller inputs are all filtered out (the pad is masked right at the point where the game merges every controller source, so XInput, SDL and native-HID pads are covered alike), while clicks and keys meant for your other applications keep working.
- **Discord Rich Presence** — shows the game in your Discord status: who you play, on foot or driving what, the in-game time. On by default, one toggle in Settings, needs the Discord app running.
- **No input tax** — input filtering and the hook scans are engineered for zero micro-stutter: nothing heavy runs on the rendering path, and the mouse is never routed through the trainer while you play.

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
- **Super jump** — tune the jump height from a step up to a rooftop: the game's own jump is caught and carried upward, the landing softened, and the fall damage suppressed while it lasts.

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
- **Lock cash & Lock bank** — the values stop moving: whatever the game tries to add or remove, the number you froze is put back.
- **Bank balance** — up to **$999,999,999**, deposited through the game's **own transaction system**: nothing is written into memory by hand, so the money is real — it can be spent, withdrawn at the ATM and moved to family savings, and the HUD and phone follow on their own. Enter tops the account up to the number shown; **the balance only goes up here** — lowering it by hand is exactly what makes the game refuse bank transactions until a reload, so the game itself lowers it when you spend or transfer. The account's tier limit grows with the story, and the deposit respects it. (If an older release hand-wrote your balance, reload the save once and the account is clean again.)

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
- **One-hit kills** — everything you hit dies at once: the damage numbers pushed past every health pool, alongside the gentler damage multiplier.
- **Give all / Refill all / Remove all** — bulk arsenal actions: the whole catalog granted progressively, ammunition topped up on everything you carry, or the inventory emptied in one press.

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

- **Performance ratings** — under the vehicle preview, the Speed / Acceleration / Grip / Braking ratings out of 10 (from the community-tuned [Palmshift](https://github.com/Piixell/Palmshift) data), shown only for the vehicles the data covers — an unknown rating simply leaves its row out.
- **Special & Standout** — 282 story, gang, mission and unique custom builds in five categories: the vehicle spawns with its special kit, parts and livery already on.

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
- **Tear doors off** — every door ripped away, one press.
- **Brake power** — the brakes bite harder: Stock / x2 / x3 / Instant, the deceleration scaled per frame.
- **Weightless, No collision, Opacity, Steering bias** — the physics toggles: a floating car, a ghost car, a transparent one, or one that pulls to one side.
- **Spawn inside** — after a vehicle spawns you are put straight into the driver's seat.
- **Summon last vehicle** — your last driven vehicle teleports in front of you, settling on its wheels. **Hop into nearest vehicle** — straight into the driver's seat of the closest one within 100 m. **Dirt level & Lock doors** — the care controls: how filthy the car looks, and whether its doors stay locked.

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
- **Undo last teleport** — every teleport remembers where you were; one press takes you back.
- Teleport to the map waypoint.
- Teleport to the mission objective.
- Hop forward.
- Collection progress tracking, saved between sessions.

### World

- **ESP** — see pawns and vehicles through walls, with several modes and ranges.
- **Clear area** — remove traffic, pedestrians or everything around you.
- **Time of day and world speed** — the clock, plus the world's pace from a crawl to x2, or a full pause.
- **Slow motion while the menu is open** — weapon-wheel style: the world runs at half or quarter speed, or pauses, while you browse (Off / Half / Quarter / Paused).
- **Weather, complete** — all 166 weather types the game ships: the 33 main ones plus the classic list, the four seasons' variants and the mission weathers, each forced the way the game keeps it (no drifting away a minute later). **Rain, Wind and Snow are controlled independently** of the type — six rain levels from none to heavy, six wind speeds, five snow levels up to blizzard — plus **lightning strikes** on demand, **Keep this weather** (a mission forcing its own sky is pushed back), the hard **freeze**, and **back to normal** handing the cycle back to the game.
- Disable traffic and pedestrians.
- **Traffic and pedestrian densities, as sliders** — from empty streets to double the usual crowds, in seven steps (None / x0.25 / x0.5 / x0.75 / Normal / x1.5 / x2), instead of only on and off.
- **Freeze traffic / freeze peds** — every vehicle (or pedestrian) around you is pinned where it is; your own vehicle, its passengers and your bodyguards are never frozen, and off lets everything go again.
- **Adjustable gravity** — Normal, Low, Very low or None, for everything in the world (moon gravity stays as its own preset).
- **Sea level** — the ocean itself raised or lowered in nine steps, from -50 m under the land to +120 m over the city, restored exactly when turned off.
- Moon gravity.
- Reveal map.
- Additional world options.

### Mod Shop

Found in `Vehicle → Mod Shop` — the port of Kerosene's research, driven through the game's own mod component (every internal call byte-verified against build 1.0.2.1 and exception-guarded; a wrong build closes the shop instead of guessing).

- **Every slot the car has, every part the game lists for it** — engine, brakes, transmission, suspension, body, wheels, lights, plates, police equipment and more, each part by its real name (23,298 parts named from the game files), fitted **live** with left/right the way the mod shop does it: what's there comes off, the new one goes on, and the fit is verified a moment later — a part the fitting native refuses is tried once more through the game's own add routine, so parts of other kits fit too.
- **Full Upgrade** — the highest Stage or Level in every performance slot, one press. The looks stay untouched.
- **Back to Stock** — everything the shop changed on the car goes back exactly as it was.
- **Custom paint, live RGB** — primary and secondary colours as red/green/blue sliders, every change matched instantly to the nearest of the game's own ~4,000 paints and fitted; **Restore** puts back the paint the car wore before the shop first touched it.

- **Factory Versions** — police, taxi, coast guard, military, lifeguard and special versions: the game builds them from presets (a police Lowline is the plain model on its police kit), and the shop applies them to the car you're in — 3,344 factory presets over 327 models, the service ones by name. The rare preset that would leave the car without a body is watched and the body put back on.
- **Parts for This Vehicle** — every part the model's other versions carry (light bars, push bars, service liveries…) joins the slot's list automatically, fitted like any other part.

### Spooner

From the main menu — the port of Kyuhl's object creation (Kerosene's Spooner research), driven through the game's own async create tasks, exactly the way its peds and vehicles are already made here:

- **4,760 objects by their names**, in the 19 categories read from a running game on this build (furniture, crates, roadworks, lights, signs, food, tools…), each confirmed a valid model. One press and the object lands where you look, on the ground.
- **Adjust what you placed** — the last object moves a quarter meter a press along the world axes, turns fifteen degrees, freezes in place (nothing moves it then, not even you walking through it), deletes; **Clear** removes everything the spooner placed at once.

Their spooner flies a free camera and drags with the mouse; this one is the menu's own way — the objects are the same, made by the same create tasks, shown and kept the same way.

### Sandbox

Found in `Fun → Sandbox` — the physics toys, built on one core: the peds and vehicles around you are scanned on the game's own pools, and pushed with the game's own impulse native (mass-scaled, so one strength number moves a person and a truck alike).

- **Shockwave** — one press throws everything within 15 m away from you.
- **Force field** — the same push, several times a second, for anything that comes within 6 m.
- **Earthquake** — ten seconds of it: the camera jolts, vehicles hop and slide, people are shaken.
- **Gravity inverter** — what's around you loses its gravity and floats up; off hands it back.
- **Low-gravity cars** — vehicles keep a quarter of their gravity as a push down: they float over bumps instead of flying off.
- **Meteor shower** — explosions at random spots around you, never inside twelve metres.
- **Chain explosions** — a wrecked vehicle sets off the ones next to it.
- **Fun gun** — what you shoot, your choice: frozen where it is (shoot again to release), floated up for a few seconds, knocked over (people get back up afterwards) — or deleted outright, with no undo.
- **Telekinesis** — what you look at floats in front of you and follows your aim; one row throws it the way you look.
- **Tornado** — a funnel wanders around you: what it reaches spins, rises and is thrown out.
- **Black hole** — a point ahead of you pulls everything in; what reaches the core is gone.
- **Dash** — a short jump the way you look, stopped before walls.
- **Ejector seat** — out of the vehicle and straight up.
- **Fire trail** — fires behind you as you move.
- **Ignition touch** — people you brush against catch fire.
- **Money Gun**: cash drops where your shots land — the spooner-loot props that pay when picked up. **Ground Slam**: in the air on foot, straight down fast, and everything around the landing is thrown away, no fall damage.
- **Slingshot gun**: what you shoot is thrown the way you look. **Teleport gun**: a shot takes you to what it hits, once a second.
- **Car rain / Ped rain**: vehicles and people fall out of the sky around you — thirty kept each. **Zombie mode**: half the people around turn, fists only, after the nearest unturned and you. **Vehicle gun**: every shot fires a vehicle the way you look. **Vehicle stunts**: dash forward, big jump and side jump — Menyoo's own kicks.

The toys do not start by themselves after a restart (only the chosen fun-gun mode is remembered) — like the other menus, the destructive ones are opt-in every session.

### Emotes

Found in `Fun → Emote Wheel` — a full emote suite ported from [VI-Emotes](https://github.com/skicarver522/VI-Emotes), driven by a native skeletal pose engine:

- **Emote Wheel** — your favorites on eight tiles, GTA-style (RB + B on a controller, Z on keyboard; RB or Tab switches to all emotes): 115 core emotes bundled in, ready out of the box.
- **Emotes Locker** — the browser: every emote with its preview, favorites a click away.
- **Party Mode** — nearby NPCs dance in sync with you; radius and headcount your choice.
- **Emote music** — every emote's own track, intro and loop.
- **Full Emotes Pack** — an optional in-menu download (with a progress bar at the bottom right, even with the menu closed) adds the community pack (1,391 emotes) on top of the bundled ones.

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

A plain, honest injector:

- One file only: the trainer is embedded in `CptnTrainer-Injector.exe` (about 110 MB), so there is nothing else to copy, move or keep together.
- A `CptnTrainer.dll` left beside the exe is used instead of the built-in trainer (handy to test a build); the log says exactly which one was loaded, so a stale copy never goes unnoticed. Delete it to go back to the built-in trainer.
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

## Credits

CptnTrainer builds on the work of:

- **[SPIN0ZAi](https://github.com/SPIN0ZAi)** — the Special & Standout vehicles, the weapon arsenal bulk actions, the vehicle summon & care controls, and the whole emote suite: wheel, locker, party mode and Fortnite HUD.
- **[VI-Emotes](https://github.com/skicarver522/VI-Emotes)** — the emote engine and pose format the emote suite is ported from (MIT).
- **[Kerosene](https://github.com/ACDevkit/Kerosene)** — the mod shop research and the object creation the Spooner is ported from.
- **[Save Garage](https://github.com/NotHGM/save-garage) & [Astra XO](https://github.com/jazzbuzz/astraxo-gta6-save-editor)** — the verified special-vehicle preset data (GPL-3.0).
- **[Palmshift](https://github.com/Piixell/Palmshift)** — the community-tuned vehicle performance ratings.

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
