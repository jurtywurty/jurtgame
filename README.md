# jurtgame

A fork of velvetgame by velvet, maintained by jurtling.

A small voxel sandbox in Rust, inspired by ClassiCube and written from scratch. Dig, build,
craft and survive the night on Windows, Linux, Android or in your browser. There is no multiplayer.

**Play in your browser:** https://jurtgame.jurtbox.com/play/ · **Download:** https://jurtgame.jurtbox.com or the
[Releases page](https://github.com/jurtywurty/jurtgame/releases/latest)

## Features
- Survival or creative: pick the game mode when you create a world. Older saves open as creative worlds.
  - Survival: 10 hearts, fall damage, and the void of floating worlds is deadly. Dying drops everything you carry where you fell; RESPAWN takes you back to the world spawn. There is no hunger and, outside peaceful, no natural healing: eat food to heal (apple, bread, pork, beef, chicken, mushroom stew; cooked meat heals much more).
  - Mining takes time, and the right tool is faster. Wood, stone, iron, gold and diamond pickaxes, axes, shovels, swords and hoes, each wearing out. Stone needs a pickaxe, iron ore stone or better, gold and diamond ore iron or better, obsidian diamond.
  - Crafting is a list of recipes, not a grid: tap one to make it (shift-click makes as many as you can). The inventory knows the small recipes; a crafting table knows all of them.
  - Furnaces smelt ores into ingots, sand into glass, cobblestone into stone, clay into bricks and logs into coal, and cook meat. They burn coal, wood, planks, sticks and wooden tools, and keep working while you are away.
  - Chests hold 24 stacks. Breaking a chest or furnace spills what was inside.
  - Armour (leather, iron, gold, diamond) takes part of every hit. Bows shoot arrows.
  - Farming: till grass with a hoe, plant seeds (from grass and wheat), and harvest wheat for bread. Saplings from leaves grow into trees. Sand and gravel fall.
  - Pigs, cows, chickens and sheep wander and run when hit; they drop food, leather, feathers and wool. At night and in caves zombies, skeletons (which shoot) and spiders (which leap and climb) come out. Zombies and skeletons burn in daylight.
  - Worlds now have caves, gold and diamond ore, flowers and mushrooms. New blocks: crafting table, furnace, chest, glass, farmland, saplings, wheat.
  - In survival the Cheats menu only offers the game mode, the held-item looks and the HUD tab.
- Difficulty and keep inventory (single-player: SETTINGS > GAME; saved with each world). Peaceful has no monsters and health comes back by itself; monsters deal half damage on easy and half again as much on hard. With keep inventory on, dying drops nothing. In single-player, the Cheats menu's MODE tab changes between survival and creative.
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
- Your own skin: import a standard Minecraft-format skin file (64 x 64, or the older 64 x 32; wide or slim arms) from SKIN on the main menu or the MULTIPLAYER screen, in single player and multiplayer. See [Skins](#skins).
- Multiplayer: join a server by its address, from the downloaded game or a browser, with a password of your own for your name on that server. Anyone can run a server with the separate `jurtgame-server` program, which has its own settings (game modes, difficulty, keep inventory, world type and size, player limit, password, monsters, PvP, day length) and commands. See [Multiplayer](#multiplayer).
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
| Server (a program of its own, for hosting): Windows 64-bit / 32-bit | `jurtgame-server-windows-x64.exe` / `jurtgame-server-windows-x86.exe` |
| Server: Linux x86_64 / x86 / ARM64 / ARM32 | `jurtgame-server-linux-x64` / `-linux-x86` / `-linux-arm64` / `-linux-arm32` |

- Windows: if Windows says the app is unrecognized, click *More info → Run anyway*.
- Linux: make the file runnable first (`chmod +x jurtgame-linux-* jurtgame-server-linux-*`). Sound needs ALSA (`libasound.so.2`, which PipeWire and PulseAudio desktops provide); without it the game plays silently.
- Android: needs Android 8 or newer. Most phones are ARM64; pick ARM32 only for old phones. Allow installing from unknown sources when asked.
- Browser: no download, play at https://jurtbox.com/play/.

## Touch controls

For phones, phone browsers and touchscreens on Linux and Windows. They appear when you touch the screen and go away when you use the mouse or a key (on Android they are always there). SETTINGS > TOUCH can keep them on or off, and **LEFT-HANDED** puts the joystick on the right and the buttons on the left. With them switched ON, the mouse also works them, for touchscreens that only act as a mouse.

- **Joystick:** walk. **Drag anywhere else:** look.
- **Tap** something in the world to use it or place a block there; tap a creature to hit it, or a boat to get in. **Hold** to break or mine what is under your finger.
- **Jump** (arrow up) and **sneak** (arrow down, stays on until tapped again). In creative, tap jump twice to fly; the buttons become double arrows for up and down.
- The **third button** changes with what is in front of the crosshair and in your hand: sword (attack), door, touch dot (use), cube (place), apple (eat), bow (shoot), boat (board) or exit arrow (get out).
- **Hotbar:** tap to pick a slot; tap the one you hold, or the four squares, for the inventory; in survival, hold a slot to throw one of its items.
- **Top right:** pause, camera view (eye) and, online, chat (speech bubble).

In the inventory: in creative, tap a hotbar slot and then a block to put in it. In survival, tap a stack to pick it up and tap again to put it down.

SETTINGS (top right): GAME (bridging, day length, mouse/look sensitivity), GRAPHICS (FOV, view distance, fog, rainbow UI), DISPLAY (FPS limit, vsync, resolution), CONTROLS (key and mouse bindings), DEBUG, EXPERIMENTAL (shader effects, see below), TOUCH (touch controls, left-handed).

CONTROLS: tap an action, then press any key or mouse button (left, right or middle click) to bind it; Escape cancels. A key or button can only do one thing, so binding it moves it off the action that had it. MORE pages through the 33 actions, RESET ALL goes back to the defaults. Bindings are saved with the other settings. Mouse buttons only count while the cursor is locked in the game; touch controls on phones are not affected. With vsync off and the FPS limit on UNLIMITED the frame rate is not capped at all. Settings are saved and come back the next time you start the game.

Desktop (`cargo run --release`), default bindings: WASD walk, arrows look, Space jump/swim up, Left Shift sneak/get out of a boat, left click break, right click use/place, middle click pick block, 1-6 or the mouse wheel pick a slot, B inventory, X throws the held item (Ctrl+X the stack), [ and ] cycle the selected slot's block (creative), Escape pause, Tab settings, H cheats, F fly, N noclip, G scaffold, R rainbow UI, F3 debug info, T chat (online), V camera (your eyes, behind you, facing you; also in SETTINGS > DISPLAY, for phones). Change any of them in SETTINGS > CONTROLS. In item screens right-click takes half a stack or puts down one, and shift-click moves a stack across.

HACKS (top left): scaffold, speed, gravity, noclip fly, and a HUD tab with a clicks-per-second counter and on-screen WASD keys. Desktop: H opens it, 7-0 and - toggle.

## Skins

SKIN on the main menu (and on the MULTIPLAYER screen) takes a skin file in the standard Minecraft layout: a PNG of 64 x 64 pixels, or 64 x 32 for the older layout, including the outer layer (hat, jacket, sleeves). Until you import one you wear a plain default skin, its shirt coloured by your name. No Minecraft skins come with the game; use your own files. Slim (3 pixel) arms are detected from the file, and ARMS switches between slim and wide.

- **Desktop:** IMPORT lists the skin-sized PNGs in your Downloads folder, or drop one on the window.
- **Browser:** IMPORT opens the browser's file picker.
- **Android:** IMPORT lists those in Downloads; the first time, Android asks for permission to see photos and files (if you refuse and it stops asking, allow it in the app's settings).

You see your skin on your arm when your hand is empty, and on your whole body with V (or SETTINGS > DISPLAY > CAMERA). Online, the others see it too. Imported skins need jurtgame 1.1.2 on both the players' and the server's side.

## Multiplayer

MULTIPLAYER on the main menu joins a server. The server is a separate program, `jurtgame-server`
(see [Running a server](#running-a-server)), which anyone can run.

- **Joining:** type your NAME (1 to 16 letters, digits or `_`; others see it above your head), the SERVER ADDRESS (`192.168.1.20`, `play.example.com`, or with a port: `play.example.com:27615`), YOUR PASSWORD (see below) and the SERVER PASSWORD if the server has one, then JOIN. The world downloads, then you are in. The server keeps your place and your items for next time, under your name.
- **A password for your name:** the first time you join a server with a name and something typed in YOUR PASSWORD, that password is set for the name on that server. From then on, joining as that name, from any computer, needs it; a wrong one is refused, and five wrong ones in a row lock the name for a minute. Each server has its own passwords. In the game, `/password <new>` sets one later and `/password <old> <new>` changes it (nobody else sees it in the chat). A name nobody locked can be used by anyone, so set one on any server you care about. Passwords are 4 to 64 letters, digits or symbols, without spaces, and are stored on the server only as a salted hash. Servers can require one (`require_name_password`). The game does not save passwords, so it asks for them again the next time you start it.
- **Playing:** everything is shared: blocks, flowing water and lava, crops, creatures, items on the ground, chests, furnaces, signs, boats and the time of day. A chest or furnace can be open for one player at a time. Other players appear with their name and a shirt colour of their own; with PvP on, survival players can hit each other. T (or CHAT on phones) opens the chat; Enter sends, Escape closes. The pause menu has CHAT and LEAVE SERVER.
- **In a browser** the game joins servers too, through a WebSocket (see below).

### Running a server

`jurtgame-server` is its own program: no window, no sound, only a terminal. It is built from the same code as the game, so the world, creatures and saves behave the same.

```
./jurtgame-server-linux-x64                 # Linux
jurtgame-server-windows-x64.exe             # Windows: double-click, or run from a terminal
./jurtgame-server-linux-x64 --dir /srv/jurt # keep its files in another folder
```

The first start writes `server.txt` in the folder it runs in, with a note on every setting; change it and start again:

| Setting | |
|---|---|
| `name`, `motd` | The server's name and the message players get when they join |
| `port` | 27615 unless changed; players add `:port` to the address for any other |
| `max_players` | 1 to 64 |
| `password` | The server's password; empty lets anyone in |
| `require_name_password` | `true` makes every player set a password for their name |
| `gamemode` | `survival` or `creative`, for players who have not been given a mode of their own |
| `difficulty` | `peaceful`, `easy`, `normal` or `hard` |
| `keep_inventory` | `true` lets players keep what they carry when they die |
| `monsters`, `pvp` | `true` or `false` |
| `day_length` | Seconds in a day; `0` stops the time of day |
| `world` | The world file, `<world>.vgs` in the folder. A new one is made if it does not exist, with: |
| `world_type`, `world_size`, `seed` | `inland`, `island`, `floating` or `flat`; `small`, `medium` or `large`; a number or `random` |
| `autosave_minutes` | How often the world is saved (it also saves when the server stops) |
| `ops` | Names, separated by commas, who may use commands in the chat |

Commands, typed in the server's terminal or in the chat with `/` by an op (anyone may use `/list`, `/seed` and `/password`): `help`, `list`, `say <text>`, `kick <name>`, `ban <name>`, `unban <name>`, `gamemode <survival|creative|default> [name]` (one player's own mode, remembered; they need not be online), `defaultgamemode <survival|creative>` (everyone without their own), `difficulty <peaceful|easy|normal|hard>`, `keepinventory <on|off>`, `time <day|noon|night|midnight|0-1>`, `tp <name> <other name | x y z>` (`~` counts from where they are: `tp Bob ~ ~10 ~`), `summon <pig|cow|chicken|sheep|zombie|skeleton|spider> [name]`, `pvp <on|off>`, `monsters <on|off>`, `op <name>`, `deop <name>`, `save`, `stop`, and in the terminal only `resetpassword <name>`, which frees a name whose password was forgotten. Ctrl+C saves and stops too.

Files in the server's folder: `server.txt`, the world (`world.vgs`: an ordinary jurtgame save, so a world from the game's save folder can be copied in and served, and the other way round), `players/<name>.dat` (where each player was and what they had), `players/<name>.pw` (the salted hash of a name's password), `players/<name>.mode` (a game mode of their own), `banned.txt`.

Players outside your network need your public address and the server's port (TCP 27615 by default) forwarded to the server's computer on your router. Passwords travel as typed, like everything else the game sends, so for a public server use `wss` (below), which encrypts them.

### Browser players

The same port also speaks WebSocket and serves web pages, so browsers can play on a server. Put the browser version in a folder named `web` inside the server's folder (build it with `packaging/build-web.sh <server folder>/web`, see [Building](#building)). Then players open `http://<the server's address>:27615` in their browser: the game loads from the server straight into the MULTIPLAYER screen, for that server only (there is no main menu, so single player is on the website), and online it plays like the downloaded one (except that it cannot save worlds of its own to disk, see [Web](#web-play-in-a-browser)).

A page must be opened with `http://` for this: a page on `https://` (such as https://jurtbox.com/play/) may only connect to encrypted `wss://` servers, which the browser requires a real certificate for. To make a public server joinable from https pages, give it a domain and put a reverse proxy that handles the certificate in front of it. With Caddy that is the whole configuration, and certificates come by themselves:

```
play.example.com {
    reverse_proxy 127.0.0.1:27615
}
```

Browser players then type `play.example.com` as the address, from the browser game on any website. The downloaded game speaks plain TCP and does not go through the proxy: it joins at the server's own port (`play.example.com:27615`), so keep that port reachable too.

For testing without typing, `JURTGAME_JOIN=127.0.0.1 JURTGAME_NAME=Alice JURTGAME_PASSWORD=secret` joins a server as soon as the game starts, and `JURTGAME_CHAT="hello"` says something once in (with `JURTGAME_SHOT`, screenshots work online too).

## Desktop

Controls on desktop: mouse to look (the cursor is locked while playing), left click break, right click place, WASD move, Space jump, 1-6 slots, B items, H cheats, Tab settings, F3 debug, R rainbow, Esc pause. Menus free the cursor so you can click them. On Linux the game opens a native Wayland window when it can (needed for the mouse lock on compositors like niri), falling back to X11; `JURTGAME_X11=1` forces X11. Q/E and the arrow keys still work as alternatives.

## Web (play in a browser)

Play at https://jurtbox.com/play/. To build it yourself, see [Building](#building). Online play works from a server's own
page, or with a `wss` server (see [Browser players](#browser-players)).

In a browser:
- Worlds and settings are kept in the browser's storage for that website (IndexedDB). Clearing the site's data deletes them, and each browser and each website address has its own worlds. Storage is roomy (a large world is about 8 MB) but if it is full the page says so.
- There are no threads, so meshing runs on the main thread a few milliseconds per frame, and making a world takes longer (a large one a few seconds). Saves only compress what changed, so autosaves stay quick.
- Click the game to lock the mouse. Escape always unlocks it (browsers insist) and pauses the game; RESUME locks it again.
- The browser decides the frame rate (usually your monitor's refresh rate), so the FPS limit and vsync settings do nothing there. There is no QUIT button; close the tab.
- The experimental shader effects work (WebGL), at the same cost as on desktop.
- Sound starts after your first click or key press (browsers do not allow sound before that).

## Building

Everything is built with Rust (`rustup`). `Cargo.toml` sets the version, which Android shows in the app info.

**Desktop**, for the computer you are on: `cargo build --release` makes `target/release/jurtgame` and the
server, `target/release/jurtgame-server` (`.exe` on Windows). `cargo build --release --bin jurtgame` builds
only the game. The release file for a server is the same target with `server` in the name, for example
`jurtgame-server-linux-x64`. For other systems, add the target with `rustup target add <target>` and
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
builds the browser version into that folder: `index.html`, `jurtgame.wasm`, `gl.js`, `storage.js`,
`net.js` (online play) and `audio.js`. Upload the folder's contents to any static web host. Opening `index.html` straight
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
