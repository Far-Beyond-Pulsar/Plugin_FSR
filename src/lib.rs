//! AMD FSR (`amd.fsr`): the plugin's root crate.
//!
//! The engine hands an outside upscaler the frame
//! (`helio-pass-external-upscaler`); [`fsr`] is FSR on AMD's library, the only
//! code that touches it. This file registers it and the plugin's settings.

pulsar_plugins::installed!("pulsar-plugin.toml", build);

#[cfg(all(feature = "gpu", any(windows, target_os = "linux")))]
mod fsr;
#[cfg(all(feature = "gpu", any(windows, target_os = "linux")))]
mod upscaler;

/// Everything the plugin registers.
pub fn build(p: &mut pulsar_plugins::PluginBuilder) {
    #[cfg(all(feature = "gpu", any(windows, target_os = "linux")))]
    upscaler::register(p);
    #[cfg(not(all(feature = "gpu", any(windows, target_os = "linux"))))]
    let _ = p;
}

// The plugin as a library of its own, loaded by the editor.
#[cfg(feature = "dll")]
plugin_editor_api::export_library_plugin!();
