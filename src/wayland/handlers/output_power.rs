// SPDX-License-Identifier: GPL-3.0-only

use smithay::output::Output;
use smithay::wayland::compositor::{self, SurfaceAttributes};

use crate::{
    backend::kms::Surface,
    state::{BackendData, State},
    utils::prelude::OutputExt,
    wayland::protocols::output_power::{
        OutputPowerHandler, OutputPowerState, delegate_output_power,
    },
};

pub fn set_all_surfaces_dpms_on(state: &mut State) {
    let mut changed = false;
    for surface in kms_surfaces(state) {
        if !surface.get_dpms() {
            surface.set_dpms(true);
            changed = true;
        }
    }

    if changed {
        OutputPowerState::refresh(state);

        let outputs: Vec<_> = state.common.shell.read().outputs().cloned().collect();
        for output in &outputs {
            state.common.send_frames(output, None);
        }

        // Direct drain of stuck pending frame callbacks for lock surfaces.
        // send_frames may skip delivery when surface_primary_scanout_output
        // is not yet re-established after DPMS modeset (NVIDIA blob errors).
        let shell = state.common.shell.read();
        let now = state.common.clock.now();
        if let Some(session_lock) = shell.session_lock.as_ref() {
            for output in &outputs {
                if let Some(lock_surface) = session_lock.surfaces.get(output) {
                    let stuck_callbacks =
                        compositor::with_states(lock_surface.wl_surface(), |states| {
                            let mut attrs = states.cached_state.get::<SurfaceAttributes>();
                            if attrs.current().frame_callbacks.is_empty()
                                && !attrs.pending().frame_callbacks.is_empty()
                            {
                                Some(std::mem::take(&mut attrs.pending().frame_callbacks))
                            } else {
                                None
                            }
                        });
                    if let Some(callbacks) = stuck_callbacks {
                        tracing::warn!(
                            output = output.name(),
                            count = callbacks.len(),
                            "[DPMS-ON] draining stuck pending frame callbacks for lock surface",
                        );
                        for callback in callbacks {
                            callback.done(now.as_millis() as u32);
                        }
                    }
                }
            }
        }
    }
}

fn kms_surfaces(state: &mut State) -> impl Iterator<Item = &mut Surface> {
    if let BackendData::Kms(kms_state) = &mut state.backend {
        Some(
            kms_state
                .drm_devices
                .values_mut()
                .flat_map(|device| device.inner.surfaces.values_mut()),
        )
    } else {
        None
    }
    .into_iter()
    .flatten()
}

// Get KMS `Surface` for output, and for all outputs mirroring it
fn kms_surfaces_for_output<'a>(
    state: &'a mut State,
    output: &'a Output,
) -> impl Iterator<Item = &'a mut Surface> + 'a {
    kms_surfaces(state).filter(move |surface| {
        surface.output == *output || surface.output.mirroring().as_ref() == Some(output)
    })
}

// Get KMS `Surface` for output
fn primary_kms_surface_for_output<'a>(
    state: &'a mut State,
    output: &Output,
) -> Option<&'a mut Surface> {
    kms_surfaces(state).find(|surface| surface.output == *output)
}

impl OutputPowerHandler for State {
    fn output_power_state(&mut self) -> &mut OutputPowerState {
        &mut self.common.output_power_state
    }

    fn get_dpms(&mut self, output: &Output) -> Option<bool> {
        let surface = primary_kms_surface_for_output(self, output)?;
        Some(surface.get_dpms())
    }

    fn set_dpms(&mut self, output: &Output, on: bool) {
        for surface in kms_surfaces_for_output(self, output) {
            surface.set_dpms(on);
        }
    }
}

delegate_output_power!(State);
