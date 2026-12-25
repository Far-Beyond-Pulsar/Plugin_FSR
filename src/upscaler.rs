//! FSR among the engine's upscalers, and the setting that asks for it.

use engine_backend::subsystems::render::RenderFeatureRegistration;
use engine_backend::subsystems::render::helio_renderer::project_settings;
use helio_frame_api::upscale::UpscalerChoice;
use helio_pass_external_upscaler::ExternalUpscaler;
use helio_settings::{Group, toggle};
use pulsar_settings::project::rendering::SettingsGroupRegistration;

const ID: &str = "amd.fsr";

/// Enabling the plugin asks for FSR.
static SETTINGS: Group = Group {
    key: "fsr",
    title: "AMD FSR",
    description: "Rebuilds the full picture from smaller frames",
    settings: &[toggle(
        "enabled",
        "Use FSR",
        "Quality",
        true,
        "Rebuild the picture with AMD FSR while Upscaling is on (Rendering, Quality), at the \
         percentage chosen there. It needs Windows and Vulkan, and draws with FSR 4 on Radeon RX \
         6000 cards and later and with FSR 3.1 on the others. A project that also uses DLSS keeps \
         DLSS on the cards that run it",
    )],
};

pub fn register(p: &mut pulsar_plugins::PluginBuilder) {
    p.add(RenderFeatureRegistration {
        origin: p.origin(),
        features,
        configure,
    });
    p.add(SettingsGroupRegistration {
        origin: p.origin(),
        group: &SETTINGS,
    });
}

fn features() -> helio_feature_api::FeatureSet {
    helio_feature_api::FeatureSet::new().with(ExternalUpscaler {
        id: ID,
        name: "FSR",
        engine: crate::fsr::engine(),
    })
}

fn configure(mut config: helio::RendererConfig) -> helio::RendererConfig {
    if project_settings::resolved(&SETTINGS).bool("enabled") {
        config.features.edit::<UpscalerChoice>().otherwise(ID);
    }
    config
}
