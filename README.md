# jurtgame

A fork of velvetgame by velvet, maintained by jurtling.

A small voxel sandbox in Rust, inspired by ClassiCube and written from scratch. Dig, build,
craft and survive the night on Windows, Linux, Android or in your browser. There is no multiplayer.

**Play in your browser:** https://jurtgame.jurtbox.com/play/ · **Download:** https://jurtgame.jurtbox.com or the
[Releases page](https://github.com/jurtywurty/jurtgame/releases/latest)

## Features
- Survival or creative: pick the game mode when you create a world. Older saves open as creative worlds.
  - Survival: 10 hearts, fall damage, and the void of floating worlds is deadly. Dying drops everything you carry where you fell; RESPAWN takes you back to the world spawn. There is no hunger and no natural healing: eat food to heal (apple, bread, pork, beef, chicken, mushroom stew; cooked meat heals much more).
  - Mining takes time, and the right tool is faster. Wood, stone, iron, gold and diamond pickaxes, axes, shovels, swords and hoes, each wearing out. Stone needs a pickaxe, iron ore stone or better, gold and diamond ore iron or better, obsidian diamond.
  - Crafting is a list of recipes, not a grid: tap one to make it (shift-click makes as many as you can). The inventory knows the small recipes; a crafting table knows all of them.
  - Furnaces smelt ores into ingots, sand into glass, cobblestone into stone, clay into bricks and logs into coal, and cook meat. They burn coal, wood, planks, sticks and wooden tools, and keep working while you are away.
  - Chests hold 24 stacks. Breaking a chest or furnace spills what was inside.
  - Armour (leather, iron, gold, diamond) takes part of every hit. Bows shoot arrows.
  - Farming: till grass with a hoe, plant seeds (from grass and wheat), and harvest wheat for bread. Saplings from leaves grow into trees. Sand and gravel fall.
  - Pigs, cows, chickens and sheep wander and run when hit; they drop food, leather, feathers and wool. At night and in caves zombies, skeletons (which shoot) and spiders (which leap and climb) come out. Zombies and skeletons burn in daylight.
  - Worlds now have caves, gold and diamond ore, flowers and mushrooms. New blocks: crafting table, furnace, chest, glass, farmland, saplings, wheat.
  - In survival the hax menu only offers the held-item looks and the HUD tab.
- Lighting (`src/light.rs`): sky light and block light, 0 to 15 each, spread block by block. Caves and closed rooms are dark, light fades under roofs and through leaves and water, and torches (14) and lava (15) glow warm. Night makes sky light dim but torchlight stays. Monsters only spawn in the dark (block light 7 or less, and under the open sky only at night), so torches keep them away; undead only burn in full sunlight.
- Water and lava (`src/liquid.rs`): seas and lakes fill the low ground and caves near the bottom flood with lava. Water flows 7 blocks and fast, lava 3 blocks and slowly; both fall down drops, and flowing liquid without a source dries up. Two water sources fill the gap between them. Water meeting lava makes obsidian (from a source) or cobblestone, and lava pouring onto water makes stone. Water is see-through, washes away torches and plants, and lets you swim (jump swims up, and at an edge climbs out); under water you have 10 seconds of breath (bubbles over the hearts), then you drown. Lava burns, keeps you burning for a while after, and destroys items that fall in. Falling into water or onto a ladder never hurts.
- Buckets (3 iron ingots, at a table): pick up a water or lava source and pour it elsewhere. A lava bucket is also furnace fuel and gives the bucket back.
- Doors (6 planks, at a table): two blocks tall, face away from you when placed, open and close with USE. Breaking either half gives the door back.
- Ladders (7 sticks make 3, at a table): hang on walls; walk into them or jump to climb, hold sneak to stay put.
- Torches (coal and a stick make 4): stand on the floor or hang on a wall.
- Signs (6 planks and a stick make 3, at a table): on a wall or on a post; after placing one, type up to four lines of 15 characters (Enter for the next line, DONE when finished; phones get the on-screen keyboard). The text shows on the sign in the world.
- Boats (5 planks, at a table): put one on water (or land) and USE it to get in. Walk keys steer; fast on water, slow on land. Sneak gets out; three hits break it and drop the boat.
- Torches, ladders, signs, doors and plants fall off when what holds them is broken.
- Pick block (middle click): creative puts the aimed block in your hand, survival selects it in the hotbar if you have it.
- Creative tools have their own icons in the hotbar and item list; creative also has doors, signs, boats and buckets (creative buckets never run out).
- Textures: every block has its own simple 16x16 pixel texture, drawn in code (`src/textures.rs`).
- Experimental shaders (settings, EXPERIMENTAL tab, all off by default): sun and moon shadows (low or high quality), smooth lighting (ambient occlusion), waving leaves, a gradient sky with sun glow and stars, clouds, god rays, bloom and colour grading. They are in `src/fx.rs` and use OpenGL ES 2, so they run on phones too, but shadows on HIGH and god rays cost the most. If a GPU cannot compile them, the game keeps the plain look. For screenshots without playing, `JURTGAME_SHOT=shot.png` saves the title screen's world after a few seconds and quits (`JURTGAME_TIME=0.3` picks the time of day). `JURTGAME_SCENE=survival` (or `inventory`, `table`, `furnace`, `chest`, `dead`, `fight`) shows a survival scene with every creature in view instead; `build` (a hut with a door, torches, a ladder, a sign, a pool with a boat and lava), `hut` (inside it), `boat`, `lava` (lava flowing down a step), `swim` (under water), `controls` (that settings tab) and `creative` (the creative item list) show the newer things; `JURTGAME_FRAMES` sets how many frames before the shot.
- Sharing worlds: in PLAY, EXPORT next to a world saves it as one `.vgame` file in your Downloads folder (in a browser, it downloads). Send that file to anyone. To bring one in, IMPORT lists the newest `.vgame` files in Downloads (in a browser it opens a file picker), or drag the file onto the game window. It goes into the first empty slot, with everything in it: blocks, the player, inventory, chests, signs and boats. A file that is damaged or not a world is refused and nothing is changed. A `.vgame` file is the word `JURTGAME`, a format version byte and the world's save file (`src/share.rs`). On Android, files go to the phone's Download folder; files other apps put there may not be visible to the game on Android 11 and newer.
- Sound effects (`src/sound.rs`), all made in code when the game starts, with a few random variations of each so repeats do not sound the same: breaking, digging, placing and footsteps sound different for stone, wood, dirt, grass, gravel, sand, snow, glass, plants, wool and metal blocks; landing, getting hurt, dying, eating, picking up and throwing items, sword swings and hits, tools breaking, bows and arrows, doors and chests opening and closing, crafting, buckets of water and lava, splashing and swimming, drowning bubbles, burning, lava popping nearby, water hardening lava, and boat paddling. Every creature has its own idle, hurt and death sounds (pigs grunt, cows low, chickens cluck, sheep bleat, zombies moan, skeletons rattle, spiders hiss). Sounds fade with distance (silent past 24 blocks). Settings, GAME tab: SOUND (off, 25, 50, 75 or 100%). On Linux the game loads ALSA (`libasound.so.2`, which PipeWire and PulseAudio desktops provide) when it starts and plays silently without it.
- Worlds: pick a size (Small 256x256, Medium 512x512, Large 1024x1024; all 128 blocks tall) and a type (Inland, Island, Floating, Flat) when you create one. Worlds from older versions still load.
- Multi-threaded: world generation, chunk meshing, saving and loading run on every CPU core, so large worlds load in a moment and autosaves do not freeze the game. Edits never wait for meshing: a changed chunk goes to the mesh threads ahead of everything else and the old mesh stays on screen until the new one is ready (usually the next frame), so breaking, placing and flowing water do not stutter. Saves only compress the chunks changed since the last save.
- Timing tools for hunting stutters: `JURTGAME_PROFILE=1` prints every frame slower than 25 ms with the time each part took; `JURTGAME_SCENE=soak` (with `JURTGAME_SOAK=90` seconds) flies an autopilot over a large world breaking, placing, pouring water and lava and saving every 6 seconds (in save slot 5), then prints a frame time summary. `JURTGAME_THREADS=1` makes the game use one core, like the web version. `JURTGAME_TAPS="20:0.5:0.41,60:0.63:0.71"` taps the menus at those frames (x and y as fractions of the screen), so menu flows can be tested and screenshotted (`JURTGAME_SHOT` + `JURTGAME_FRAMES`) without a mouse.
- 48 kinds of block (ores, bricks, wool colours, bedrock, water, lava, torches, doors...). Bedrock cannot be broken. Terrain has ore pockets, gravel and snow caps.
- Block names: the block you aim at is named at the top, your selected block above the hotbar.
- Selection outline around the aimed block (black). With bridging on, a white outline shows where a block will be placed in the air.
- Bridging: tap PLACE while pointing at nothing. The block goes against the nearest solid block along your view, or one step ahead of your feet at the level below, so walking forward and tapping PLACE builds a bridge. Settings: OFF / ON / FREE AIR (also floats a block 3 cells ahead).
- Day and night cycle with sunrise/sunset colours, sun and moon. Settings: day length (2, 5, 10 min or paused) and tap to skip to the next sunrise / noon / sunset / midnight.

## Download

Every release on the [Releases page](https://github.com/jurtywurty/jurtgame/releases/latest) has:

| Platform | File |
|---|---|
| Windows 64-bit / 32-bit | `jurtgame-windows-x64.exe` / `jurtgame-windows-x86.exe` |
| Linux x86_64 / x86 | `jurtgame-linux-x64` / `jurtgame-linux-x86` |
| Linux ARM64 / ARM32 (armhf) | `jurtgame-linux-arm64` / `jurtgame-linux-arm32` |
| Android ARM64 / ARM32 | `jurtgame-android-arm64.apk` / `jurtgame-android-arm32.apk` |

- Windows: if Windows says the app is unrecognized, click *More info → Run anyway*.
- Linux: make the file runnable first (`chmod +x jurtgame-linux-*`). Sound needs ALSA (`libasound.so.2`, which PipeWire and PulseAudio desktops provide); without it the game plays silently.
- Android: needs Android 8 or newer. Most phones are ARM64; pick ARM32 only for old phones. Allow installing from unknown sources when asked.
- Browser: no download, play at https://jurtbox.com/play/.

## Controls (landscape)
Left side: drag to walk. Right side: drag to look. Buttons: jump, break, place. Bottom bar: pick a block.
BLOCKS (top left): open the inventory. Tap a hotbar slot, then tap a block to put it in that slot.
Survival: BREAK hits creatures and mines (hold it), USE eats, places, tills, sows, shoots the bow, puts armour on and opens crafting tables, furnaces and chests. In item screens tap a stack to pick it up and tap a slot to put it down; tap outside the panel to throw it away.

SETTINGS (top right): GAME (bridging, day length, mouse/look sensitivity), GRAPHICS (FOV, view distance, fog, rainbow UI), DISPLAY (FPS limit, vsync, resolution), CONTROLS (key and mouse bindings), DEBUG, EXPERIMENTAL (shader effects, see below).

CONTROLS: tap an action, then press any key or mouse button (left, right or middle click) to bind it; Escape cancels. A key or button can only do one thing, so binding it moves it off the action that had it. MORE pages through the 31 actions, RESET ALL goes back to the defaults. Bindings are saved with the other settings. Mouse buttons only count while the cursor is locked in the game; touch controls on phones are not affected. With vsync off and the FPS limit on UNLIMITED the frame rate is not capped at all. Settings are saved and come back the next time you start the game.

Desktop (`cargo run --release`), default bindings: WASD walk, arrows look, Space jump/swim up, Left Shift sneak/get out of a boat, left click break, right click use/place, middle click pick block, 1-6 or the mouse wheel pick a slot, B inventory, X throws the held item (Ctrl+X the stack), [ and ] cycle the selected slot's block (creative), Escape pause, Tab settings, H hax, F fly, N noclip, G scaffold, R rainbow UI, F3 debug info. Change any of them in SETTINGS > CONTROLS. In item screens right-click takes half a stack or puts down one, and shift-click moves a stack across.

HACKS (top left): scaffold, speed, gravity, noclip fly, and a HUD tab with a clicks-per-second counter and on-screen WASD keys. Desktop: H opens it, 7-0 and - toggle.

## Desktop

Controls on desktop: mouse to look (the cursor is locked while playing), left click break, right click place, WASD move, Space jump, 1-6 slots, B items, H hax, Tab settings, F3 debug, R rainbow, Esc pause. Menus free the cursor so you can click them. On Linux the game opens a native Wayland window when it can (needed for the mouse lock on compositors like niri), falling back to X11; `JURTGAME_X11=1` forces X11. Q/E and the arrow keys still work as alternatives.

## Web (play in a browser)

Play at https://jurtbox.com/play/. To build it yourself, see [Building](#building).

In a browser:
- Worlds and settings are kept in the browser's storage for that website (IndexedDB). Clearing the site's data deletes them, and each browser and each website address has its own worlds. Storage is roomy (a large world is about 8 MB) but if it is full the page says so.
- There are no threads, so meshing runs on the main thread a few milliseconds per frame, and making a world takes longer (a large one a few seconds). Saves only compress what changed, so autosaves stay quick.
- Click the game to lock the mouse. Escape always unlocks it (browsers insist) and pauses the game; RESUME locks it again.
- The browser decides the frame rate (usually your monitor's refresh rate), so the FPS limit and vsync settings do nothing there. There is no QUIT button; close the tab.
- The experimental shader effects work (WebGL), at the same cost as on desktop.
- Sound starts after your first click or key press (browsers do not allow sound before that).

## Building

Everything is built with Rust (`rustup`). `Cargo.toml` sets the version, which Android shows in the app info.

**Desktop**, for the computer you are on: `cargo build --release` makes `target/release/jurtgame`
(`jurtgame.exe` on Windows). For other systems, add the target with `rustup target add <target>` and
build with `cargo build --release --target <target>`; cross-compiling also needs a linker for that
system (for example zig through `cargo-zigbuild`, or MinGW for Windows).

| Release file | Target |
|---|---|
| `jurtgame-linux-x64` | `x86_64-unknown-linux-gnu` |
| `jurtgame-linux-x86` | `i686-unknown-linux-gnu` |
| `jurtgame-linux-arm64` | `aarch64-unknown-linux-gnu` |
| `jurtgame-linux-arm32` | `armv7-unknown-linux-gnueabihf` |
| `jurtgame-windows-x64.exe` | `x86_64-pc-windows-gnu` |
| `jurtgame-windows-x86.exe` | `i686-pc-windows-gnu` |

**Android** uses `cargo quad-apk build --release`, with these environment variables set:
`ANDROID_HOME` (the Android SDK, with platform 30 and build-tools installed), `NDK_HOME` (the Android
NDK, r25b works) and `JAVA_HOME` (a JDK). The SDK versions are set under `[package.metadata.android]`
in `Cargo.toml`. One build makes one APK for every target in `build_targets`, and `--target` does not
change that: for separate ARM64 and ARM32 APKs, set `build_targets` to one target, build, then the
other. The APK appears in `target/android-artifacts/release/apk/`. It is signed with
`~/.android/debug.keystore`; keep that file safe and use the same one every time, or new APKs cannot
be installed over older ones.

**Web**: `packaging/build-web.sh some-folder` (needs `rustup target add wasm32-unknown-unknown`)
builds the browser version into that folder: `index.html`, `jurtgame.wasm`, `gl.js`, `storage.js`
and `audio.js`. Upload the folder's contents to any static web host. Opening `index.html` straight
from disk does not work (browsers block it); to try it locally, run `python3 -m http.server` in the
folder and open http://localhost:8000.

## Releasing

1. Set `version` in `Cargo.toml` and build every platform.
2. Rename the files to the names in [Download](#download). The website
   (https://jurtbox.com) links to `releases/latest/download/<file name>`, so the names must stay
   exactly the same in every release.
3. On GitHub, create a release with a tag such as `v1.0.0`, upload the files and publish it (not
   as a pre-release).
4. Put the new web build on the website.

## License

jurtgame is licensed under the GNU General Public License, version 3 (GPL-3.0); see `LICENSE`.
It is a fork of velvetgame by velvet. The patched libraries in `patches/` (miniquad and quad-snd,
by Fedor Logachev) keep their own MIT / Apache-2.0 licenses; see `patches/README.md`.
