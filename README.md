# rwb — Rust Web Browser

A minimal, keyboard-driven web browser built from scratch in Rust.
Inspired by the Unix philosophy: do one thing well, stay composable,
and never get in the user's way.

## Philosophy

| Principle | How rwb applies it |
|-----------|--------------------|
| **Small, sharp tools** | Each module (DOM, network, parser, renderer) is independent and testable. |
| **Text is the universal interface** | Config is plain TOML; pages degrade to readable text. |
| **Keyboard-first** | Vi-style keybindings — no mouse required. |
| **Transparency** | `RUST_LOG=rwb=debug` shows every fetch, parse, and render step. |
| **Composability** | Library crate (`rwb`) exposes all internals; the binary is a thin shell. |

## Quick start

```sh
# Build
cargo build --release

# Run
./target/release/rwb https://example.com

# Run with debug logging
RUST_LOG=rwb=debug ./target/release/rwb
```

## Keybindings

| Key | Action |
|-----|--------|
| `o` | Open URL (focus address bar) |
| `j` / `k` | Scroll down / up |
| `d` / `u` | Half-page down / up |
| `gg` / `G` | Top / bottom of page |
| `H` | Back |
| `L` | Forward |
| `r` | Reload |
| `t` | New tab |
| `x` | Close tab |
| `J` / `K` | Next / previous tab |
| `:` | Command mode |
| `Esc` | Cancel / return to normal mode |
| `q` | Quit |

## Configuration

rwb reads `$XDG_CONFIG_HOME/rwb/config.toml` (defaults to `~/.config/rwb/config.toml`).

```toml
[general]
homepage = "https://example.com"
search_engine = "https://duckduckgo.com/?q={}"
download_dir = "~/Downloads"

[appearance]
font_size = 16.0
monospace = false
dark_mode = true

[network]
timeout_secs = 30
max_redirects = 10
user_agent = "rwb/0.1"

[keybindings]
# Override defaults here
# scroll_down = "j"
# scroll_up   = "k"
```

## Architecture

```
src/
├── main.rs          # CLI entry point — thin shell over the library
├── lib.rs           # Public API re-exports
├── app.rs           # eframe application, UI chrome, event loop
├── config.rs        # XDG config loading & defaults (TOML)
├── dom.rs           # DOM tree data structures
├── network.rs       # HTTP client (reqwest, async channel)
├── parser.rs        # HTML → DOM via html5ever
├── renderer.rs      # DOM → egui draw commands
├── style.rs         # CSS property types & cascade stubs
└── tab.rs           # Per-tab state machine (Loading / Ready / Error)
```

## License

MIT — see [LICENSE](LICENSE).
