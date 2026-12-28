# Plugin_FSR

AMD FSR Upscaling as an upscaler for
[Pulsar](https://github.com/Far-Beyond-Pulsar/Pulsar-Native), on any card with
Vulkan on Windows. AMD's library picks the version: FSR 4 on Radeon RX 6000
cards and later, FSR 3.1 on the others, NVIDIA's and Intel's included.

`amd.fsr` ("AMD FSR") is an optional plugin: a project adds it, the engine does
not ship it, and Pulsar builds and runs the same without it. Where FSR cannot
run (DirectX 12, Linux, a missing library), the frame keeps Helio's own
upscaler.

**State:** FSR (version 3.1.6) runs on an RTX 4090 and an RTX 3060 on Windows. In a
drawn scene from 640x360 to 1280x720 it comes out with about 60 % of the error
of a stretched picture while that is still, and only a little better than it on
thin lines that move. In two of Pulsar's example levels at 1920x1080 on the RTX
3060 it costs what Helio's own upscaler does, or up to 0.6 ms less at the
performance setting, and its picture is softer. Not tried yet: FSR inside the
editor's window or a packaged game, and FSR 4, which needs a Radeon card.

## What it owns

| Crate | Path | What |
|---|---|---|
| `fsr_plugin` | `./` (`src/`) | The plugin's root crate. It registers the feature and the settings, and joins the engine's side with FSR (`src/fsr.rs`). |
| `fsr_ffx` | `ffx/` | FSR on AMD's signed library (FidelityFX SDK 2.4.0) for a wgpu device on Vulkan. It loads the library while the program runs, so nothing of AMD's is needed to build. The only code that touches it. |

What FSR reads of the frame (motion without the camera's jitter, the jitter,
the reactive mask) and what becomes of its output is Helio's
`helio-pass-external-upscaler`, the same for every vendor's upscaler and tested
there with a stand-in.

Any render scale works. The history is kept while the render size changes, up
to the largest seen so far, and starts again above it.

## Adding it to a project

1. Clone this repository into the project as `extensions/fsr`.
2. In the editor's Extensions window, allow the project's plugins, then choose
   "Read the license" on AMD FSR. The editor shows [AMD's licence](#amds-licence),
   and once you accept it downloads the library from AMD's own repository
   (about 36 MB) and checks both files. Until then the project builds and runs
   without the plugin.
3. Play and Build & Run then link it into the game. "Build for the editor", in
   the same window, loads it into the editor's viewport too (an editor built
   from source only).

`FSR_SDK` may name the `Kits/FidelityFX` folder of a FidelityFX SDK 2.4.0 to use
in place of the downloaded files.

FSR draws while Upscaling is on in the project's rendering settings (Quality),
at the percentage chosen there. Its own switch is "Use FSR", under "AMD FSR", on
by default. In a project that also has NVIDIA's DLSS (`nvidia.dlss`), DLSS draws
on the cards that run it and FSR on the others. To leave the plugin out of a
build, turn `amd.fsr` off in `Pulsar.toml` (`[plugins]`).

The engine must run on Vulkan. The log says which FSR draws and at what size
(`FSR ...: [1280, 720] to [1920, 1080]`), or why it does not.

### Shipping a game with it

Packaging copies `amd_fidelityfx_loader_vk.dll` and
`amd_fidelityfx_upscaler_vk.dll` beside the executable, with AMD's licence as
`Licenses/amd.fsr-sdk.txt`.

## AMD's logo

The AMD FSR logo (`credits/amd-fsr.png`) is the property of Advanced Micro
Devices, Inc. It is not covered by this repository's licence.

## AMD's licence

None of AMD's files are in this repository. The library comes under
[the SDK's licence](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/blob/v2.4.0/Kits/FidelityFX/docs/license.md),
whose list of files under the MIT licence includes the signed libraries: they
may be shipped in a game, with the licence's text, which packaging adds. The
declarations in `ffx/src/ffi.rs` follow AMD's MIT headers and carry their notice.

## Testing

The crates take Pulsar-Native's workspace dependencies, so they build as members
of its workspace: copy this repository to `plugins/.project/fsr` in a
Pulsar-Native checkout (Git ignores that folder) and add `plugins/.project/fsr`
and `plugins/.project/fsr/ffx` to `members` in its `Cargo.toml`, without
committing that. Then:

```bash
# The tests load the engine's implementation libraries: build them together.
IMPL="-p scenedb_impl -p profiling_impl -p pulsar_workspace_hack --features scenedb_impl/gpu"
cargo check -p fsr_plugin --no-default-features    # as a dedicated server builds it
cargo test -p fsr_plugin $IMPL -- --nocapture
```

With AMD's library there, on Windows, the tests also draw with FSR and measure it
against the truth (Helio's `helio_pass_external_upscaler::conformance`), and skip
that elsewhere. `UPSCALER_REQUIRED=1` makes them fail instead of skipping.

To compare it with the engine's own upscaler, and with DLSS, on a project's
level, from the Pulsar-Native checkout:

```bash
tools/upscaler_bench.sh assets/examples/voxel_building <output folder> <this repository> <Plugin_DLSS>
```

## Licence

MPL-2.0, as the rest of Pulsar (`LICENSE`). It covers this repository's files,
not AMD's.
