//! Ride energy accounting from explicitly directed battery-current evidence.

use crate::{BatteryCurrent, Measured, RideOperatingState, ValueQuality, ValueSource, Voltage};

/// Charger connection evidence supplied by the active protocol adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PluggedState {
    /// No trustworthy charger connection state is available.
    Unknown,
    /// The vehicle explicitly reports no connected charger.
    Disconnected,
    /// The vehicle explicitly reports an attached charger.
    Connected,
}

/// One ordered battery observation from a ride timeline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideEnergySample {
    /// Milliseconds since ride start.
    pub elapsed_ms: u64,
    /// Stable identity for the currently observed pack, when available.
    pub pack_id: Option<u32>,
    /// Pack voltage at the same observation time as `current`.
    pub voltage: Option<Measured<Voltage>>,
    /// Physical current direction and magnitude; unknown direction is retained as unknown.
    pub current: Option<Measured<BatteryCurrent>>,
    /// Resolved operating context. Riding current-in is regenerative energy.
    pub operating_state: RideOperatingState,
    /// Explicit charger connection evidence.
    pub plugged: PluggedState,
}

/// Energy flow established for one sample.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnergyFlow {
    /// Battery current leaves the pack.
    Used,
    /// Battery current enters the pack while riding.
    Regenerated,
    /// Battery current enters a stationary, explicitly plugged-in pack.
    Recharged,
    /// A measured zero current.
    Zero,
    /// Evidence is insufficient or contradictory.
    Unknown,
}

/// Why an adjacent interval was not included in energy totals.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnknownIntervalReason {
    /// The elapsed timestamps are duplicate, reversed, or otherwise invalid.
    InvalidTime,
    /// The interval exceeds the configured maximum gap.
    GapTooLarge,
    /// A voltage or current sample is absent or lacks usable provenance.
    MissingOrUntrustedSample,
    /// Current direction or charger context is ambiguous.
    AmbiguousFlow,
    /// Pack identity changed or cannot be matched across the interval.
    PackChangedOrUnknown,
    /// Electrical values or checked arithmetic were outside supported ranges.
    AnomalousValue,
}

/// Quality reason attached to a sample that could not be classified as energy flow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnknownSampleReason {
    /// No current observation was supplied.
    MissingCurrent,
    /// Current or voltage was estimated or marked inferred.
    UntrustedMeasurement,
    /// Current magnitude is known but direction is not established.
    AmbiguousCurrentDirection,
    /// Current direction conflicts with the connected charger and riding context.
    ContradictoryContext,
    /// Incoming current has no admitted riding or charger context.
    AmbiguousOperatingContext,
    /// A nonzero current lacks positive usable pack voltage.
    MissingOrInvalidVoltage,
}

/// Qualified external charging interval bounds in milliseconds from ride start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChargeSession {
    /// First observed sample in this uninterrupted qualified charge session.
    pub start_elapsed_ms: u64,
    /// Last observed sample in the session; may equal the start for a single sample.
    pub end_elapsed_ms: u64,
    /// Integrated energy delivered during the session, or unknown if any span was unqualified.
    pub recharged_uwh: Option<u64>,
}

/// Accumulated ride energy and source-quality evidence.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideEnergySummary {
    /// Whether any usable electrical-flow sample was observed.
    pub has_qualified_observation: bool,
    /// Total energy leaving the pack, in micro-watt-hours.
    pub used_uwh: u64,
    /// Total energy entering the pack while riding, in micro-watt-hours.
    pub regenerated_uwh: u64,
    /// Total energy entering the pack during qualified plugged-in charging, in micro-watt-hours.
    pub recharged_uwh: u64,
    /// Signed net energy change at the pack: recharge + regen - used, in micro-watt-hours.
    pub net_change_uwh: i64,
    /// Adjacent sample intervals included in energy totals.
    pub qualified_interval_count: u64,
    /// Adjacent sample intervals withheld from totals, grouped by reason.
    pub unknown_interval_counts: Vec<(UnknownIntervalReason, u64)>,
    /// Independently bounded qualified plugged-in charge sessions.
    pub charge_sessions: Vec<ChargeSession>,
    /// Counts for each directly classified sample flow, including measured zero.
    pub used_sample_count: u64,
    /// Count of regenerative current observations.
    pub regenerated_sample_count: u64,
    /// Count of plugged charging current observations.
    pub recharged_sample_count: u64,
    /// Count of valid observed zero-current samples.
    pub zero_sample_count: u64,
    /// Count of ambiguous, missing, or anomalous current observations.
    pub unknown_sample_count: u64,
    /// Unknown sample evidence grouped by cause.
    pub unknown_sample_reasons: Vec<(UnknownSampleReason, u64)>,
}

/// Stateful accumulator for ordered ride battery observations.
#[derive(Clone, Debug)]
pub struct RideEnergyTracker {
    max_interval_ms: u64,
    previous: Option<RideEnergySample>,
    summary: RideEnergySummary,
    active_charge_start_ms: Option<u64>,
    active_charge_end_ms: Option<u64>,
    active_charge_energy_uwh: Option<u64>,
    active_charge_has_interval: bool,
    active_charge_remainder: u64,
    flow_remainders: [u64; 2],
}

impl RideEnergyTracker {
    /// Creates an accumulator. Intervals longer than `max_interval_ms` remain unknown.
    #[must_use]
    pub fn new(max_interval_ms: u64) -> Self {
        Self {
            max_interval_ms,
            previous: None,
            summary: RideEnergySummary::default(),
            active_charge_start_ms: None,
            active_charge_end_ms: None,
            active_charge_energy_uwh: None,
            active_charge_has_interval: false,
            active_charge_remainder: 0,
            flow_remainders: [0; 2],
        }
    }

    /// Consumes one sample in timeline order.
    pub fn observe(&mut self, sample: RideEnergySample) {
        let flow = classify_flow(sample);
        if flow == EnergyFlow::Recharged
            && let Some(previous) = self.previous
            && classify_flow(previous) == EnergyFlow::Recharged
            && interval_issue(previous, sample, self.max_interval_ms).is_some()
        {
            self.finish_charge_session();
        }
        match flow {
            EnergyFlow::Used => {
                self.summary.used_sample_count = self.summary.used_sample_count.saturating_add(1);
            }
            EnergyFlow::Regenerated => {
                self.summary.regenerated_sample_count =
                    self.summary.regenerated_sample_count.saturating_add(1);
            }
            EnergyFlow::Recharged => {
                self.summary.recharged_sample_count =
                    self.summary.recharged_sample_count.saturating_add(1);
                self.active_charge_start_ms.get_or_insert(sample.elapsed_ms);
                self.active_charge_end_ms = Some(sample.elapsed_ms);
                self.active_charge_energy_uwh.get_or_insert(0);
            }
            EnergyFlow::Zero => {
                self.summary.zero_sample_count = self.summary.zero_sample_count.saturating_add(1);
            }
            EnergyFlow::Unknown => {
                self.summary.unknown_sample_count =
                    self.summary.unknown_sample_count.saturating_add(1);
            }
        }
        if flow != EnergyFlow::Unknown {
            self.summary.has_qualified_observation = true;
        } else if let Some(reason) = unknown_sample_reason(sample) {
            if let Some((_, count)) = self
                .summary
                .unknown_sample_reasons
                .iter_mut()
                .find(|(known, _)| *known == reason)
            {
                *count = count.saturating_add(1);
            } else {
                self.summary.unknown_sample_reasons.push((reason, 1));
            }
        }

        if let Some(previous) = self.previous {
            self.accumulate_interval(previous, sample);
        }
        if flow != EnergyFlow::Recharged {
            self.finish_charge_session();
        }
        self.previous = Some(sample);
    }

    /// Returns the current summary, including any open charge session.
    #[must_use]
    pub fn summary(&self) -> RideEnergySummary {
        let mut summary = self.summary.clone();
        if let (Some(start_elapsed_ms), Some(end_elapsed_ms)) =
            (self.active_charge_start_ms, self.active_charge_end_ms)
        {
            summary.charge_sessions.push(ChargeSession {
                start_elapsed_ms,
                end_elapsed_ms,
                recharged_uwh: if self.active_charge_has_interval {
                    self.active_charge_energy_uwh
                } else {
                    None
                },
            });
        }
        summary.net_change_uwh = signed_net(
            summary.recharged_uwh,
            summary.regenerated_uwh,
            summary.used_uwh,
        );
        summary
    }

    fn accumulate_interval(&mut self, previous: RideEnergySample, current: RideEnergySample) {
        if let Some(reason) = interval_issue(previous, current, self.max_interval_ms) {
            self.record_unknown(reason);
        } else {
            let previous_flow = classify_flow(previous);
            let current_flow = classify_flow(current);
            if previous_flow != current_flow || !flow_integrates(previous_flow) {
                self.record_unknown(UnknownIntervalReason::AmbiguousFlow);
                return;
            }
            let Some(previous_power_microwatts) = sample_power_microwatts(previous) else {
                self.record_unknown(UnknownIntervalReason::AnomalousValue);
                return;
            };
            let Some(current_power_microwatts) = sample_power_microwatts(current) else {
                self.record_unknown(UnknownIntervalReason::AnomalousValue);
                return;
            };
            let duration_ms = current.elapsed_ms - previous.elapsed_ms;
            let energy_numerator = (u128::from(previous_power_microwatts)
                + u128::from(current_power_microwatts))
            .checked_mul(u128::from(duration_ms))
            .and_then(|value| value.checked_add(u128::from(self.remainder(previous_flow))));
            let Some(energy_numerator) = energy_numerator else {
                self.record_unknown(UnknownIntervalReason::AnomalousValue);
                return;
            };
            let Some(energy_uwh) = u64::try_from(energy_numerator / 7_200_000).ok() else {
                self.record_unknown(UnknownIntervalReason::AnomalousValue);
                return;
            };
            self.set_remainder(
                previous_flow,
                u64::try_from(energy_numerator % 7_200_000).unwrap_or_default(),
            );
            self.add_energy(previous_flow, energy_uwh);
            if previous_flow == EnergyFlow::Recharged
                && let Some(session_energy) = self.active_charge_energy_uwh.as_mut()
            {
                *session_energy = session_energy.saturating_add(energy_uwh);
                self.active_charge_has_interval = true;
            }
            self.summary.qualified_interval_count =
                self.summary.qualified_interval_count.saturating_add(1);
            self.summary.has_qualified_observation = true;
        }
    }

    fn add_energy(&mut self, flow: EnergyFlow, energy_uwh: u64) {
        let total = match flow {
            EnergyFlow::Used => &mut self.summary.used_uwh,
            EnergyFlow::Regenerated => &mut self.summary.regenerated_uwh,
            EnergyFlow::Recharged => &mut self.summary.recharged_uwh,
            EnergyFlow::Zero | EnergyFlow::Unknown => return,
        };
        *total = total.saturating_add(energy_uwh);
    }

    fn remainder(&self, flow: EnergyFlow) -> u64 {
        match flow {
            EnergyFlow::Used => self.flow_remainders[0],
            EnergyFlow::Regenerated => self.flow_remainders[1],
            EnergyFlow::Recharged => self.active_charge_remainder,
            EnergyFlow::Zero | EnergyFlow::Unknown => 0,
        }
    }

    fn set_remainder(&mut self, flow: EnergyFlow, remainder: u64) {
        match flow {
            EnergyFlow::Used => self.flow_remainders[0] = remainder,
            EnergyFlow::Regenerated => self.flow_remainders[1] = remainder,
            EnergyFlow::Recharged => self.active_charge_remainder = remainder,
            EnergyFlow::Zero | EnergyFlow::Unknown => {}
        }
    }

    fn record_unknown(&mut self, reason: UnknownIntervalReason) {
        if let Some((_, count)) = self
            .summary
            .unknown_interval_counts
            .iter_mut()
            .find(|(known, _)| *known == reason)
        {
            *count = count.saturating_add(1);
        } else {
            self.summary.unknown_interval_counts.push((reason, 1));
        }
    }

    fn finish_charge_session(&mut self) {
        if let (Some(start_elapsed_ms), Some(end_elapsed_ms)) = (
            self.active_charge_start_ms.take(),
            self.active_charge_end_ms.take(),
        ) {
            self.summary.charge_sessions.push(ChargeSession {
                start_elapsed_ms,
                end_elapsed_ms,
                recharged_uwh: if self.active_charge_has_interval {
                    self.active_charge_energy_uwh.take()
                } else {
                    self.active_charge_energy_uwh = None;
                    None
                },
            });
            self.active_charge_has_interval = false;
            self.active_charge_remainder = 0;
        }
    }
}

fn classify_flow(sample: RideEnergySample) -> EnergyFlow {
    let Some(current) = sample.current.filter(is_usable) else {
        return EnergyFlow::Unknown;
    };
    if current.value != BatteryCurrent::Zero
        && !sample
            .voltage
            .is_some_and(|voltage| is_usable(&voltage) && voltage.value.as_millivolts() > 0)
    {
        return EnergyFlow::Unknown;
    }
    match current.value {
        BatteryCurrent::Zero => EnergyFlow::Zero,
        BatteryCurrent::Out(_) => EnergyFlow::Used,
        BatteryCurrent::In(_)
            if sample.operating_state == RideOperatingState::Riding
                && sample.plugged != PluggedState::Connected =>
        {
            EnergyFlow::Regenerated
        }
        BatteryCurrent::In(_)
            if sample.plugged == PluggedState::Connected
                && sample.operating_state != RideOperatingState::Riding =>
        {
            EnergyFlow::Recharged
        }
        BatteryCurrent::In(_) | BatteryCurrent::Unknown(_) => EnergyFlow::Unknown,
    }
}

fn flow_integrates(flow: EnergyFlow) -> bool {
    match flow {
        EnergyFlow::Used | EnergyFlow::Regenerated | EnergyFlow::Recharged | EnergyFlow::Zero => {
            true
        }
        EnergyFlow::Unknown => false,
    }
}

fn unknown_sample_reason(sample: RideEnergySample) -> Option<UnknownSampleReason> {
    let Some(current) = sample.current else {
        return Some(UnknownSampleReason::MissingCurrent);
    };
    if !is_usable(&current) {
        return Some(UnknownSampleReason::UntrustedMeasurement);
    }
    if let BatteryCurrent::Unknown(_) = current.value {
        return Some(UnknownSampleReason::AmbiguousCurrentDirection);
    }
    if let BatteryCurrent::In(_) = current.value
        && sample.operating_state == RideOperatingState::Riding
        && sample.plugged == PluggedState::Connected
    {
        return Some(UnknownSampleReason::ContradictoryContext);
    }
    if let BatteryCurrent::In(_) = current.value
        && sample.operating_state != RideOperatingState::Riding
        && sample.plugged != PluggedState::Connected
    {
        return Some(UnknownSampleReason::AmbiguousOperatingContext);
    }
    if current.value != BatteryCurrent::Zero
        && !sample
            .voltage
            .as_ref()
            .is_some_and(|voltage| is_usable(voltage) && voltage.value.as_millivolts() > 0)
    {
        return Some(UnknownSampleReason::MissingOrInvalidVoltage);
    }
    None
}

fn interval_issue(
    previous: RideEnergySample,
    current: RideEnergySample,
    max_interval_ms: u64,
) -> Option<UnknownIntervalReason> {
    let Some(duration_ms) = current.elapsed_ms.checked_sub(previous.elapsed_ms) else {
        return Some(UnknownIntervalReason::InvalidTime);
    };
    if duration_ms == 0 {
        return Some(UnknownIntervalReason::InvalidTime);
    }
    if duration_ms > max_interval_ms {
        return Some(UnknownIntervalReason::GapTooLarge);
    }
    if previous.pack_id.is_none()
        || current.pack_id.is_none()
        || previous.pack_id != current.pack_id
    {
        return Some(UnknownIntervalReason::PackChangedOrUnknown);
    }
    if !previous.voltage.as_ref().is_some_and(is_usable)
        || !current.voltage.as_ref().is_some_and(is_usable)
        || !previous.current.as_ref().is_some_and(is_usable)
        || !current.current.as_ref().is_some_and(is_usable)
    {
        return Some(UnknownIntervalReason::MissingOrUntrustedSample);
    }
    if classify_flow(previous) == EnergyFlow::Unknown
        || classify_flow(current) == EnergyFlow::Unknown
    {
        return Some(UnknownIntervalReason::AmbiguousFlow);
    }
    None
}

fn is_usable<T>(value: &Measured<T>) -> bool {
    value.quality == ValueQuality::Known && value.source != ValueSource::Estimated
}

fn sample_power_microwatts(sample: RideEnergySample) -> Option<u64> {
    let voltage_mv = sample.voltage?.value.as_millivolts();
    let current_ma = sample.current?.value.magnitude_milliamps();
    if voltage_mv <= 0 {
        return None;
    }
    u64::from(u32::try_from(voltage_mv).ok()?).checked_mul(u64::from(current_ma))
}

fn signed_net(recharged: u64, regenerated: u64, used: u64) -> i64 {
    let incoming = i128::from(recharged) + i128::from(regenerated);
    let net = incoming - i128::from(used);
    i64::try_from(net).unwrap_or(if net.is_negative() {
        i64::MIN
    } else {
        i64::MAX
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(
        at: u64,
        current: BatteryCurrent,
        context: RideOperatingState,
        plugged: PluggedState,
    ) -> RideEnergySample {
        RideEnergySample {
            elapsed_ms: at,
            pack_id: Some(1),
            voltage: Some(Measured::reported(Voltage::from_volts(100))),
            current: Some(Measured::reported(current)),
            operating_state: context,
            plugged,
        }
    }

    #[test]
    fn accounts_use_regen_and_plugged_pause_charge_separately() {
        let mut tracker = RideEnergyTracker::new(10_000_000);
        tracker.observe(sample(
            0,
            BatteryCurrent::current_out(10_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        ));
        tracker.observe(sample(
            3_600_000,
            BatteryCurrent::current_out(10_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        ));
        tracker.observe(sample(
            3_601_000,
            BatteryCurrent::current_in(5_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        ));
        tracker.observe(sample(
            3_602_000,
            BatteryCurrent::current_in(5_000),
            RideOperatingState::Parked,
            PluggedState::Connected,
        ));
        tracker.observe(sample(
            7_202_000,
            BatteryCurrent::current_in(5_000),
            RideOperatingState::Parked,
            PluggedState::Connected,
        ));

        let summary = tracker.summary();
        assert_eq!(summary.used_uwh, 1_000_000_000);
        assert_eq!(summary.regenerated_uwh, 0);
        assert_eq!(summary.recharged_uwh, 500_000_000);
        assert_eq!(summary.net_change_uwh, -500_000_000);
        assert_eq!(
            summary.charge_sessions,
            vec![ChargeSession {
                start_elapsed_ms: 3_602_000,
                end_elapsed_ms: 7_202_000,
                recharged_uwh: Some(500_000_000),
            }]
        );
    }

    #[test]
    fn missing_samples_downhill_and_pack_change_remain_distinct() {
        let mut tracker = RideEnergyTracker::new(10_000);
        tracker.observe(sample(
            0,
            BatteryCurrent::current_in(5_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        ));
        tracker.observe(sample(
            1_000,
            BatteryCurrent::current_in(5_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        ));
        let mut missing = sample(
            2_000,
            BatteryCurrent::current_out(5_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        );
        missing.current = None;
        tracker.observe(missing);
        tracker.observe(sample(
            3_000,
            BatteryCurrent::current_out(5_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        ));
        let mut swapped = sample(
            4_000,
            BatteryCurrent::current_out(5_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        );
        swapped.pack_id = Some(2);
        tracker.observe(swapped);

        let summary = tracker.summary();
        assert!(summary.regenerated_uwh > 0);
        assert_eq!(summary.unknown_sample_count, 1);
        assert!(
            summary
                .unknown_interval_counts
                .contains(&(UnknownIntervalReason::MissingOrUntrustedSample, 2))
        );
        assert!(
            summary
                .unknown_interval_counts
                .contains(&(UnknownIntervalReason::PackChangedOrUnknown, 1))
        );
    }

    #[test]
    fn missing_direction_and_voltage_rebound_do_not_establish_charge() {
        let mut tracker = RideEnergyTracker::new(10_000);
        let mut unknown_direction = sample(
            0,
            BatteryCurrent::unknown(1_000),
            RideOperatingState::Parked,
            PluggedState::Connected,
        );
        unknown_direction.voltage = Some(Measured::reported(Voltage::from_volts(99)));
        tracker.observe(unknown_direction);
        let mut rebound = sample(
            1_000,
            BatteryCurrent::unknown(1_000),
            RideOperatingState::Parked,
            PluggedState::Connected,
        );
        rebound.voltage = Some(Measured::reported(Voltage::from_volts(100)));
        tracker.observe(rebound);
        assert!(!tracker.summary().has_qualified_observation);
        assert_eq!(tracker.summary().recharged_uwh, 0);
        assert_eq!(
            tracker.summary().charge_sessions,
            Vec::<ChargeSession>::new()
        );
    }

    #[test]
    fn a_valid_zero_is_observed_zero_not_missing_data() {
        let mut tracker = RideEnergyTracker::new(10_000);
        tracker.observe(sample(
            0,
            BatteryCurrent::Zero,
            RideOperatingState::Parked,
            PluggedState::Disconnected,
        ));
        let summary = tracker.summary();
        assert!(summary.has_qualified_observation);
        assert_eq!(summary.zero_sample_count, 1);
        assert_eq!(summary.qualified_interval_count, 0);
    }

    #[test]
    fn separate_plugged_stops_form_independent_sessions() {
        let mut tracker = RideEnergyTracker::new(10_000);
        tracker.observe(sample(
            0,
            BatteryCurrent::current_in(1_000),
            RideOperatingState::Parked,
            PluggedState::Connected,
        ));
        tracker.observe(sample(
            1_000,
            BatteryCurrent::current_in(1_000),
            RideOperatingState::Parked,
            PluggedState::Connected,
        ));
        tracker.observe(sample(
            2_000,
            BatteryCurrent::current_out(1_000),
            RideOperatingState::Riding,
            PluggedState::Disconnected,
        ));
        tracker.observe(sample(
            3_000,
            BatteryCurrent::current_in(1_000),
            RideOperatingState::Charging,
            PluggedState::Connected,
        ));
        tracker.observe(sample(
            4_000,
            BatteryCurrent::current_in(1_000),
            RideOperatingState::Charging,
            PluggedState::Connected,
        ));

        assert_eq!(
            tracker.summary().charge_sessions,
            vec![
                ChargeSession {
                    start_elapsed_ms: 0,
                    end_elapsed_ms: 1_000,
                    recharged_uwh: Some(27_777),
                },
                ChargeSession {
                    start_elapsed_ms: 3_000,
                    end_elapsed_ms: 4_000,
                    recharged_uwh: Some(27_777),
                },
            ]
        );
    }

    #[test]
    fn short_intervals_carry_fractional_energy_remainders() {
        let mut tracker = RideEnergyTracker::new(1);
        for elapsed_ms in 0..=1_000 {
            tracker.observe(sample(
                elapsed_ms,
                BatteryCurrent::current_out(1_000),
                RideOperatingState::Riding,
                PluggedState::Disconnected,
            ));
        }
        assert_eq!(tracker.summary().used_uwh, 27_777);
        assert_eq!(tracker.summary().unknown_interval_counts.len(), 0);
    }

    #[test]
    fn a_charge_gap_splits_sessions_without_poisoning_the_new_session() {
        let mut tracker = RideEnergyTracker::new(100);
        for elapsed_ms in [0, 1_000, 1_050] {
            tracker.observe(sample(
                elapsed_ms,
                BatteryCurrent::current_in(1_000),
                RideOperatingState::Parked,
                PluggedState::Connected,
            ));
        }
        assert_eq!(
            tracker.summary().charge_sessions,
            vec![
                ChargeSession {
                    start_elapsed_ms: 0,
                    end_elapsed_ms: 0,
                    recharged_uwh: None,
                },
                ChargeSession {
                    start_elapsed_ms: 1_000,
                    end_elapsed_ms: 1_050,
                    recharged_uwh: Some(1_388),
                },
            ]
        );
    }
}
