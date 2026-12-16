//! WK10: paired end-to-end Metal latencies against the 64-lane control.
use super::{Engines, Source, Workload, sweep};
use serde_json::Value;

pub const CONTROL: u32 = 64;
pub const LANES: [u32; 4] = [16, 32, CONTROL, 128];

pub trait WidthEngines: Engines {
    /// Select a precompiled pipeline outside the timed scoring call.
    fn select_width(&mut self, lanes: u32) -> Result<(), String>;
}

pub fn plan() -> Vec<Workload> {
    super::plan(Source::Synthetic, true)
        .into_iter()
        .filter(|w| {
            w.pairs == 8192
                && matches!(
                    (w.length, w.edit_percent),
                    (Some(150), _) | (Some(1000), Some(5))
                )
        })
        .chain(
            super::plan(Source::MaizeDevelopment, true)
                .into_iter()
                .filter(|w| matches!((w.pairs, w.length), (32, Some(150)) | (256, None))),
        )
        .collect()
}

pub fn measure(
    engines: &mut impl WidthEngines,
    work: Workload,
    widths: &[u32],
    parity_verified_release: bool,
) -> Result<Vec<Value>, String> {
    let limit = engines.score_limit();
    sweep::measure(
        engines,
        work,
        widths,
        sweep::Axis::Width,
        parity_verified_release,
        |engines, lanes| {
            engines.select_width(lanes)?;
            if engines.score_limit() != limit {
                return Err(format!("score limit changed at {lanes} lanes"));
            }
            Ok(())
        },
    )
}
