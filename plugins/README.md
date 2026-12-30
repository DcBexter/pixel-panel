# Plugins

A plugin is a shared library (`.dll` on Windows, `.so` on Linux) that opens more picture formats, adds effects, or both. It can be written in any language that can export C functions.

## Install one

Put the file into one of these folders and start Pixel Panel again. **Options → Plugins** lists what was found and switches single plugins off.

| | Windows | Linux |
|---|---|---|
| For you | `%APPDATA%\Pixel Panel\Plugins` | `~/.config/pixel-panel/Plugins` |
| With the program | `Plugins` beside `Pixel-Panel.exe` | `/usr/lib/pixel-panel/Plugins` |

A plugin runs with the same rights as the program. Only install those you trust. Libraries right beside `Pixel-Panel.exe` are not loaded, only those in the folders above.

On Windows, libraries that a plugin needs are looked for beside the plugin and in the system folder, nowhere else.

## Write one

The quickest way is to copy [`effects`](effects/src/lib.rs), about 100 lines of Rust. [`svg`](svg/src/lib.rs) shows how to open a format.

`cargo build` builds these two as well, and `cargo run` then loads them from where cargo has put them. A release build looks only into the folders above, so for `cargo run --release` copy them into `target/release/Plugins` first:

```
cargo build --release
mkdir target/release/Plugins
cp target/release/*pixel_panel_*.dll target/release/Plugins    # .so on Linux
```

```c
#include <stdint.h>
#include <stddef.h>

typedef struct {
    uint32_t    abi;      /* 1 */
    const char *name;     /* all texts: UTF-8, end with 0, stay valid */
    const char *version;
    const char *text;     /* one line: what it does */
    const char *endings;  /* "svg;svgz", without dots; "" for none */
    const char *effects;  /* "Vignette;Film grain"; "" for none */
} Info;

typedef struct {
    uint32_t width, height;
    uint8_t *pixels;      /* RGBA, 8 bits each, top row first, no gaps */
    size_t   len;         /* width * height * 4 */
} Picture;

/* needed */
const Info *pp_info(void);

/* for formats: data is the whole file. 0 = worked, everything else: it cannot be opened */
int32_t pp_load(const uint8_t *data, size_t len, Picture *out);

/* for effects: index counts from 0 in the order of Info.effects, strength is 1 to 100 */
int32_t pp_effect(uint32_t index, int32_t strength, const Picture *from, Picture *out);

/* frees the pixels of a picture that this plugin has made */
void pp_free(Picture *picture);
```

- The plugin allocates `out->pixels`. Pixel Panel copies the picture and then calls `pp_free`.
- `from` may only be read.
- `pp_load` runs in processes of its own, several at the same time and each for one file after the other. A process gets at most 4 GB of memory, less when less is free, and about a minute for each file. What it prints is not seen.
- `pp_effect` runs in the program itself, from several threads at the same time.
- `pp_load` gets files that may be broken. Check them, and never let an exception or panic leave the function.
- A plugin with another `abi` number is listed, but not used.

The names of effects can be translated: put `Vignette=…` into a file in the `Languages` folder.
