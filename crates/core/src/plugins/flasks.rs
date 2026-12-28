use crate::SourcePacket;

/// Olroth's Resolve trades Ward at expiry, not when the flask is used.
pub(crate) struct WardGuard {
    loss: f64,
    gain: f64,
    pub seconds: f64,
}

impl WardGuard {
    pub const STATS: [&str; 3] = [
        "local_unique_flask_lose_%_of_current_ward_when_flask_effect_ends",
        "local_unique_flask_gain_%_of_lost_ward_as_guard_when_flask_effect_ends",
        "local_unique_flask_lost_ward_gained_as_guard_duration_ms_when_flask_effect_ends",
    ];

    pub fn read(packet: &SourcePacket) -> Option<Self> {
        let [loss, gain, ms] = Self::STATS;
        let loss = packet.unique_value(loss)?;
        let gain = packet.unique_value(gain)?;
        let ms = packet.unique_value(ms)?;
        (loss > 0. && loss <= 100. && gain > 0. && ms > 0.).then_some(Self {
            loss: loss / 100.,
            gain: gain / 100.,
            seconds: ms / 1000.,
        })
    }

    pub fn exchange(&self, ward: f64) -> (f64, f64) {
        let loss = ward * self.loss;
        (loss, loss * self.gain)
    }
}
