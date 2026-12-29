# Cthux

**Cthux** ("kuh-thux"): Cthulhu + tmux. A visual, flowchart-style terminal session manager.

- **Tagline:** *tmux, but it dreams.*
- **Alt:** *That is not dead which can eternal run.*

## Visual language: tentacles

| Element | Name |
|---|---|
| Session node | Tentacle |
| Edge between nodes | Tendril |
| Node ports | Suckers |
| Canvas | The Non-Euclidean Plane |

## System and CLI: Mythos

| Concept | Name |
|---|---|
| CLI binary | `cthux` |
| Daemon | R'lyeh (`rlyehd`) |
| Attach | `cthux rise <session>` |
| Detach | `cthux fhtagn` |
| Kill | `cthux banish <session>` |
| Broadcast input | `cthux chant` |
| Logs | Whispers (`cthux whispers <session>`) |
| Saved layout | Ritual (`cthux ritual save` / `cthux ritual summon`) |
| Config | `~/.config/cthux/necronomicon.toml` |
| Plugins | Cults |
| Resource monitor | Sanity meter |

**Session states:** attached = *risen*, detached = *dreaming*, crashed = *succumbed to madness*.
**High load:** status bar shows `Sanity: 12%`.

## Logo

A `>_` prompt whose underscore is a tentacle curling up. The masters are in `app/src-tauri/icon-src`; `app/scripts/make-icons.sh` makes every size.

- Abyssal teal `#0f3b3a` (background)
- Bioluminescent green `#39ff9f` (edges, prompts)
- Bone white `#ece6d6` (text)
