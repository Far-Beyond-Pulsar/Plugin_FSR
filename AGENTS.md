# Plugin_FSR

`amd.fsr`: AMD FSR Upscaling as one of Helio's upscalers. An optional plugin a
project puts in its `extensions/` folder; Pulsar-Native does not vendor it (see `README.md`).

## Required for every agent

Before reading, designing, editing, reviewing or briefing any change here,
load the **`helio-architecture`** skill. Its single source is Helio's
[`.agents/skills/helio-architecture/SKILL.md`](https://github.com/Far-Beyond-Pulsar/Helio/blob/main/.agents/skills/helio-architecture/SKILL.md); in a Pulsar-Native
checkout it is at `crates/renderer/helio/.agents/skills/helio-architecture/SKILL.md`.
That applies to bug fixes, perf work, tests and small changes too.

Follow the skill's steps in order and end with its report section (Design,
AAA comparison, Deleted, Verified). Anything you brief (a subagent, another
session or another agent) must load the skill too. The skill is the single
source of these rules: this file only points to it, so change the skill
rather than copying rules here.

## Rules of this repository

- Never commit AMD's libraries: the editor downloads them once the user accepts the licence.
- `ffx/` is the only crate that touches the library, and `ffx/src/ffi.rs` the only file that
  declares its interface. The size and offset asserts there are of AMD's headers for the pinned
  version: check a new version's headers with a C++ compiler before changing them. What FSR is
  handed of the frame is Helio's (`helio-pass-external-upscaler`), shared with every vendor's
  upscaler: a change there is a change for all of them.
- The SDK's version and files are pinned in `pulsar-plugin.toml` (`[[external]]`), with sizes and
  hashes. A new version changes them there and `UPSCALER_VERSION`.
- The engine and Helio never name FSR as an upscaler: they meet it through
  `helio_frame_api::upscale` and the plugin registry. The engine only opens its device with the
  shader features AMD's library picks by, where the card has them
  (`engine_backend::services::device_extensions::SHADERS`).

## Docs

| File | What |
|---|---|
| `README.md` | What it needs, how to build, test and ship it, AMD's licence |
| [Pulsar docs, plugin system](https://github.com/Far-Beyond-Pulsar/docs/blob/main/public/docs/engine-dev/foundations/plugin-system.md), "A project's own plugins" and "A vendor's files" | How a project's plugin is found, allowed, built and loaded |
| [Helio `docs/architecture/rendering.md`](https://github.com/Far-Beyond-Pulsar/Helio/blob/main/docs/architecture/rendering.md) | The frame, and where an upscaler sits in it |

## Key commands

`README.md`, "Testing".
