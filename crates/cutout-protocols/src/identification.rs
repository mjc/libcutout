use std::{borrow::Borrow, str};

use arrayvec::ArrayVec;
use bytes::Bytes;
pub use cutout_core::{
    AdvertisedName, ModelBanner, PendingProbe, ProtocolModelIdentity, ProtocolModelIdentityEvidence,
};
use cutout_core::{
    BluetoothServiceUuid, CutoutSessionState, GattChannel, GattFingerprint, ModelRegistryEntry,
    MonotonicTimestamp, ProtocolFamily, ProtocolId,
};

use crate::protocols::{CatalogDetectorProbe, PROTOCOL_DESCRIPTORS};
use crate::{
    BegodeBanner, BegodeBannerParse, BegodeFrame, BegodeFrameParseResult, BegodeFrameReassembler,
    NotificationBufferState, ProtocolFamilyClassification, RefloatStreamDecoder,
    VescReadOnlyStreamDecoder, VescReadOnlyStreamResult, VeteranFrame, VeteranFrameParseResult,
    VeteranFrameReassembler, VeteranTelemetry, classify_begode_ascii_banner,
};

/// Protocol-owned result of requesting identification queries.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IdentificationProbePlan {
    /// No query is eligible: family evidence is missing/incompatible, or the
    /// bounded sequence has completed.
    Unsupported,
    /// A previous query is still awaiting its response.
    AlreadyPending,
    /// One read-only query. The next query waits for this response or timeout.
    Writes([crate::EncodedIdentificationProbe; 1]),
}

/// Confidence level for staged model identification.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum IdentityConfidence {
    /// No registry candidate matched the supplied evidence.
    NoMatch,

    /// Only weak advertisement or GATT hints matched.
    HintsOnly,

    /// Passive wire evidence identified a protocol family, but not a model.
    FamilyOnly,

    /// Passive family evidence and model-specific identity evidence agreed.
    Model,
}

/// Defensive staged identity outcome.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StagedIdentityOutcome {
    /// A concrete registry model matched the evidence.
    Matched,

    /// No registry candidate matched the supplied evidence.
    NoMatch,

    /// Only weak advertisement or GATT hints matched.
    HintsOnly,

    /// Passive wire evidence identified a protocol family, but not a model.
    FamilyOnly,

    /// More than one registry candidate matched equally.
    Ambiguous,

    /// Evidence contradicted a registry candidate or family claim.
    Conflict,

    /// Identity evidence was syntactically malformed.
    Malformed,
}

/// Bitset of evidence that contributed to a staged identity decision.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct IdentityEvidence(u8);

impl IdentityEvidence {
    const ADVERTISED_NAME_HINT: u8 = 1 << 0;
    const GATT_HINT: u8 = 1 << 1;
    const PASSIVE_FAMILY_MATCH: u8 = 1 << 2;
    const BANNER_MODEL_MATCH: u8 = 1 << 3;
    const PROTOCOL_MODEL_ID: u8 = 1 << 4;

    /// Empty evidence set.
    #[must_use]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Returns whether an advertised-name hint matched.
    #[must_use]
    pub const fn has_advertised_name_hint(self) -> bool {
        self.0 & Self::ADVERTISED_NAME_HINT != 0
    }

    /// Returns whether a GATT fingerprint hint matched.
    #[must_use]
    pub const fn has_gatt_hint(self) -> bool {
        self.0 & Self::GATT_HINT != 0
    }

    /// Returns whether passive stream family evidence matched.
    #[must_use]
    pub const fn has_passive_family_match(self) -> bool {
        self.0 & Self::PASSIVE_FAMILY_MATCH != 0
    }

    /// Returns whether a model-name banner matched.
    #[must_use]
    pub const fn has_banner_model_match(self) -> bool {
        self.0 & Self::BANNER_MODEL_MATCH != 0
    }

    /// Returns whether protocol-owned model-id evidence was present.
    #[must_use]
    pub const fn has_protocol_model_id(self) -> bool {
        self.0 & Self::PROTOCOL_MODEL_ID != 0
    }

    const fn with_advertised_name_hint(self) -> Self {
        Self(self.0 | Self::ADVERTISED_NAME_HINT)
    }

    const fn with_gatt_hint(self) -> Self {
        Self(self.0 | Self::GATT_HINT)
    }

    const fn with_passive_family_match(self) -> Self {
        Self(self.0 | Self::PASSIVE_FAMILY_MATCH)
    }

    const fn with_banner_model_match(self) -> Self {
        Self(self.0 | Self::BANNER_MODEL_MATCH)
    }

    const fn with_protocol_model_id(self) -> Self {
        Self(self.0 | Self::PROTOCOL_MODEL_ID)
    }
}

/// Borrowed evidence collected during staged identity detection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StagedIdentityInput<'a, GattEvidence = &'a [GattFingerprint]> {
    /// BLE advertised name, when present.
    pub advertised_name: Option<&'a str>,

    /// Host-observed GATT fingerprints.
    pub gatt: GattEvidence,

    /// Passive stream-family classification from notification bytes.
    pub stream_family: ProtocolFamilyClassification,

    /// Most recent parsed model banner evidence.
    pub banner_model: IdentityBannerEvidence<'a>,

    /// Most recent protocol-owned model-id evidence.
    pub protocol_model: ProtocolModelIdentityEvidence,
}

/// Result of staged identity detection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StagedIdentityResolution {
    /// Resolved model entry when model confidence is high enough.
    pub model: Option<&'static ModelRegistryEntry>,

    /// Defensive typed outcome for the decision.
    pub outcome: StagedIdentityOutcome,

    /// Confidence level for the decision.
    pub confidence: IdentityConfidence,

    /// Evidence that contributed to this decision.
    pub evidence: IdentityEvidence,

    /// Protocol-owned model-id evidence preserved with the decision.
    pub protocol_model: ProtocolModelIdentityEvidence,
}

/// Caller-owned state machine for incremental device detection.
#[derive(Clone, Debug)]
pub struct DeviceDetectionSession {
    begode_reassembler: BegodeFrameReassembler,
    veteran_reassembler: VeteranFrameReassembler,
    vesc_decoder: VescReadOnlyStreamDecoder,
    refloat_decoder: RefloatStreamDecoder,
    vesc_prefix: Option<(Option<GattChannel>, Vec<u8>)>,
    catalog_probes: Vec<CatalogDetectorProbe>,
    next_begode_query: usize,
}

/// Raw firmware-banner bytes retained as probe-response provenance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FirmwareBanner(Bytes);

impl FirmwareBanner {
    /// Copies borrowed firmware-banner bytes into owned provenance.
    #[must_use]
    pub fn copy_from_slice(bytes: &[u8]) -> Self {
        Self(Bytes::copy_from_slice(bytes))
    }

    /// Returns the original firmware-banner bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_ref()
    }

    /// Returns the firmware banner only when the bytes are valid banner text.
    #[must_use]
    pub fn get(&self) -> Option<&str> {
        match classify_begode_ascii_banner(self.as_bytes()) {
            BegodeBannerParse::Banner(BegodeBanner::Firmware { banner, .. }) => Some(banner),
            BegodeBannerParse::Banner(BegodeBanner::ModelName(_) | BegodeBanner::Imu(_))
            | BegodeBannerParse::Empty
            | BegodeBannerParse::BinaryFrame
            | BegodeBannerParse::NonAscii
            | BegodeBannerParse::UnknownText => None,
        }
    }
}

/// Raw IMU-banner bytes retained as probe-response provenance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImuBanner(Bytes);

impl ImuBanner {
    /// Copies borrowed IMU-banner bytes into owned provenance.
    #[must_use]
    pub fn copy_from_slice(bytes: &[u8]) -> Self {
        Self(Bytes::copy_from_slice(bytes))
    }

    /// Returns the original IMU-banner bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_ref()
    }

    /// Returns the IMU banner only when the bytes are valid banner text.
    #[must_use]
    pub fn get(&self) -> Option<&str> {
        match classify_begode_ascii_banner(self.as_bytes()) {
            BegodeBannerParse::Banner(BegodeBanner::Imu(_)) => {
                str::from_utf8(self.as_bytes()).ok().map(str::trim)
            }
            BegodeBannerParse::Banner(
                BegodeBanner::Firmware { .. } | BegodeBanner::ModelName(_),
            )
            | BegodeBannerParse::Empty
            | BegodeBannerParse::BinaryFrame
            | BegodeBannerParse::NonAscii
            | BegodeBannerParse::UnknownText => None,
        }
    }
}

/// Current protocol-family state for the detection session.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProtocolFamilyState {
    /// No protocol family has been confirmed.
    #[default]
    Unknown,

    /// Veteran / `LeaperKim` / NOSFET has been confirmed.
    VeteranLeaperkimNosfet,

    /// Begode / `GotWay` has been confirmed.
    BegodeGotway,

    /// A validated VESC UART reply has been confirmed.
    Vesc,

    /// A CRC-valid Backfire telemetry report has been confirmed on its notify characteristic.
    Backfire,

    /// A validated wire frame from a registered read-only catalog protocol has been confirmed
    /// on its pinned GATT service and notify characteristic.
    Catalog(ProtocolId),

    /// Strong wire evidence reported incompatible protocol families.
    Conflict,
}

/// Owned resolution produced by the caller-owned detection session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceDetectionResolution {
    /// Latest staged identity resolution.
    pub staged: StagedIdentityResolution,

    /// Current protocol-family state.
    pub protocol: ProtocolFamilyState,

    /// Latest raw advertisement name retained as provenance.
    pub advertised_name: Option<AdvertisedName>,

    /// Latest raw model banner retained as probe provenance.
    pub model_banner: Option<ModelBanner>,

    /// Latest raw firmware banner retained as probe provenance.
    pub firmware_banner: Option<FirmwareBanner>,

    /// Latest raw IMU banner retained as probe provenance.
    pub imu_banner: Option<ImuBanner>,

    /// Latest probe that was issued but did not produce a matching response.
    pub missing_probe_response: Option<PendingProbe>,

    /// Latest probe that produced malformed identity evidence.
    pub malformed_probe_response: Option<PendingProbe>,
}

impl DeviceDetectionResolution {
    /// Whether protocol detection should keep the connection attempt pending for passive frames.
    #[must_use]
    pub const fn awaits_passive_evidence(&self) -> bool {
        match self.protocol {
            ProtocolFamilyState::Unknown => {
                self.missing_probe_response.is_none() && self.malformed_probe_response.is_none()
            }
            ProtocolFamilyState::VeteranLeaperkimNosfet
            | ProtocolFamilyState::BegodeGotway
            | ProtocolFamilyState::Vesc
            | ProtocolFamilyState::Backfire
            | ProtocolFamilyState::Catalog(_)
            | ProtocolFamilyState::Conflict => false,
        }
    }
}

/// Incremental device-detection event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceDetectionEvent<'a> {
    /// Advertisement hint reported by the caller.
    Advertisement {
        /// Raw advertised-name bytes, when present.
        name: Option<&'a [u8]>,
    },

    /// GATT fingerprint snapshot reported by the caller.
    Gatt {
        /// Current GATT fingerprints.
        gatt: &'a [GattFingerprint],
    },

    /// Notification evidence reported by the caller.
    Notification {
        /// Raw notification bytes.
        bytes: &'a [u8],
    },

    /// Notification evidence bound to the characteristic that produced it.
    ///
    /// Channel-less [`Self::Notification`] never admits a family that requires a characteristic.
    /// A missing service does not admit a family that requires one.
    NotificationOnChannel {
        /// Characteristic that produced `bytes`.
        channel: GattChannel,
        /// Service that produced `bytes`, when the host reported one.
        service: Option<GattChannel>,
        /// Raw notification bytes.
        bytes: &'a [u8],
    },

    /// Probe write issued by the caller.
    ProbeWrite {
        /// Probe kind.
        probe: PendingProbe,
    },

    /// Probe timeout reported by the caller.
    ProbeTimeout {
        /// Probe kind.
        probe: PendingProbe,
    },
}

/// Identifies the pending response for one canonical Begode probe request payload.
#[must_use]
pub fn begode_probe_for_request_payload(payload: &[u8]) -> Option<PendingProbe> {
    crate::begode_identification_probes()
        .into_iter()
        .find(|probe| probe.payload.as_slice() == payload)
        .map(|probe| probe.probe)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct NotificationDecision<'a> {
    protocol: ProtocolFamilyState,
    banner_model: IdentityBannerEvidence<'a>,
    protocol_model: ProtocolModelIdentityEvidence,
    firmware_banner: bool,
    imu_banner: bool,
    malformed_probe: Option<PendingProbe>,
}

impl DeviceDetectionSession {
    /// Advances the bounded query sequence after the preceding response or timeout.
    pub fn begin_identification_probes(
        &mut self,
        state: &mut CutoutSessionState,
        at: MonotonicTimestamp,
    ) -> IdentificationProbePlan {
        let current = self.resolution(state);
        if current.protocol != ProtocolFamilyState::BegodeGotway {
            return IdentificationProbePlan::Unsupported;
        }
        if let Some(selected) = state.discovery().selected_platform_identifier.as_deref() {
            let supports_queries = state.discovery().observations.iter().any(|observation| {
                observation.platform_identifier == selected
                    && observation
                        .advertised_service_uuids
                        .contains(&BluetoothServiceUuid::EUC_SERIAL_FFE0)
            }) || state
                .identity()
                .gatt
                .iter()
                .any(|gatt| gatt.service == crate::BEGODE_SERVICE_CHANNEL);
            if !supports_queries {
                return IdentificationProbePlan::Unsupported;
            }
        }
        if self.next_probe_expiry(state).is_some() {
            return IdentificationProbePlan::AlreadyPending;
        }
        let probes = crate::begode_identification_probes();
        let Some(probe) = probes.into_iter().nth(self.next_begode_query) else {
            return IdentificationProbePlan::Unsupported;
        };
        let _ = self.observe_probe_write_at(state, probe.probe, at);
        IdentificationProbePlan::Writes([probe])
    }

    /// Creates an empty caller-owned detection session.
    #[must_use]
    pub fn new() -> Self {
        Self {
            begode_reassembler: BegodeFrameReassembler::default(),
            veteran_reassembler: VeteranFrameReassembler::default(),
            vesc_decoder: VescReadOnlyStreamDecoder::default(),
            refloat_decoder: RefloatStreamDecoder::new(),
            vesc_prefix: None,
            catalog_probes: Vec::new(),
            next_begode_query: 0,
        }
    }

    /// Observes one ordered detection event into the Rust-owned session root.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn observe(
        &mut self,
        state: &mut CutoutSessionState,
        event: DeviceDetectionEvent<'_>,
    ) -> DeviceDetectionResolution {
        let current = self.resolution(state);
        match event {
            DeviceDetectionEvent::Advertisement { name } => {
                state.identity_mut().advertised_name = name.map(AdvertisedName::copy_from_slice);
                self.refresh_resolution(state, None, None, current.protocol);
            }
            DeviceDetectionEvent::Gatt { gatt } => {
                self.vesc_prefix = None;
                self.vesc_decoder = VescReadOnlyStreamDecoder::default();
                self.refloat_decoder = RefloatStreamDecoder::new();
                state.identity_mut().gatt.clear();
                state.identity_mut().gatt.extend_from_slice(gatt);
                self.catalog_probes.clear();
                self.refresh_resolution(state, None, None, current.protocol);
            }
            DeviceDetectionEvent::Notification { bytes } => {
                self.observe_notification(state, bytes, &current);
            }
            DeviceDetectionEvent::NotificationOnChannel {
                channel,
                service,
                bytes,
            } => {
                self.observe_channel_notification(state, service, channel, bytes, &current);
            }
            DeviceDetectionEvent::ProbeWrite { probe } => {
                let _ = self.observe_probe_write_at(state, probe, MonotonicTimestamp::default());
            }
            DeviceDetectionEvent::ProbeTimeout { probe } => {
                let _ = state.identity_mut().observe_probe_timeout(probe);
            }
        }

        self.resolution(state)
    }

    pub(crate) fn catalog_probes_have_buffered_input(&self) -> bool {
        self.catalog_probes
            .iter()
            .any(|probe| probe.notification_buffer_state() == NotificationBufferState::Buffered)
    }

    fn probe_catalog_matches(
        &mut self,
        gatt: &[GattFingerprint],
        service: Option<GattChannel>,
        channel: GattChannel,
        bytes: &[u8],
    ) -> ArrayVec<ProtocolId, 8> {
        let mut matches = ArrayVec::new();
        let Some(service_channel) = service else {
            return matches;
        };
        for descriptor in PROTOCOL_DESCRIPTORS {
            if !descriptor.supports_notify_binding(gatt, Some(service_channel), channel) {
                continue;
            }
            let probe = if let Some(existing) = self
                .catalog_probes
                .iter_mut()
                .find(|existing| existing.matches_id(descriptor.id))
            {
                existing
            } else {
                self.catalog_probes.push(descriptor.open_detector_probe());
                let Some(last) = self.catalog_probes.last_mut() else {
                    continue;
                };
                last
            };
            if probe.probe_notification(service_channel, channel, bytes) {
                let _ = matches.try_push(descriptor.id);
            }
        }
        matches
    }

    /// Native promotes the attempt on the final callback of the identifying frame.
    /// Join its prefix once, only if these bytes complete a valid reply on the same UART.
    pub(crate) fn take_vesc_notification(
        &mut self,
        channel: [u8; 16],
        service: Option<[u8; 16]>,
        bytes: &[u8],
    ) -> Option<Vec<u8>> {
        let (source, mut prefix) = self.vesc_prefix.take()?;
        if channel != crate::VESC_NOTIFY_CHANNEL.as_bytes()
            || service != source.map(GattChannel::as_bytes)
        {
            return None;
        }
        if prefix.len().checked_add(bytes.len())?
            > crate::session::MAX_VESC_NOTIFICATION_BATCH_BYTES
        {
            return None;
        }
        prefix.extend_from_slice(bytes);
        let frame_len = crate::vesc_codec::uart_frame_len(&prefix)?;
        let frame = prefix.get(..frame_len)?;
        if crate::VescReadOnlyCodec::decode_reply(frame).is_err()
            && !is_refloat_identity_frame(frame)
        {
            return None;
        }
        Some(prefix)
    }

    fn remember_vesc_prefix(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
    ) {
        let buffered = self.vesc_decoder.buffered_bytes();
        if channel != crate::VESC_NOTIFY_CHANNEL || buffered.is_empty() {
            self.vesc_prefix = None;
            return;
        }
        // A detector may also be observing unrelated services during discovery.
        if let Some((source, prefix)) = &mut self.vesc_prefix
            && *source == service
            && buffered.strip_suffix(bytes) == Some(prefix.as_slice())
        {
            prefix.extend_from_slice(bytes);
        } else {
            self.vesc_prefix = bytes
                .ends_with(buffered)
                .then(|| (service, buffered.to_vec()));
        }
    }

    fn decode_vesc_or_refloat_reply(&mut self, bytes: &[u8], allow_refloat: bool) -> bool {
        let vesc_reply = match self.vesc_decoder.feed_result(bytes) {
            Ok(VescReadOnlyStreamResult::Replies { ref replies, .. }) if !replies.is_empty() => {
                true
            }
            _ => false,
        };
        if !allow_refloat {
            return vesc_reply;
        }
        // Both decoders must see the final fragment of a generic UART reply.
        // That notification can also start the next package frame.
        let mut refloat_reply = false;
        let _ = self.refloat_decoder.feed_result(bytes, |reply| {
            refloat_reply |= reply.identifies_refloat();
        });
        vesc_reply || refloat_reply
    }

    fn observe_channel_notification(
        &mut self,
        state: &mut CutoutSessionState,
        service: Option<GattChannel>,
        channel: GattChannel,
        bytes: &[u8],
        current: &DeviceDetectionResolution,
    ) {
        let gatt = state.identity().gatt.as_slice();
        let admits_backfire =
            crate::backfire::admits_from_notification(gatt, service, channel, bytes);
        let catalog_matches = self.probe_catalog_matches(gatt, service, channel, bytes);

        let mut veteran_frame = None;
        let mut begode_frame = None;
        let mut veteran_protocol_model = ProtocolModelIdentityEvidence::Missing;
        for byte in bytes {
            if let Ok(VeteranFrameParseResult::Complete(frame)) =
                self.veteran_reassembler.feed_byte_result(*byte)
            {
                let observed_model = veteran_model_evidence(current.protocol, &frame);
                veteran_protocol_model =
                    merge_protocol_model_evidence(veteran_protocol_model, observed_model);
                veteran_frame = Some(frame);
            }
            if let Ok(BegodeFrameParseResult::Complete(frame)) =
                self.begode_reassembler.feed_byte_result(*byte)
            {
                begode_frame = Some(*frame.as_slice());
            }
        }
        let vesc_reply =
            self.decode_vesc_or_refloat_reply(bytes, channel == crate::VESC_NOTIFY_CHANNEL);

        if current.protocol == ProtocolFamilyState::Unknown && !vesc_reply {
            self.remember_vesc_prefix(channel, service, bytes);
        }

        let observed_builtin = [
            veteran_frame
                .as_ref()
                .map(|_| ProtocolFamilyState::VeteranLeaperkimNosfet),
            begode_frame
                .as_ref()
                .map(|_| ProtocolFamilyState::BegodeGotway),
            vesc_reply.then_some(ProtocolFamilyState::Vesc),
            admits_backfire.then_some(ProtocolFamilyState::Backfire),
        ]
        .into_iter()
        .flatten()
        .fold(
            ProtocolFamilyState::Unknown,
            ProtocolFamilyState::merge_observed,
        );
        let (frame_observation, observed_protocol, catalog_empty) =
            reconcile_channel_protocol(current.protocol, observed_builtin, &catalog_matches);

        if admits_backfire
            && veteran_frame.is_none()
            && begode_frame.is_none()
            && !vesc_reply
            && catalog_empty
        {
            self.observe_backfire(state, current);
            return;
        }
        if let ProtocolFamilyState::Catalog(_) = frame_observation
            && veteran_frame.is_none()
            && begode_frame.is_none()
            && !vesc_reply
            && !admits_backfire
        {
            retire_probes(state, observed_protocol);
            let decision = NotificationDecision {
                protocol: observed_protocol,
                banner_model: IdentityBannerEvidence::Missing,
                protocol_model: ProtocolModelIdentityEvidence::Missing,
                firmware_banner: false,
                imu_banner: false,
                malformed_probe: None,
            };
            self.apply_notification_decision(state, &[], current, decision);
            return;
        }

        let bytes = veteran_frame.as_ref().map_or_else(
            || {
                begode_frame
                    .as_ref()
                    .map_or(bytes, |frame| frame.as_slice())
            },
            VeteranFrame::as_slice,
        );
        retire_probes(state, observed_protocol);
        let mut decision = NotificationDecision::from_bytes(current.protocol, bytes, vesc_reply);
        decision.protocol = observed_protocol;
        if veteran_protocol_model != ProtocolModelIdentityEvidence::Missing {
            decision.protocol_model = veteran_protocol_model;
        }
        if observed_protocol == ProtocolFamilyState::Conflict {
            decision.protocol_model = ProtocolModelIdentityEvidence::Missing;
        }
        self.apply_notification_decision(state, bytes, current, decision);
    }

    fn observe_notification(
        &mut self,
        state: &mut CutoutSessionState,
        bytes: &[u8],
        current: &DeviceDetectionResolution,
    ) {
        let mut veteran_frame = None;
        let mut begode_frame = None;
        let mut veteran_protocol_model = ProtocolModelIdentityEvidence::Missing;
        for byte in bytes {
            if let Ok(VeteranFrameParseResult::Complete(frame)) =
                self.veteran_reassembler.feed_byte_result(*byte)
            {
                let observed_model = veteran_model_evidence(current.protocol, &frame);
                veteran_protocol_model =
                    merge_protocol_model_evidence(veteran_protocol_model, observed_model);
                veteran_frame = Some(frame);
            }
            if let Ok(BegodeFrameParseResult::Complete(frame)) =
                self.begode_reassembler.feed_byte_result(*byte)
            {
                begode_frame = Some(*frame.as_slice());
            }
        }
        let vesc_reply = self.decode_vesc_or_refloat_reply(bytes, true);
        let bytes = veteran_frame.as_ref().map_or_else(
            || {
                begode_frame
                    .as_ref()
                    .map_or(bytes, |frame| frame.as_slice())
            },
            VeteranFrame::as_slice,
        );
        let observed_protocol = [
            veteran_frame
                .as_ref()
                .map(|_| ProtocolFamilyState::VeteranLeaperkimNosfet),
            begode_frame
                .as_ref()
                .map(|_| ProtocolFamilyState::BegodeGotway),
            vesc_reply.then_some(ProtocolFamilyState::Vesc),
        ]
        .into_iter()
        .flatten()
        .fold(current.protocol, ProtocolFamilyState::merge_observed);
        retire_probes(state, observed_protocol);
        let mut decision = NotificationDecision::from_bytes(current.protocol, bytes, vesc_reply);
        decision.protocol = observed_protocol;
        if veteran_protocol_model != ProtocolModelIdentityEvidence::Missing {
            decision.protocol_model = veteran_protocol_model;
        }
        if observed_protocol == ProtocolFamilyState::Conflict {
            decision.protocol_model = ProtocolModelIdentityEvidence::Missing;
        }
        self.apply_notification_decision(state, bytes, current, decision);
    }

    fn observe_backfire(
        &mut self,
        state: &mut CutoutSessionState,
        current: &DeviceDetectionResolution,
    ) {
        let observed = current
            .protocol
            .merge_observed(ProtocolFamilyState::Backfire);
        retire_probes(state, observed);
        let decision = NotificationDecision {
            protocol: observed,
            banner_model: IdentityBannerEvidence::Missing,
            protocol_model: ProtocolModelIdentityEvidence::Missing,
            firmware_banner: false,
            imu_banner: false,
            malformed_probe: None,
        };
        self.apply_notification_decision(state, &[], current, decision);
    }

    fn apply_notification_decision(
        &mut self,
        state: &mut CutoutSessionState,
        bytes: &[u8],
        current: &DeviceDetectionResolution,
        decision: NotificationDecision<'_>,
    ) {
        let malformed_model_banner = match (decision.banner_model, current.staged.model) {
            (IdentityBannerEvidence::Malformed, None) => {
                Some(ModelBanner::copy_from_slice(model_banner_bytes(bytes)))
            }
            _ => None,
        };
        let model_response = match decision.banner_model {
            IdentityBannerEvidence::Model(_) | IdentityBannerEvidence::Malformed => true,
            IdentityBannerEvidence::Missing => false,
        };
        if model_response {
            state
                .identity_mut()
                .observe_probe_response(PendingProbe::BegodeName);
        }
        if decision.firmware_banner {
            state
                .identity_mut()
                .observe_probe_response(PendingProbe::BegodeFirmware);
        }
        if decision.imu_banner {
            state
                .identity_mut()
                .observe_probe_response(PendingProbe::BegodeImu);
        }
        if model_response || decision.firmware_banner || decision.imu_banner {
            state.identity_mut().missing_probe_response = None;
        }
        state.identity_mut().malformed_probe_response =
            match (decision.banner_model, decision.malformed_probe) {
                (IdentityBannerEvidence::Malformed, probe) => probe,
                (IdentityBannerEvidence::Model(_), _) => None,
                (IdentityBannerEvidence::Missing, _) => state.identity().malformed_probe_response,
            };
        let banner_model = match (decision.banner_model, current.staged.model) {
            (IdentityBannerEvidence::Malformed, Some(_)) => None,
            _ => decision.banner_model_update(),
        };
        let protocol_model = match (
            decision.protocol == current.protocol,
            decision.protocol_model,
        ) {
            (false, ProtocolModelIdentityEvidence::Missing) => {
                Some(ProtocolModelIdentityEvidence::Missing)
            }
            (_, ProtocolModelIdentityEvidence::Missing) => None,
            (_, protocol_model) => Some(protocol_model),
        };
        self.refresh_resolution(state, banner_model, protocol_model, decision.protocol);
        if let Some(model_banner) = malformed_model_banner {
            state.identity_mut().model_banner = Some(model_banner);
        }
        if decision.firmware_banner {
            state.identity_mut().firmware_banner = Some(bytes.to_vec());
        }
        if decision.imu_banner {
            state.identity_mut().imu_banner = Some(bytes.to_vec());
        }
    }

    /// Records one probe write with its host-supplied monotonic timestamp.
    #[must_use]
    pub fn observe_probe_write_at(
        &mut self,
        state: &mut CutoutSessionState,
        probe: PendingProbe,
        started_at: MonotonicTimestamp,
    ) -> DeviceDetectionResolution {
        if let Some(index) = crate::begode_identification_probes()
            .iter()
            .position(|candidate| candidate.probe == probe)
        {
            self.next_begode_query = self.next_begode_query.max(index + 1);
        }
        state.identity_mut().observe_probe_write(probe, started_at);
        self.resolution(state)
    }

    /// Expires every outstanding probe older than the probe response timeout.
    pub fn expire_pending_probes(
        &mut self,
        state: &mut CutoutSessionState,
        now: MonotonicTimestamp,
    ) -> ArrayVec<PendingProbe, 3> {
        state.identity_mut().expire_pending_probes(now)
    }

    /// Marks every outstanding probe as missing.
    pub fn mark_pending_probes_missing(
        &mut self,
        state: &mut CutoutSessionState,
    ) -> ArrayVec<PendingProbe, 3> {
        state.identity_mut().mark_pending_probes_missing()
    }

    /// Returns the next strict probe-expiration deadline.
    #[must_use]
    pub fn next_probe_expiry(&self, state: &CutoutSessionState) -> Option<MonotonicTimestamp> {
        state.identity().next_probe_expiry()
    }

    /// Returns a detection resolution derived from the Rust-owned session root.
    #[must_use]
    pub fn resolution(&self, state: &CutoutSessionState) -> DeviceDetectionResolution {
        let identity = state.identity();
        let protocol = protocol_state(identity.protocol_family, identity.protocol_conflict);
        let input = StagedIdentityInput {
            advertised_name: identity
                .advertised_name
                .as_ref()
                .and_then(AdvertisedName::get),
            gatt: identity.gatt.as_slice(),
            stream_family: protocol.into_classification(),
            banner_model: identity
                .model_banner
                .as_ref()
                .and_then(ModelBanner::get)
                .map_or(
                    IdentityBannerEvidence::Missing,
                    IdentityBannerEvidence::model,
                ),
            protocol_model: identity.protocol_model,
        };
        DeviceDetectionResolution {
            staged: resolve_staged_identity(protocol, &input),
            protocol,
            advertised_name: identity.advertised_name.clone(),
            model_banner: identity.model_banner.clone(),
            firmware_banner: identity
                .firmware_banner
                .as_deref()
                .map(FirmwareBanner::copy_from_slice),
            imu_banner: identity
                .imu_banner
                .as_deref()
                .map(ImuBanner::copy_from_slice),
            missing_probe_response: identity.missing_probe_response,
            malformed_probe_response: identity.malformed_probe_response,
        }
    }

    fn refresh_resolution(
        &self,
        state: &mut CutoutSessionState,
        banner_model: Option<IdentityBannerEvidence<'_>>,
        protocol_model: Option<ProtocolModelIdentityEvidence>,
        protocol: ProtocolFamilyState,
    ) -> DeviceDetectionResolution {
        let identity = state.identity_mut();
        identity.protocol_conflict = protocol == ProtocolFamilyState::Conflict;
        identity.protocol_family = match protocol {
            ProtocolFamilyState::VeteranLeaperkimNosfet => {
                Some(ProtocolFamily::VeteranLeaperkimNosfet)
            }
            ProtocolFamilyState::BegodeGotway => Some(ProtocolFamily::BegodeGotway),
            ProtocolFamilyState::Vesc => Some(ProtocolFamily::Vesc),
            ProtocolFamilyState::Backfire => Some(ProtocolFamily::Backfire),
            ProtocolFamilyState::Catalog(id) => Some(ProtocolFamily::Catalog(id)),
            ProtocolFamilyState::Unknown | ProtocolFamilyState::Conflict => None,
        };
        let advertised_name = identity
            .advertised_name
            .as_ref()
            .and_then(AdvertisedName::get);
        let banner_model = banner_model.unwrap_or_else(|| {
            identity
                .model_banner
                .as_ref()
                .and_then(ModelBanner::get)
                .map_or(
                    IdentityBannerEvidence::Missing,
                    IdentityBannerEvidence::model,
                )
        });
        let protocol_model = protocol_model.unwrap_or(identity.protocol_model);
        identity.protocol_model = protocol_model;
        let input = StagedIdentityInput {
            advertised_name,
            gatt: identity.gatt.as_slice(),
            stream_family: protocol.into_classification(),
            banner_model,
            protocol_model,
        };
        let staged = resolve_staged_identity(protocol, &input);
        identity.model = staged.model.map(|model| model.model.as_str().to_owned());
        identity.model_banner = match banner_model {
            IdentityBannerEvidence::Model(model) => {
                Some(ModelBanner::copy_from_slice(model.model.as_bytes()))
            }
            IdentityBannerEvidence::Missing => identity.model_banner.clone(),
            IdentityBannerEvidence::Malformed => None,
        };
        self.resolution(state)
    }
}

fn is_ebike_oem_protocol(id: ProtocolId) -> bool {
    crate::find_protocol_descriptor(id.as_str()).is_some_and(|desc| {
        desc.endpoint_role == crate::ProtocolEndpointRole::WholeVehicle
            && desc.inherent_vehicle_kind == Some(cutout_core::VehicleKind::Ebike)
    })
}

/// Decodes Veteran model identity only when the merge can retain it.
///
/// A frame from another confirmed family produces conflict evidence, whose model identity is
/// discarded, so decoding it would be wasted work on every notification of a live link.
fn veteran_model_evidence(
    current: ProtocolFamilyState,
    frame: &VeteranFrame,
) -> ProtocolModelIdentityEvidence {
    match current {
        ProtocolFamilyState::Unknown | ProtocolFamilyState::VeteranLeaperkimNosfet => {
            VeteranTelemetry::decode(frame)
                .map_or(ProtocolModelIdentityEvidence::Missing, |telemetry| {
                    telemetry.firmware.protocol_model_identity()
                })
        }
        ProtocolFamilyState::BegodeGotway
        | ProtocolFamilyState::Vesc
        | ProtocolFamilyState::Backfire
        | ProtocolFamilyState::Catalog(_)
        | ProtocolFamilyState::Conflict => ProtocolModelIdentityEvidence::Missing,
    }
}

fn reconcile_channel_protocol(
    current: ProtocolFamilyState,
    observed_builtin: ProtocolFamilyState,
    catalog_matches: &[ProtocolId],
) -> (ProtocolFamilyState, ProtocolFamilyState, bool) {
    // VESC custom-app packages (such as Float) and FreeSK8/Robogotchi UART bridges coexist with
    // a VESC controller session and must not trigger a false conflict. Standard BLE cycling
    // sensors (CSC/CPS/FTMS/BAS) similarly coexist with an active OEM e-bike protocol.
    let vesc_active =
        current == ProtocolFamilyState::Vesc || observed_builtin == ProtocolFamilyState::Vesc;
    let ebike_oem_active = match current {
        ProtocolFamilyState::Catalog(id) => is_ebike_oem_protocol(id),
        _ => false,
    };
    let mut filtered_catalog = ArrayVec::<ProtocolId, 8>::new();
    for &id in catalog_matches {
        if vesc_active && (id == "vesc-float" || id == "robogotchi-bridge") {
            continue;
        }
        if ebike_oem_active && id == "ble-cycling-sensors" {
            continue;
        }
        let _ = filtered_catalog.try_push(id);
    }

    let catalog_observation = match filtered_catalog.as_slice() {
        [] => ProtocolFamilyState::Unknown,
        [single] => ProtocolFamilyState::Catalog(*single),
        multiple => match current {
            ProtocolFamilyState::Unknown => ProtocolFamilyState::Unknown,
            ProtocolFamilyState::Catalog(existing) if multiple.contains(&existing) => {
                ProtocolFamilyState::Catalog(existing)
            }
            _ => ProtocolFamilyState::Conflict,
        },
    };

    let frame_observation = match (observed_builtin, catalog_observation) {
        (ProtocolFamilyState::Unknown, catalog) => catalog,
        (builtin, ProtocolFamilyState::Unknown) => builtin,
        (builtin, catalog) => builtin.merge_observed(catalog),
    };
    let merged = current.merge_observed(frame_observation);
    (frame_observation, merged, filtered_catalog.is_empty())
}

fn protocol_state(
    protocol_family: Option<ProtocolFamily>,
    protocol_conflict: bool,
) -> ProtocolFamilyState {
    if protocol_conflict {
        return ProtocolFamilyState::Conflict;
    }
    match protocol_family {
        Some(ProtocolFamily::VeteranLeaperkimNosfet) => ProtocolFamilyState::VeteranLeaperkimNosfet,
        Some(ProtocolFamily::BegodeGotway) => ProtocolFamilyState::BegodeGotway,
        Some(ProtocolFamily::Vesc) => ProtocolFamilyState::Vesc,
        Some(ProtocolFamily::Backfire) => ProtocolFamilyState::Backfire,
        Some(ProtocolFamily::Catalog(id)) => ProtocolFamilyState::Catalog(id),
        None => ProtocolFamilyState::Unknown,
    }
}

fn resolve_staged_identity(
    protocol: ProtocolFamilyState,
    input: &StagedIdentityInput<'_>,
) -> StagedIdentityResolution {
    match protocol {
        ProtocolFamilyState::Conflict => StagedIdentityResolution {
            model: None,
            outcome: StagedIdentityOutcome::Conflict,
            confidence: IdentityConfidence::NoMatch,
            evidence: IdentityEvidence::empty().with_passive_family_match(),
            protocol_model: ProtocolModelIdentityEvidence::Missing,
        },
        ProtocolFamilyState::Backfire | ProtocolFamilyState::Catalog(_) => {
            StagedIdentityResolution {
                model: None,
                outcome: StagedIdentityOutcome::FamilyOnly,
                confidence: IdentityConfidence::FamilyOnly,
                evidence: IdentityEvidence::empty().with_passive_family_match(),
                protocol_model: ProtocolModelIdentityEvidence::Missing,
            }
        }
        ProtocolFamilyState::Unknown
        | ProtocolFamilyState::VeteranLeaperkimNosfet
        | ProtocolFamilyState::BegodeGotway
        | ProtocolFamilyState::Vesc => identify_known_model(input),
    }
}

fn is_refloat_identity_frame(frame: &[u8]) -> bool {
    let mut matched = false;
    let mut decoder = RefloatStreamDecoder::new();
    let _ = decoder.feed_result(frame, |reply| {
        matched |= reply.identifies_refloat();
    });
    matched
}

fn retire_probes(state: &mut CutoutSessionState, observed: ProtocolFamilyState) {
    let retire = match observed {
        ProtocolFamilyState::VeteranLeaperkimNosfet
        | ProtocolFamilyState::Vesc
        | ProtocolFamilyState::Backfire
        | ProtocolFamilyState::Catalog(_)
        | ProtocolFamilyState::Conflict => true,
        ProtocolFamilyState::Unknown | ProtocolFamilyState::BegodeGotway => false,
    };
    if retire {
        state.identity_mut().retire_pending_probes();
    }
}

fn model_banner_bytes(bytes: &[u8]) -> &[u8] {
    bytes
        .strip_prefix(b"NAME=")
        .or_else(|| bytes.strip_prefix(b"NAME:"))
        .unwrap_or(bytes)
}

impl<'a> NotificationDecision<'a> {
    fn from_bytes(
        current_protocol: ProtocolFamilyState,
        bytes: &[u8],
        vesc_reply: bool,
    ) -> NotificationDecision<'_> {
        let banner = classify_begode_ascii_banner(bytes);
        let banner_model = match banner {
            BegodeBannerParse::Banner(BegodeBanner::ModelName(_)) => parse_model_banner(bytes),
            BegodeBannerParse::NonAscii if bytes.starts_with(b"NAME") => parse_model_banner(bytes),
            BegodeBannerParse::Banner(BegodeBanner::Firmware { .. } | BegodeBanner::Imu(_))
            | BegodeBannerParse::Empty
            | BegodeBannerParse::BinaryFrame
            | BegodeBannerParse::NonAscii
            | BegodeBannerParse::UnknownText => IdentityBannerEvidence::Missing,
        };
        let firmware_banner = match banner {
            BegodeBannerParse::Banner(BegodeBanner::Firmware { .. }) => true,
            _ => false,
        };
        let imu_banner = match banner {
            BegodeBannerParse::Banner(BegodeBanner::Imu(_)) => true,
            _ => false,
        };
        let malformed_probe = match banner_model {
            IdentityBannerEvidence::Malformed => Some(PendingProbe::BegodeName),
            IdentityBannerEvidence::Missing | IdentityBannerEvidence::Model(_) => None,
        };
        let (observed_protocol, protocol_model) = match VeteranFrame::try_from_slice(bytes) {
            Ok(frame) => (
                ProtocolFamilyState::VeteranLeaperkimNosfet,
                VeteranTelemetry::decode(&frame)
                    .map_or(ProtocolModelIdentityEvidence::Missing, |telemetry| {
                        telemetry.firmware.protocol_model_identity()
                    }),
            ),
            Err(_) if BegodeFrame::try_from_slice(bytes).is_ok() => (
                ProtocolFamilyState::BegodeGotway,
                ProtocolModelIdentityEvidence::Missing,
            ),
            Err(_) if vesc_reply => (
                ProtocolFamilyState::Vesc,
                ProtocolModelIdentityEvidence::Missing,
            ),
            Err(_) => (
                ProtocolFamilyState::Unknown,
                ProtocolModelIdentityEvidence::Missing,
            ),
        };
        let protocol = current_protocol.merge_observed(observed_protocol);
        let protocol_model = match protocol {
            ProtocolFamilyState::Conflict => ProtocolModelIdentityEvidence::Missing,
            ProtocolFamilyState::Unknown
            | ProtocolFamilyState::VeteranLeaperkimNosfet
            | ProtocolFamilyState::BegodeGotway
            | ProtocolFamilyState::Vesc
            | ProtocolFamilyState::Backfire
            | ProtocolFamilyState::Catalog(_) => protocol_model,
        };

        NotificationDecision {
            protocol,
            banner_model,
            protocol_model,
            firmware_banner,
            imu_banner,
            malformed_probe,
        }
    }

    fn banner_model_update(self) -> Option<IdentityBannerEvidence<'a>> {
        match self.banner_model {
            IdentityBannerEvidence::Missing => None,
            IdentityBannerEvidence::Model(_) | IdentityBannerEvidence::Malformed => {
                Some(self.banner_model)
            }
        }
    }
}

impl Default for DeviceDetectionSession {
    fn default() -> Self {
        Self::new()
    }
}

impl ProtocolFamilyState {
    fn merge_observed(self, observed: Self) -> Self {
        match (self, observed) {
            (Self::Conflict, _) | (_, Self::Conflict) => Self::Conflict,
            (current, Self::Unknown) => current,
            (Self::Unknown, observed) => observed,
            (current, observed) if current == observed => current,
            (Self::Catalog(id), Self::Vesc) | (Self::Vesc, Self::Catalog(id))
                if id == "vesc-float" || id == "robogotchi-bridge" =>
            {
                Self::Vesc
            }
            (Self::Catalog(oem), Self::Catalog(sensor))
            | (Self::Catalog(sensor), Self::Catalog(oem))
                if sensor == "ble-cycling-sensors" && is_ebike_oem_protocol(oem) =>
            {
                Self::Catalog(oem)
            }
            (
                Self::VeteranLeaperkimNosfet
                | Self::BegodeGotway
                | Self::Vesc
                | Self::Backfire
                | Self::Catalog(_),
                Self::VeteranLeaperkimNosfet
                | Self::BegodeGotway
                | Self::Vesc
                | Self::Backfire
                | Self::Catalog(_),
            ) => Self::Conflict,
        }
    }

    fn into_classification(self) -> ProtocolFamilyClassification {
        match self {
            Self::VeteranLeaperkimNosfet => {
                ProtocolFamilyClassification::Known(ProtocolFamily::VeteranLeaperkimNosfet)
            }
            Self::BegodeGotway => ProtocolFamilyClassification::Known(ProtocolFamily::BegodeGotway),
            Self::Unknown | Self::Conflict | Self::Vesc | Self::Backfire | Self::Catalog(_) => {
                ProtocolFamilyClassification::Pending
            }
        }
    }
}

fn merge_protocol_model_evidence(
    current: ProtocolModelIdentityEvidence,
    observed: ProtocolModelIdentityEvidence,
) -> ProtocolModelIdentityEvidence {
    match (current, observed) {
        (ProtocolModelIdentityEvidence::Missing, observed)
        | (observed, ProtocolModelIdentityEvidence::Missing) => observed,
        (ProtocolModelIdentityEvidence::Malformed, _)
        | (_, ProtocolModelIdentityEvidence::Malformed) => ProtocolModelIdentityEvidence::Malformed,
        (
            ProtocolModelIdentityEvidence::ModelId(current),
            ProtocolModelIdentityEvidence::ModelId(observed),
        ) if current == observed => ProtocolModelIdentityEvidence::ModelId(current),
        (
            ProtocolModelIdentityEvidence::ModelId(current),
            ProtocolModelIdentityEvidence::ModelId(observed),
        ) => {
            let current_known = veteran_model_id_is_known(current.model_id);
            let observed_known = veteran_model_id_is_known(observed.model_id);
            match (current_known, observed_known) {
                (true, false) => ProtocolModelIdentityEvidence::ModelId(current),
                (false, true) => ProtocolModelIdentityEvidence::ModelId(observed),
                _ => ProtocolModelIdentityEvidence::Malformed,
            }
        }
    }
}

fn veteran_model_id_is_known(model_id: u16) -> bool {
    identify_known_model(&StagedIdentityInput {
        advertised_name: None,
        gatt: &[] as &[GattFingerprint],
        stream_family: ProtocolFamilyClassification::Pending,
        banner_model: IdentityBannerEvidence::Missing,
        protocol_model: ProtocolModelIdentityEvidence::model_id(
            ProtocolFamily::VeteranLeaperkimNosfet,
            model_id,
        ),
    })
    .model
    .is_some()
}

/// Model evidence parsed from untrusted identity bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParsedModelBanner<'a> {
    /// Model name text extracted from a recognized identity banner.
    pub model: &'a str,
}

/// Parsed identity banner evidence from untrusted bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentityBannerEvidence<'a> {
    /// No identity banner was present.
    Missing,

    /// A recognized model-name banner was present.
    Model(ParsedModelBanner<'a>),

    /// The bytes looked like identity evidence but were malformed.
    Malformed,
}

impl<'a> IdentityBannerEvidence<'a> {
    /// Creates model-name banner evidence.
    #[must_use]
    pub const fn model(model: &'a str) -> Self {
        Self::Model(ParsedModelBanner { model })
    }
}

/// Parses untrusted identity bytes as model banner evidence.
#[must_use]
pub fn parse_model_banner(bytes: &[u8]) -> IdentityBannerEvidence<'_> {
    parse_begode_model_banner(bytes)
}

impl StagedIdentityResolution {
    const NO_MATCH: Self = Self {
        model: None,
        outcome: StagedIdentityOutcome::NoMatch,
        confidence: IdentityConfidence::NoMatch,
        evidence: IdentityEvidence::empty(),
        protocol_model: ProtocolModelIdentityEvidence::Missing,
    };
}

/// Identifies the best registry model candidate from staged, non-actuating evidence.
#[must_use]
pub fn identify_model(
    input: &StagedIdentityInput<'_, impl Clone + IntoIterator<Item: Borrow<GattFingerprint>>>,
    registry: &[&'static ModelRegistryEntry],
) -> StagedIdentityResolution {
    protocol_model_resolution(input, registry).unwrap_or_else(|| {
        protocol_family_from_classification(input.stream_family).map_or_else(
            || hints_only_resolution(input, registry),
            |expected_family| {
                best_resolution(
                    registry
                        .iter()
                        .copied()
                        .filter(|entry| entry.protocol_family == expected_family)
                        .map(|entry| family_resolution(input, entry)),
                )
            },
        )
    })
}

/// Identifies the best known model from the crate-owned compile-time registry.
#[must_use]
pub fn identify_known_model(
    input: &StagedIdentityInput<'_, impl Clone + IntoIterator<Item: Borrow<GattFingerprint>>>,
) -> StagedIdentityResolution {
    identify_model(input, &crate::MODEL_REGISTRY)
}

/// Returns a unique supported model in the detected protocol family after probing is exhausted.
#[must_use]
pub fn closest_known_model(
    input: &StagedIdentityInput<'_, impl Clone + IntoIterator<Item: Borrow<GattFingerprint>>>,
) -> Option<&'static ModelRegistryEntry> {
    if let Some(model) = identify_known_model(input).model {
        return Some(model);
    }
    let family = match input.protocol_model {
        ProtocolModelIdentityEvidence::ModelId(model) => Some(model.family),
        ProtocolModelIdentityEvidence::Missing | ProtocolModelIdentityEvidence::Malformed => {
            protocol_family_from_classification(input.stream_family)
        }
    }?;
    let mut candidates = crate::MODEL_REGISTRY
        .iter()
        .copied()
        .filter(|entry| entry.protocol_family == family);
    let closest = candidates.next()?;
    candidates.next().is_none().then_some(closest)
}

fn hints_only_resolution(
    input: &StagedIdentityInput<'_, impl Clone + IntoIterator<Item: Borrow<GattFingerprint>>>,
    registry: &[&'static ModelRegistryEntry],
) -> StagedIdentityResolution {
    registry
        .iter()
        .copied()
        .map(|entry| StagedIdentityResolution {
            model: None,
            outcome: StagedIdentityOutcome::HintsOnly,
            confidence: IdentityConfidence::HintsOnly,
            evidence: candidate_hints(input, entry),
            protocol_model: input.protocol_model,
        })
        .filter(|resolution| resolution.evidence != IdentityEvidence::empty())
        .max_by_key(|resolution| resolution.confidence)
        .unwrap_or(StagedIdentityResolution::NO_MATCH)
}

fn protocol_model_resolution(
    input: &StagedIdentityInput<'_, impl Clone + IntoIterator<Item: Borrow<GattFingerprint>>>,
    registry: &[&'static ModelRegistryEntry],
) -> Option<StagedIdentityResolution> {
    match input.protocol_model {
        ProtocolModelIdentityEvidence::Missing => None,
        ProtocolModelIdentityEvidence::Malformed => Some(StagedIdentityResolution {
            model: None,
            outcome: StagedIdentityOutcome::Malformed,
            confidence: IdentityConfidence::NoMatch,
            evidence: IdentityEvidence::empty().with_protocol_model_id(),
            protocol_model: input.protocol_model,
        }),
        ProtocolModelIdentityEvidence::ModelId(model_id) => {
            let matched = registry
                .iter()
                .copied()
                .filter(|entry| {
                    entry.protocol_family == model_id.family
                        && entry
                            .wire_model_id
                            .is_some_and(|wire_model_id| wire_model_id.value == model_id.model_id)
                })
                .map(|entry| StagedIdentityResolution {
                    model: Some(entry),
                    outcome: StagedIdentityOutcome::Matched,
                    confidence: IdentityConfidence::Model,
                    evidence: candidate_hints(input, entry)
                        .with_passive_family_match()
                        .with_protocol_model_id(),
                    protocol_model: input.protocol_model,
                });
            let resolution = best_resolution(matched);
            Some(if resolution.outcome == StagedIdentityOutcome::NoMatch {
                StagedIdentityResolution {
                    model: None,
                    outcome: StagedIdentityOutcome::FamilyOnly,
                    confidence: IdentityConfidence::FamilyOnly,
                    evidence: IdentityEvidence::empty()
                        .with_passive_family_match()
                        .with_protocol_model_id(),
                    protocol_model: input.protocol_model,
                }
            } else {
                resolution
            })
        }
    }
}

fn family_resolution<GattEvidence>(
    input: &StagedIdentityInput<'_, GattEvidence>,
    entry: &'static ModelRegistryEntry,
) -> StagedIdentityResolution
where
    GattEvidence: Clone + IntoIterator,
    GattEvidence::Item: Borrow<GattFingerprint>,
{
    let evidence = candidate_hints(input, entry).with_passive_family_match();
    match input.banner_model {
        IdentityBannerEvidence::Model(ParsedModelBanner { model })
            if model_name_matches(model, entry) =>
        {
            StagedIdentityResolution {
                model: Some(entry),
                outcome: StagedIdentityOutcome::Matched,
                confidence: IdentityConfidence::Model,
                evidence: evidence.with_banner_model_match(),
                protocol_model: input.protocol_model,
            }
        }
        IdentityBannerEvidence::Model(_) => StagedIdentityResolution {
            model: None,
            outcome: StagedIdentityOutcome::Conflict,
            confidence: IdentityConfidence::NoMatch,
            evidence,
            protocol_model: input.protocol_model,
        },
        IdentityBannerEvidence::Malformed => StagedIdentityResolution {
            model: None,
            outcome: StagedIdentityOutcome::Malformed,
            confidence: IdentityConfidence::NoMatch,
            evidence,
            protocol_model: input.protocol_model,
        },
        IdentityBannerEvidence::Missing => StagedIdentityResolution {
            model: None,
            outcome: StagedIdentityOutcome::FamilyOnly,
            confidence: IdentityConfidence::FamilyOnly,
            evidence,
            protocol_model: input.protocol_model,
        },
    }
}

impl<'a> From<ParsedModelBanner<'a>> for IdentityBannerEvidence<'a> {
    fn from(banner: ParsedModelBanner<'a>) -> Self {
        Self::Model(banner)
    }
}

fn best_resolution(
    resolutions: impl IntoIterator<Item = StagedIdentityResolution>,
) -> StagedIdentityResolution {
    let mut best = StagedIdentityResolution::NO_MATCH;
    let mut ambiguous = false;
    for resolution in resolutions {
        match resolution_rank(resolution).cmp(&resolution_rank(best)) {
            core::cmp::Ordering::Greater => {
                best = resolution;
                ambiguous = false;
            }
            core::cmp::Ordering::Equal if resolution_rank(resolution) > 0 => {
                ambiguous = true;
            }
            core::cmp::Ordering::Equal | core::cmp::Ordering::Less => {}
        }
    }
    if ambiguous {
        StagedIdentityResolution {
            model: None,
            outcome: StagedIdentityOutcome::Ambiguous,
            confidence: best.confidence,
            evidence: best.evidence,
            protocol_model: best.protocol_model,
        }
    } else {
        best
    }
}

const fn resolution_rank(resolution: StagedIdentityResolution) -> u8 {
    match resolution.outcome {
        StagedIdentityOutcome::NoMatch => 0,
        StagedIdentityOutcome::Malformed => 1,
        StagedIdentityOutcome::Conflict => 2,
        StagedIdentityOutcome::HintsOnly => 3,
        StagedIdentityOutcome::FamilyOnly => 4,
        StagedIdentityOutcome::Matched => 5,
        StagedIdentityOutcome::Ambiguous => 6,
    }
}

fn candidate_hints<GattEvidence>(
    input: &StagedIdentityInput<'_, GattEvidence>,
    entry: &ModelRegistryEntry,
) -> IdentityEvidence
where
    GattEvidence: Clone + IntoIterator,
    GattEvidence::Item: Borrow<GattFingerprint>,
{
    [
        input
            .advertised_name
            .is_some_and(|name| model_name_matches(name, entry))
            .then_some(IdentityEvidence::with_advertised_name_hint as fn(IdentityEvidence) -> _),
        gatt_matches(input.gatt.clone(), entry.gatt)
            .then_some(IdentityEvidence::with_gatt_hint as fn(IdentityEvidence) -> _),
    ]
    .into_iter()
    .flatten()
    .fold(IdentityEvidence::empty(), |evidence, with_hint| {
        with_hint(evidence)
    })
}

const fn protocol_family_from_classification(
    classification: ProtocolFamilyClassification,
) -> Option<ProtocolFamily> {
    match classification {
        ProtocolFamilyClassification::Known(family) => Some(family),
        ProtocolFamilyClassification::Pending | ProtocolFamilyClassification::Unknown => None,
    }
}

fn model_name_matches(name: &str, entry: &ModelRegistryEntry) -> bool {
    contains_ascii_ignore_case(name, entry.model.as_str())
        || entry
            .advertised_name_hints
            .iter()
            .copied()
            .any(|hint| contains_ascii_ignore_case(name, hint))
}

fn parse_begode_model_banner(bytes: &[u8]) -> IdentityBannerEvidence<'_> {
    match classify_begode_ascii_banner(bytes) {
        BegodeBannerParse::Banner(BegodeBanner::ModelName(model)) => {
            IdentityBannerEvidence::model(model)
        }
        BegodeBannerParse::NonAscii if bytes.starts_with(b"NAME") => {
            IdentityBannerEvidence::Malformed
        }
        BegodeBannerParse::Banner(BegodeBanner::Firmware { .. } | BegodeBanner::Imu(_))
        | BegodeBannerParse::Empty
        | BegodeBannerParse::BinaryFrame
        | BegodeBannerParse::NonAscii
        | BegodeBannerParse::UnknownText => IdentityBannerEvidence::Missing,
    }
}

fn gatt_matches<GattEvidence>(observed: GattEvidence, expected: &[GattFingerprint]) -> bool
where
    GattEvidence: IntoIterator,
    GattEvidence::Item: Borrow<GattFingerprint>,
{
    observed.into_iter().any(|observed| {
        let observed = observed.borrow();
        expected.iter().any(|expected| {
            observed.service == expected.service
                && observed.characteristic == expected.characteristic
                && roles_include(observed, expected)
        })
    })
}

fn roles_include(observed: &GattFingerprint, expected: &GattFingerprint) -> bool {
    (!expected.roles.supports_read() || observed.roles.supports_read())
        && (!expected.roles.supports_write() || observed.roles.supports_write())
        && (!expected.roles.supports_write_without_response()
            || observed.roles.supports_write_without_response())
        && (!expected.roles.supports_notify() || observed.roles.supports_notify())
        && (!expected.roles.supports_indicate() || observed.roles.supports_indicate())
}

fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();

    !needle.is_empty()
        && haystack.len() >= needle.len()
        && haystack
            .windows(needle.len())
            .any(|window| ascii_eq_ignore_case(window, needle))
}

fn ascii_eq_ignore_case(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| left.eq_ignore_ascii_case(right))
}

#[cfg(test)]
#[allow(unused_qualifications)]
mod tests {
    use cutout_core::{
        Capabilities, GattChannel, GattFingerprint, GattRoles, ModelRegistryEntry,
        MonotonicTimestamp, ProtocolFamily, VerificationStatus,
    };

    use crate::{
        BEGODE_DATA_CHANNEL, BEGODE_FALCON_REGISTRY_ENTRY, BEGODE_SERVICE_CHANNEL,
        DeviceDetectionEvent, DeviceDetectionResolution,
        DeviceDetectionSession as ProtocolDetectionSession, IdentityBannerEvidence,
        IdentityConfidence, IdentityEvidence, ModelBanner, NOSFET_AERO_REGISTRY_ENTRY,
        PendingProbe, ProtocolFamilyClassification, ProtocolFamilyState,
        ProtocolModelIdentityEvidence, StagedIdentityInput, StagedIdentityOutcome,
        closest_known_model, identify_known_model, identify_model, parse_model_banner,
    };

    const BEGODE_GATT: [GattFingerprint; 1] = [GattFingerprint {
        service: BEGODE_SERVICE_CHANNEL,
        characteristic: BEGODE_DATA_CHANNEL,
        roles: GattRoles::empty()
            .with_write_without_response()
            .with_notify(),
        verification: VerificationStatus::HardwareVerified,
    }];
    const UNKNOWN_GATT: GattFingerprint = GattFingerprint {
        service: GattChannel::from_bytes([0x11; 16]),
        characteristic: GattChannel::from_bytes([0x22; 16]),
        roles: GattRoles::empty(),
        verification: VerificationStatus::Inferred,
    };
    const NO_GATT: [GattFingerprint; 0] = [];
    const BEGODE_LIVE_A_FRAME: [u8; 24] =
        hex_literal::hex!("55aa17750538007602eefb64f4941481000900185a5a5a5a");

    struct DeviceDetectionSession {
        root: cutout_core::CutoutSessionState,
        detector: ProtocolDetectionSession,
        resolution: DeviceDetectionResolution,
    }

    impl DeviceDetectionSession {
        fn new() -> Self {
            let root = cutout_core::CutoutSessionState::default();
            let detector = ProtocolDetectionSession::new();
            let resolution = detector.resolution(&root);
            Self {
                root,
                detector,
                resolution,
            }
        }

        fn observe(&mut self, event: DeviceDetectionEvent<'_>) -> DeviceDetectionResolution {
            self.resolution = self.detector.observe(&mut self.root, event);
            self.resolution.clone()
        }

        fn resolution(&self) -> &DeviceDetectionResolution {
            &self.resolution
        }
    }

    fn synthetic_veteran_frame_with_model_id(model_id: u16) -> [u8; 42] {
        let mut bytes = [0_u8; 42];
        bytes[0..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 38]);
        bytes[28..30].copy_from_slice(&(model_id * 1_000).to_be_bytes());
        bytes
    }

    #[test]
    fn identification_queries_wait_for_family_and_each_previous_reply() {
        let mut session = DeviceDetectionSession::new();
        let begin = |session: &mut DeviceDetectionSession, at| {
            session
                .detector
                .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(at))
        };
        assert_eq!(
            begin(&mut session, 0),
            crate::IdentificationProbePlan::Unsupported
        );
        session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        for (at, payload, reply) in [
            (1, b"N".as_slice(), b"NAME:Falcon\r\n".as_slice()),
            (100, b"V".as_slice(), b"GW1621003".as_slice()),
            (200, b"M".as_slice(), b"MPU6500".as_slice()),
        ] {
            let crate::IdentificationProbePlan::Writes(writes) = begin(&mut session, at) else {
                panic!("expected next query")
            };
            assert_eq!(writes.len(), 1);
            assert_eq!(writes[0].payload.as_slice(), payload);
            assert_eq!(
                begin(&mut session, at + 1),
                crate::IdentificationProbePlan::AlreadyPending
            );
            session.observe(DeviceDetectionEvent::Notification { bytes: reply });
        }
        assert_eq!(
            begin(&mut session, 300),
            crate::IdentificationProbePlan::Unsupported
        );
        assert_eq!(
            session.resolution().staged.model,
            Some(&BEGODE_FALCON_REGISTRY_ENTRY)
        );
    }

    #[test]
    fn direct_begode_probe_write_advances_the_shared_query_cursor() {
        let mut session = DeviceDetectionSession::new();
        session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        let _ = session.detector.observe_probe_write_at(
            &mut session.root,
            PendingProbe::BegodeName,
            MonotonicTimestamp::new(1),
        );
        assert_eq!(
            session
                .detector
                .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(2)),
            crate::IdentificationProbePlan::AlreadyPending
        );
        session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME:Falcon\r\n",
        });
        let crate::IdentificationProbePlan::Writes(writes) = session
            .detector
            .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(3))
        else {
            panic!("expected firmware query after direct name query")
        };
        assert_eq!(writes[0].probe, PendingProbe::BegodeFirmware);
    }

    #[test]
    fn begode_probe_request_payload_maps_to_its_pending_response() {
        for encoded in crate::begode_identification_probes() {
            assert_eq!(
                crate::begode_probe_for_request_payload(encoded.payload.as_slice()),
                Some(encoded.probe)
            );
        }

        assert_eq!(crate::begode_probe_for_request_payload(b""), None);
        assert_eq!(crate::begode_probe_for_request_payload(b"N?"), None);
        assert_eq!(crate::begode_probe_for_request_payload(b"X"), None);
    }

    #[test]
    fn identification_timeouts_advance_once_and_conflicts_stop_remaining_queries() {
        let mut session = DeviceDetectionSession::new();
        session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        for (at, expected) in [(0, b"N"), (2_001, b"V"), (4_002, b"M")] {
            let crate::IdentificationProbePlan::Writes(writes) = session
                .detector
                .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(at))
            else {
                panic!("expected one query after preceding timeout")
            };
            assert_eq!(writes[0].payload.as_slice(), expected);
            assert!(
                session
                    .detector
                    .expire_pending_probes(&mut session.root, MonotonicTimestamp::new(at + 2_000),)
                    .is_empty()
            );
            assert_eq!(
                session
                    .detector
                    .expire_pending_probes(&mut session.root, MonotonicTimestamp::new(at + 2_001),)
                    .len(),
                1
            );
        }
        assert_eq!(
            session
                .detector
                .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(6_003)),
            crate::IdentificationProbePlan::Unsupported
        );

        session.detector = ProtocolDetectionSession::new();
        assert!(matches!(
            session
                .detector
                .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(7_000)),
            crate::IdentificationProbePlan::Writes(_)
        ));
        session.observe(DeviceDetectionEvent::Notification {
            bytes: &synthetic_veteran_frame_with_model_id(43),
        });
        assert_eq!(
            session
                .detector
                .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(7_001)),
            crate::IdentificationProbePlan::Unsupported
        );
        assert_eq!(session.detector.next_probe_expiry(&session.root), None);
    }

    #[test]
    fn advertised_name_and_shared_gatt_are_hints_only() {
        let resolution = identify_model(
            &StagedIdentityInput {
                advertised_name: Some("Falcon"),
                gatt: &BEGODE_GATT,
                stream_family: ProtocolFamilyClassification::Pending,
                banner_model: IdentityBannerEvidence::Missing,
                protocol_model: ProtocolModelIdentityEvidence::Missing,
            },
            &[&BEGODE_FALCON_REGISTRY_ENTRY],
        );

        assert_eq!(resolution.confidence, IdentityConfidence::HintsOnly);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::HintsOnly);
        assert_eq!(resolution.model, None);
        assert!(resolution.evidence.has_advertised_name_hint());
        assert!(resolution.evidence.has_gatt_hint());
    }

    #[test]
    fn begode_family_magic_without_model_evidence_does_not_resolve_falcon() {
        let resolution = identify_model(
            &StagedIdentityInput {
                advertised_name: None,
                gatt: &BEGODE_GATT,
                stream_family: ProtocolFamilyClassification::Known(ProtocolFamily::BegodeGotway),
                banner_model: IdentityBannerEvidence::Missing,
                protocol_model: ProtocolModelIdentityEvidence::Missing,
            },
            &[&BEGODE_FALCON_REGISTRY_ENTRY],
        );

        assert_eq!(resolution.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::FamilyOnly);
        assert_eq!(resolution.model, None);
        assert!(resolution.evidence.has_passive_family_match());
    }

    #[test]
    fn begode_family_magic_and_name_banner_resolve_falcon() {
        let input = StagedIdentityInput {
            advertised_name: Some("Begode_Falcon"),
            gatt: &BEGODE_GATT,
            stream_family: ProtocolFamilyClassification::Known(ProtocolFamily::BegodeGotway),
            banner_model: IdentityBannerEvidence::model("Falcon"),
            protocol_model: ProtocolModelIdentityEvidence::Missing,
        };
        let resolution = identify_model(&input, &[&BEGODE_FALCON_REGISTRY_ENTRY]);
        let known_resolution = identify_known_model(&input);

        assert_eq!(known_resolution, resolution);
        assert_eq!(resolution.confidence, IdentityConfidence::Model);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::Matched);
        assert_eq!(resolution.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
        assert!(resolution.evidence.has_banner_model_match());
    }

    #[test]
    fn known_model_identification_uses_protocol_owned_registry() {
        let resolution = identify_known_model(&StagedIdentityInput {
            advertised_name: Some("Begode_Falcon"),
            gatt: &BEGODE_GATT,
            stream_family: ProtocolFamilyClassification::Known(ProtocolFamily::BegodeGotway),
            banner_model: IdentityBannerEvidence::model("Falcon"),
            protocol_model: ProtocolModelIdentityEvidence::Missing,
        });

        assert_eq!(resolution.confidence, IdentityConfidence::Model);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::Matched);
        assert_eq!(resolution.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
        assert!(resolution.evidence.has_banner_model_match());
    }

    #[test]
    fn identity_accepts_streamed_gatt_evidence_without_a_slice() {
        let resolution = identify_known_model(&StagedIdentityInput {
            advertised_name: None,
            gatt: BEGODE_GATT.iter().copied(),
            stream_family: ProtocolFamilyClassification::Pending,
            banner_model: IdentityBannerEvidence::Missing,
            protocol_model: ProtocolModelIdentityEvidence::Missing,
        });

        assert_eq!(resolution.confidence, IdentityConfidence::HintsOnly);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::HintsOnly);
        assert!(resolution.evidence.has_gatt_hint());
    }

    #[test]
    fn identity_parsers_find_model_banner_without_transport_knowing_family_type() {
        assert_eq!(
            parse_model_banner(b"NAME=Falcon"),
            IdentityBannerEvidence::model("Falcon")
        );
        assert_eq!(
            parse_model_banner(&[0x55, 0xaa, 0x20, 0x20]),
            IdentityBannerEvidence::Missing
        );
    }

    #[test]
    fn identity_parsers_tag_malformed_model_banner() {
        assert_eq!(
            parse_model_banner(b"NAME=Falcon\x00"),
            IdentityBannerEvidence::Malformed
        );
    }

    #[test]
    fn malformed_banner_evidence_reports_malformed_identity() {
        let resolution = identify_model(
            &StagedIdentityInput {
                advertised_name: Some("Begode_Falcon"),
                gatt: &BEGODE_GATT,
                stream_family: ProtocolFamilyClassification::Known(ProtocolFamily::BegodeGotway),
                banner_model: IdentityBannerEvidence::Malformed,
                protocol_model: ProtocolModelIdentityEvidence::Missing,
            },
            &[&BEGODE_FALCON_REGISTRY_ENTRY],
        );

        assert_eq!(resolution.confidence, IdentityConfidence::NoMatch);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::Malformed);
        assert_eq!(resolution.model, None);
        assert!(resolution.evidence.has_passive_family_match());
        assert!(!resolution.evidence.has_banner_model_match());
    }

    #[test]
    fn conflicting_stream_family_rejects_advertised_name_match() {
        let resolution = identify_model(
            &StagedIdentityInput {
                advertised_name: Some("Falcon"),
                gatt: &BEGODE_GATT,
                stream_family: ProtocolFamilyClassification::Known(
                    ProtocolFamily::VeteranLeaperkimNosfet,
                ),
                banner_model: IdentityBannerEvidence::model("Falcon"),
                protocol_model: ProtocolModelIdentityEvidence::Missing,
            },
            &[&BEGODE_FALCON_REGISTRY_ENTRY],
        );

        assert_eq!(resolution.confidence, IdentityConfidence::NoMatch);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::NoMatch);
        assert_eq!(resolution.model, None);
        assert_eq!(resolution.evidence, IdentityEvidence::empty());
    }

    #[test]
    fn different_name_banner_reports_conflict() {
        let resolution = identify_model(
            &StagedIdentityInput {
                advertised_name: Some("Begode_Master"),
                gatt: &BEGODE_GATT,
                stream_family: ProtocolFamilyClassification::Known(ProtocolFamily::BegodeGotway),
                banner_model: IdentityBannerEvidence::model("Master"),
                protocol_model: ProtocolModelIdentityEvidence::Missing,
            },
            &[&BEGODE_FALCON_REGISTRY_ENTRY],
        );

        assert_eq!(resolution.confidence, IdentityConfidence::NoMatch);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::Conflict);
        assert_eq!(resolution.model, None);
        assert!(resolution.evidence.has_passive_family_match());
        assert!(!resolution.evidence.has_banner_model_match());
    }

    #[test]
    fn duplicate_matching_models_report_ambiguity() {
        static OTHER_FALCON: ModelRegistryEntry = ModelRegistryEntry {
            manufacturer: cutout_core::ManufacturerKey::new("Other"),
            model: cutout_core::ModelKey::new("Falcon"),
            protocol_family: ProtocolFamily::BegodeGotway,
            advertised_name_hints: &["Falcon"],
            wire_model_id: None,
            battery: None,
            bms: None,
            gatt: &BEGODE_GATT,
            capabilities: Capabilities::from_supported_commands([]),
            verification: VerificationStatus::Inferred,
        };
        let resolution = identify_model(
            &StagedIdentityInput {
                advertised_name: Some("Falcon"),
                gatt: &BEGODE_GATT,
                stream_family: ProtocolFamilyClassification::Known(ProtocolFamily::BegodeGotway),
                banner_model: IdentityBannerEvidence::model("Falcon"),
                protocol_model: ProtocolModelIdentityEvidence::Missing,
            },
            &[&BEGODE_FALCON_REGISTRY_ENTRY, &OTHER_FALCON],
        );

        assert_eq!(resolution.confidence, IdentityConfidence::Model);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::Ambiguous);
        assert_eq!(resolution.model, None);
        assert!(resolution.evidence.has_banner_model_match());
    }

    #[test]
    fn overlapping_gatt_and_family_without_model_evidence_is_ambiguous() {
        static OTHER_BEGODE: ModelRegistryEntry = ModelRegistryEntry {
            manufacturer: cutout_core::ManufacturerKey::new("Other"),
            model: cutout_core::ModelKey::new("Shared Pipe"),
            protocol_family: ProtocolFamily::BegodeGotway,
            advertised_name_hints: &["Shared"],
            wire_model_id: None,
            battery: None,
            bms: None,
            gatt: &BEGODE_GATT,
            capabilities: Capabilities::from_supported_commands([]),
            verification: VerificationStatus::Inferred,
        };

        let resolution = identify_model(
            &StagedIdentityInput {
                advertised_name: Some("Shared"),
                gatt: &BEGODE_GATT,
                stream_family: ProtocolFamilyClassification::Known(ProtocolFamily::BegodeGotway),
                banner_model: IdentityBannerEvidence::Missing,
                protocol_model: ProtocolModelIdentityEvidence::Missing,
            },
            &[&BEGODE_FALCON_REGISTRY_ENTRY, &OTHER_BEGODE],
        );

        assert_eq!(resolution.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::Ambiguous);
        assert_eq!(resolution.model, None);
        assert!(resolution.evidence.has_gatt_hint());
        assert!(resolution.evidence.has_passive_family_match());
        assert!(!resolution.evidence.has_banner_model_match());
    }

    #[test]
    fn veteran_protocol_model_id_resolves_registered_aero() {
        let resolution = identify_known_model(&StagedIdentityInput {
            advertised_name: Some("NF2557"),
            gatt: NO_GATT,
            stream_family: ProtocolFamilyClassification::Pending,
            banner_model: IdentityBannerEvidence::Missing,
            protocol_model: ProtocolModelIdentityEvidence::model_id(
                ProtocolFamily::VeteranLeaperkimNosfet,
                43,
            ),
        });

        assert_eq!(resolution.confidence, IdentityConfidence::Model);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::Matched);
        assert_eq!(resolution.model, Some(&NOSFET_AERO_REGISTRY_ENTRY));
        assert_eq!(
            resolution.protocol_model,
            ProtocolModelIdentityEvidence::model_id(ProtocolFamily::VeteranLeaperkimNosfet, 43)
        );
        assert!(resolution.evidence.has_protocol_model_id());
    }

    #[test]
    fn unknown_veteran_protocol_model_id_preserves_family_without_inventing_aero() {
        let resolution = identify_known_model(&StagedIdentityInput {
            advertised_name: Some("Aero"),
            gatt: NO_GATT,
            stream_family: ProtocolFamilyClassification::Pending,
            banner_model: IdentityBannerEvidence::Missing,
            protocol_model: ProtocolModelIdentityEvidence::model_id(
                ProtocolFamily::VeteranLeaperkimNosfet,
                99,
            ),
        });

        assert_eq!(resolution.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::FamilyOnly);
        assert_eq!(resolution.model, None);
        assert_eq!(
            resolution.protocol_model,
            ProtocolModelIdentityEvidence::model_id(ProtocolFamily::VeteranLeaperkimNosfet, 99)
        );
        assert!(resolution.evidence.has_protocol_model_id());
    }

    #[test]
    fn exhausted_unknown_model_id_selects_unique_supported_family_match() {
        let input = StagedIdentityInput {
            advertised_name: None,
            gatt: NO_GATT,
            stream_family: ProtocolFamilyClassification::Pending,
            banner_model: IdentityBannerEvidence::Missing,
            protocol_model: ProtocolModelIdentityEvidence::model_id(
                ProtocolFamily::VeteranLeaperkimNosfet,
                99,
            ),
        };

        assert_eq!(
            closest_known_model(&input),
            Some(&NOSFET_AERO_REGISTRY_ENTRY)
        );
    }

    #[test]
    fn caller_owned_detection_session_keeps_name_hint_unconfirmed() {
        let mut session = DeviceDetectionSession::new();

        let _ = session.observe(DeviceDetectionEvent::Advertisement {
            name: Some(b"NF2557"),
        });
        let update = session.observe(DeviceDetectionEvent::Gatt { gatt: &BEGODE_GATT });

        assert_ne!(update.staged.confidence, IdentityConfidence::Model);
        assert_eq!(update.staged.model, None);
        assert_eq!(update.protocol, crate::ProtocolFamilyState::Unknown);
        assert_eq!(
            update.advertised_name.as_ref().and_then(|name| name.get()),
            Some("NF2557")
        );
        assert_eq!(session.resolution(), &update);
    }

    #[test]
    fn caller_owned_detection_session_keeps_gotway_name_hint_unconfirmed() {
        let mut session = DeviceDetectionSession::new();

        let _ = session.observe(DeviceDetectionEvent::Advertisement {
            name: Some(b"GotWay_002441"),
        });
        let update = session.observe(DeviceDetectionEvent::Gatt { gatt: &BEGODE_GATT });

        assert_ne!(update.staged.confidence, IdentityConfidence::Model);
        assert_eq!(update.staged.model, None);
        assert_eq!(update.protocol, crate::ProtocolFamilyState::Unknown);
        assert_eq!(
            update.advertised_name.as_ref().and_then(|name| name.get()),
            Some("GotWay_002441")
        );
    }

    #[test]
    fn caller_owned_detection_session_preserves_complete_gatt_inventory() {
        let mut session = DeviceDetectionSession::new();
        let mut gatt = [UNKNOWN_GATT; 17];
        gatt[16] = BEGODE_GATT[0];

        let update = session.observe(DeviceDetectionEvent::Gatt { gatt: &gatt });

        assert_eq!(session.root.identity().gatt, gatt);
        assert_eq!(update.protocol, ProtocolFamilyState::Unknown);
        assert_eq!(update.staged.model, None);
        session.root.select_discovered_platform("selected".into());
        session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        assert!(matches!(
            session
                .detector
                .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(1)),
            crate::IdentificationProbePlan::Writes(_)
        ));
    }

    #[test]
    fn resolved_veteran_protocol_does_not_start_begode_identity_probes() {
        let mut session = DeviceDetectionSession::new();
        session.root.identity_mut().protocol_family = Some(ProtocolFamily::VeteranLeaperkimNosfet);
        session.root.select_discovered_platform("selected".into());

        assert_eq!(
            session
                .detector
                .begin_identification_probes(&mut session.root, MonotonicTimestamp::new(1)),
            crate::IdentificationProbePlan::Unsupported
        );
        assert_eq!(session.root.identity().next_probe_expiry(), None);
    }

    #[test]
    fn veteran_wire_evidence_retires_pending_begode_probe_state() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        assert!(session.root.identity().next_probe_expiry().is_some());

        let frame = synthetic_veteran_frame_with_model_id(43);
        let update = session.observe(DeviceDetectionEvent::Notification { bytes: &frame });

        assert_eq!(update.protocol, ProtocolFamilyState::VeteranLeaperkimNosfet);
        assert_eq!(update.missing_probe_response, None);
        assert_eq!(session.root.identity().next_probe_expiry(), None);
    }

    #[test]
    fn caller_owned_detection_session_retains_non_utf8_advertisement_bytes() {
        let mut session = DeviceDetectionSession::new();

        let update = session.observe(DeviceDetectionEvent::Advertisement {
            name: Some(&[b'N', b'F', 0xff]),
        });

        let advertised_name = update.advertised_name.as_ref().unwrap();
        assert_eq!(advertised_name.as_bytes(), &[b'N', b'F', 0xff]);
        assert_eq!(advertised_name.get(), None);
        assert_eq!(update.staged.outcome, StagedIdentityOutcome::NoMatch);
    }

    #[test]
    fn caller_owned_detection_session_associates_probe_followed_by_banner() {
        let mut session = DeviceDetectionSession::new();

        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME:Falcon",
        });

        assert_eq!(update.staged.outcome, StagedIdentityOutcome::NoMatch);
        assert_eq!(
            update.model_banner.as_ref().and_then(|banner| banner.get()),
            Some("Falcon")
        );
    }

    #[test]
    fn root_owned_detection_session_retains_ordered_identity_evidence() {
        let mut root = cutout_core::CutoutSessionState::default();
        let mut session = ProtocolDetectionSession::new();

        let _ = session.observe(
            &mut root,
            DeviceDetectionEvent::Advertisement {
                name: Some(b"GotWay_002441"),
            },
        );
        let _ = session.observe(
            &mut root,
            DeviceDetectionEvent::ProbeWrite {
                probe: PendingProbe::BegodeName,
            },
        );
        let resolution = session.observe(
            &mut root,
            DeviceDetectionEvent::Notification {
                bytes: b"NAME:Falcon",
            },
        );

        assert_eq!(
            root.identity()
                .advertised_name
                .as_ref()
                .and_then(|name| name.get()),
            Some("GotWay_002441")
        );
        assert_eq!(
            root.identity()
                .model_banner
                .as_ref()
                .and_then(ModelBanner::get),
            Some("Falcon")
        );
        assert_eq!(resolution.model_banner, root.identity().model_banner);
    }

    #[test]
    fn caller_owned_detection_session_records_missing_begode_model_probe_response() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });

        let resolution = session.observe(DeviceDetectionEvent::ProbeTimeout {
            probe: PendingProbe::BegodeName,
        });

        assert_eq!(
            resolution.missing_probe_response,
            Some(PendingProbe::BegodeName)
        );
        assert_eq!(resolution.model_banner, None);
        assert_eq!(resolution.staged.model, None);
        assert!(!resolution.awaits_passive_evidence());
    }

    #[test]
    fn caller_owned_detection_session_ignores_stale_begode_model_probe_timeout() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME:Falcon",
        });

        let resolution = session.observe(DeviceDetectionEvent::ProbeTimeout {
            probe: PendingProbe::BegodeName,
        });

        assert_eq!(resolution.missing_probe_response, None);
        assert_eq!(
            resolution.model_banner.as_ref().and_then(ModelBanner::get),
            Some("Falcon")
        );
    }

    #[test]
    fn caller_owned_detection_session_records_malformed_begode_model_probe_response() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });

        let resolution = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon\0",
        });

        assert_eq!(
            resolution.malformed_probe_response,
            Some(PendingProbe::BegodeName)
        );
        assert_eq!(resolution.missing_probe_response, None);
        assert_eq!(
            resolution.model_banner.as_ref().map(ModelBanner::as_bytes),
            Some(b"Falcon\0".as_slice())
        );
        assert_eq!(resolution.staged.model, None);
        assert!(!resolution.awaits_passive_evidence());
    }

    #[test]
    fn caller_owned_detection_session_confirms_aero_from_veteran_model_id_without_name() {
        let mut session = DeviceDetectionSession::new();
        let frame = synthetic_veteran_frame_with_model_id(43);

        let update = session.observe(DeviceDetectionEvent::Notification { bytes: &frame });

        assert_eq!(
            update.protocol,
            crate::ProtocolFamilyState::VeteranLeaperkimNosfet
        );
        assert_eq!(update.staged.confidence, IdentityConfidence::Model);
        assert_eq!(update.staged.outcome, StagedIdentityOutcome::Matched);
        assert_eq!(update.staged.model, Some(&NOSFET_AERO_REGISTRY_ENTRY));
        assert!(update.staged.evidence.has_protocol_model_id());
    }

    #[test]
    fn caller_owned_detection_session_consumes_every_coalesced_veteran_frame() {
        let mut session = DeviceDetectionSession::new();
        let mut notification = Vec::from(synthetic_veteran_frame_with_model_id(60));
        notification.extend_from_slice(&synthetic_veteran_frame_with_model_id(43));

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: &notification,
        });

        assert_eq!(
            update.protocol,
            crate::ProtocolFamilyState::VeteranLeaperkimNosfet
        );
        assert_eq!(update.staged.model, Some(&NOSFET_AERO_REGISTRY_ENTRY));
        assert_eq!(update.staged.outcome, StagedIdentityOutcome::Matched);
    }

    #[test]
    fn caller_owned_detection_session_retains_known_model_from_earlier_coalesced_frame() {
        let mut session = DeviceDetectionSession::new();
        let mut notification = Vec::from(synthetic_veteran_frame_with_model_id(43));
        notification.extend_from_slice(&synthetic_veteran_frame_with_model_id(60));

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: &notification,
        });

        assert_eq!(
            update.protocol,
            crate::ProtocolFamilyState::VeteranLeaperkimNosfet
        );
        assert_eq!(update.staged.model, Some(&NOSFET_AERO_REGISTRY_ENTRY));
        assert_eq!(update.staged.outcome, StagedIdentityOutcome::Matched);
    }

    #[test]
    fn caller_owned_detection_session_rejects_coalesced_cross_family_frames() {
        let mut session = DeviceDetectionSession::new();
        let mut notification = Vec::from(synthetic_veteran_frame_with_model_id(43));
        notification.extend_from_slice(&BEGODE_LIVE_A_FRAME);

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: &notification,
        });

        assert_eq!(update.protocol, ProtocolFamilyState::Conflict);
        assert_eq!(update.staged.outcome, StagedIdentityOutcome::Conflict);
        assert_eq!(update.staged.model, None);
    }

    #[test]
    fn caller_owned_detection_session_reassembles_fragmented_live_aero_frame() {
        let mut session = DeviceDetectionSession::new();
        let frame = hex_literal::hex!(
            "dc5a5c5330f70000102d00029767001d00000dd0\
             023f00000226021ca8f607801ac1000080c80000\
             8080808080800500000000801e104c104f105010\
             4f105010501051104f10511050104f104f105010\
             50104e1eedece1"
        );

        for chunk in frame.chunks(20).take(4) {
            let partial = session.observe(DeviceDetectionEvent::Notification { bytes: chunk });
            assert_eq!(partial.protocol, crate::ProtocolFamilyState::Unknown);
        }
        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: &frame[80..],
        });

        assert_eq!(
            update.protocol,
            crate::ProtocolFamilyState::VeteranLeaperkimNosfet
        );
        assert_eq!(update.staged.model, Some(&NOSFET_AERO_REGISTRY_ENTRY));
        assert_eq!(update.staged.outcome, StagedIdentityOutcome::Matched);
    }

    #[test]
    fn caller_owned_detection_session_reports_conflict_when_protocol_family_changes() {
        let mut session = DeviceDetectionSession::new();
        let frame = synthetic_veteran_frame_with_model_id(43);
        let _ = session.observe(DeviceDetectionEvent::Notification { bytes: &frame });

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });

        assert_eq!(update.protocol, crate::ProtocolFamilyState::Conflict);
        assert_eq!(update.staged.confidence, IdentityConfidence::NoMatch);
        assert_eq!(update.staged.outcome, StagedIdentityOutcome::Conflict);
        assert_eq!(update.staged.model, None);
        assert!(!update.awaits_passive_evidence());
        assert_eq!(
            update.staged.protocol_model,
            ProtocolModelIdentityEvidence::Missing
        );
    }

    #[test]
    fn caller_owned_detection_session_waits_for_passive_protocol_evidence_when_unresolved() {
        let session = DeviceDetectionSession::new();

        assert!(session.resolution().awaits_passive_evidence());
    }

    #[test]
    fn caller_owned_detection_session_keeps_unknown_veteran_model_at_family_only() {
        let mut session = DeviceDetectionSession::new();
        let frame = synthetic_veteran_frame_with_model_id(60);

        let update = session.observe(DeviceDetectionEvent::Notification { bytes: &frame });

        assert_eq!(
            update.protocol,
            crate::ProtocolFamilyState::VeteranLeaperkimNosfet
        );
        assert_eq!(update.staged.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(update.staged.model, None);
        assert_eq!(
            update.staged.protocol_model,
            ProtocolModelIdentityEvidence::model_id(ProtocolFamily::VeteranLeaperkimNosfet, 60)
        );
    }

    #[test]
    fn caller_owned_detection_session_confirms_begode_family_without_falcon_model() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Advertisement {
            name: Some(b"GotWay_002441"),
        });

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });

        assert_eq!(update.protocol, crate::ProtocolFamilyState::BegodeGotway);
        assert_eq!(update.staged.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(update.staged.model, None);
        assert_eq!(
            update.advertised_name.as_ref().and_then(|name| name.get()),
            Some("GotWay_002441")
        );
    }

    #[test]
    fn caller_owned_detection_session_reassembles_fragmented_begode_family_frame() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Advertisement {
            name: Some(b"GotWay_002441"),
        });
        let partial = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME[..20],
        });

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME[20..],
        });

        assert_eq!(partial.protocol, crate::ProtocolFamilyState::Unknown);
        assert_eq!(update.protocol, crate::ProtocolFamilyState::BegodeGotway);
        assert_eq!(update.staged.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(update.staged.model, None);
    }

    #[test]
    fn caller_owned_detection_session_reassembles_fragmented_vesc_reply() {
        let mut session = DeviceDetectionSession::new();
        let frame = [
            2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
            0, 38, 208, 3,
        ];

        let first = session.observe(DeviceDetectionEvent::Notification { bytes: &frame[..9] });
        let resolved = session.observe(DeviceDetectionEvent::Notification { bytes: &frame[9..] });

        assert_eq!(first.protocol, ProtocolFamilyState::Unknown);
        assert_eq!(resolved.protocol, ProtocolFamilyState::Vesc);
    }

    #[test]
    fn vesc_handoff_is_one_shot_and_requires_the_original_service_and_checksum() {
        let mut detector = ProtocolDetectionSession::new();
        let mut state = cutout_core::CutoutSessionState::default();
        let channel = crate::VESC_NOTIFY_CHANNEL;
        let service = crate::NORDIC_UART_SERVICE_CHANNEL;
        let frame = [
            2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
            0, 38, 208, 3,
        ];
        let (prefix, tail) = frame.split_at(20);
        for bytes in [prefix, tail] {
            let _ = detector.observe(
                &mut state,
                DeviceDetectionEvent::NotificationOnChannel {
                    channel,
                    service: Some(service),
                    bytes,
                },
            );
        }
        let take = |decoder: &mut ProtocolDetectionSession, source: GattChannel, bytes: &[u8]| {
            decoder.take_vesc_notification(channel.as_bytes(), Some(source.as_bytes()), bytes)
        };
        assert!(take(&mut detector.clone(), BEGODE_SERVICE_CHANNEL, tail).is_none());
        let mut corrupt = tail.to_vec();
        corrupt[0] ^= 1;
        assert!(take(&mut detector.clone(), service, &corrupt).is_none());
        assert_eq!(
            take(&mut detector, service, tail).as_deref(),
            Some(frame.as_slice())
        );
        assert!(take(&mut detector, service, tail).is_none());
    }

    #[test]
    fn refloat_realtime_detection_requires_valid_identifying_payloads() {
        let detect = |bytes: &[u8]| {
            let mut session = DeviceDetectionSession::new();
            let mut protocol = ProtocolFamilyState::Unknown;
            for chunk in bytes.chunks(7) {
                protocol = session
                    .observe(DeviceDetectionEvent::NotificationOnChannel {
                        channel: crate::VESC_NOTIFY_CHANNEL,
                        service: Some(crate::NORDIC_UART_SERVICE_CHANNEL),
                        bytes: chunk,
                    })
                    .protocol;
            }
            protocol
        };
        let mut frame = arrayvec::ArrayVec::new();
        for payload in [
            &[101, 32, 0, 0][..],
            &[101, 33, 1, 0, 0, 0x10, 2, 0, 0, 0, 0],
        ] {
            crate::refloat_codec::encode_custom_app_frame(payload, &mut frame).unwrap();
            assert_eq!(detect(&frame), ProtocolFamilyState::Unknown);
        }
        // Current Refloat field names, followed by a zero-length runtime list.
        let ids = b"\x65\x20\x03\x05speed\x0cbatt_voltage\x05pitch\x00";
        crate::refloat_codec::encode_custom_app_frame(ids, &mut frame).unwrap();
        assert_eq!(detect(&frame), ProtocolFamilyState::Vesc);

        // Command 33, float32, state flags and voltage, no mask2 fields.
        let masked = hex_literal::hex!("652101 00001002 00000000 00002710 02000000 4279999a");
        crate::refloat_codec::encode_custom_app_frame(&masked, &mut frame).unwrap();
        assert_eq!(detect(&frame), ProtocolFamilyState::Vesc);
        frame[9] ^= 1;
        assert_eq!(detect(&frame), ProtocolFamilyState::Unknown);
    }

    #[test]
    fn fragmented_refloat_info_identifies_vesc_and_hands_off_complete_frame() {
        let mut payload = [0_u8; 60];
        payload[..4].copy_from_slice(&[101, 0, 2, 0]);
        payload[4..11].copy_from_slice(b"Refloat");
        payload[24..27].copy_from_slice(&[1, 3, 0]);
        let mut info = arrayvec::ArrayVec::<u8, { crate::VESC_MAX_FRAME_LEN }>::new();
        crate::refloat_codec::encode_custom_app_frame(&payload, &mut info)
            .expect("encode Refloat INFO v2");
        let chunks: Vec<&[u8]> = info.as_slice().chunks(20).collect();
        assert!(chunks.len() >= 2);

        let mut detector = ProtocolDetectionSession::new();
        let mut state = cutout_core::CutoutSessionState::default();
        let channel = crate::VESC_NOTIFY_CHANNEL;
        let service = crate::NORDIC_UART_SERVICE_CHANNEL;
        for (idx, chunk) in chunks.iter().enumerate() {
            let resolved = detector.observe(
                &mut state,
                DeviceDetectionEvent::NotificationOnChannel {
                    channel,
                    service: Some(service),
                    bytes: chunk,
                },
            );
            if idx + 1 < chunks.len() {
                assert_eq!(resolved.protocol, ProtocolFamilyState::Unknown);
            } else {
                assert_eq!(resolved.protocol, ProtocolFamilyState::Vesc);
            }
        }
        let last = chunks.last().copied().expect("non-empty chunks");
        assert_eq!(
            detector
                .take_vesc_notification(channel.as_bytes(), Some(service.as_bytes()), last)
                .as_deref(),
            Some(info.as_slice())
        );
    }

    #[test]
    fn caller_owned_detection_session_uses_begode_name_response_after_probe() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon",
        });

        assert_eq!(update.protocol, crate::ProtocolFamilyState::BegodeGotway);
        assert_eq!(update.staged.confidence, IdentityConfidence::Model);
        assert_eq!(update.staged.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
        assert!(update.staged.evidence.has_banner_model_match());
        assert_eq!(
            update.model_banner.as_ref().and_then(|banner| banner.get()),
            Some("Falcon")
        );
    }

    #[test]
    fn caller_owned_detection_session_preserves_begode_firmware_banner_after_probe() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeFirmware,
        });

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"GW FALCON 1.0",
        });

        assert_eq!(update.protocol, crate::ProtocolFamilyState::BegodeGotway);
        assert_eq!(update.staged.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(update.staged.model, None);
        assert_eq!(
            update
                .firmware_banner
                .as_ref()
                .and_then(|banner| banner.get()),
            Some("GW FALCON 1.0")
        );
        assert_eq!(
            update
                .firmware_banner
                .as_ref()
                .map(super::FirmwareBanner::as_bytes),
            Some(&b"GW FALCON 1.0"[..])
        );
    }

    #[test]
    fn caller_owned_detection_session_preserves_begode_imu_banner_after_probe() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeImu,
        });

        let update = session.observe(DeviceDetectionEvent::Notification { bytes: b"MPU6500" });

        assert_eq!(update.protocol, crate::ProtocolFamilyState::BegodeGotway);
        assert_eq!(update.staged.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(update.staged.model, None);
        assert_eq!(
            update.imu_banner.as_ref().and_then(|banner| banner.get()),
            Some("MPU6500")
        );
        assert_eq!(
            update.imu_banner.as_ref().map(super::ImuBanner::as_bytes),
            Some(&b"MPU6500"[..])
        );
    }

    #[test]
    fn caller_owned_detection_session_labels_malformed_name_after_queued_probe_writes() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeFirmware,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeImu,
        });

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon\0",
        });

        assert_eq!(
            update.malformed_probe_response,
            Some(PendingProbe::BegodeName)
        );
        assert_eq!(
            update.model_banner.as_ref().map(ModelBanner::as_bytes),
            Some(&b"Falcon\0"[..])
        );
    }

    #[test]
    fn queued_probe_responses_are_correlated_independently() {
        let mut root = cutout_core::CutoutSessionState::default();
        let mut detector = ProtocolDetectionSession::new();
        let _ = detector.observe_probe_write_at(
            &mut root,
            PendingProbe::BegodeName,
            MonotonicTimestamp::new(1_000),
        );
        let _ = detector.observe_probe_write_at(
            &mut root,
            PendingProbe::BegodeFirmware,
            MonotonicTimestamp::new(1_001),
        );
        let _ = detector.observe_probe_write_at(
            &mut root,
            PendingProbe::BegodeImu,
            MonotonicTimestamp::new(1_002),
        );
        let _ = detector.observe(
            &mut root,
            DeviceDetectionEvent::Notification {
                bytes: b"NAME=Falcon",
            },
        );

        let expired = detector.expire_pending_probes(&mut root, MonotonicTimestamp::new(3_003));

        assert_eq!(
            expired.as_slice(),
            &[PendingProbe::BegodeFirmware, PendingProbe::BegodeImu]
        );
        assert_eq!(
            detector.resolution(&root).missing_probe_response,
            Some(PendingProbe::BegodeImu)
        );
    }

    #[test]
    fn caller_owned_detection_session_keeps_begode_probe_across_unrelated_notification() {
        let mut session = DeviceDetectionSession::new();

        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        let unrelated = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });

        assert_eq!(unrelated.model_banner, None);

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon",
        });

        assert_eq!(update.staged.confidence, IdentityConfidence::Model);
        assert_eq!(update.staged.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
        assert_eq!(
            update.model_banner.as_ref().and_then(|banner| banner.get()),
            Some("Falcon")
        );
    }

    #[test]
    fn caller_owned_detection_session_keeps_model_after_advertisement_refresh() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon",
        });

        let update = session.observe(DeviceDetectionEvent::Advertisement {
            name: Some(b"GotWay_002441"),
        });

        assert_eq!(update.staged.confidence, IdentityConfidence::Model);
        assert_eq!(update.staged.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
        assert_eq!(
            update.model_banner.as_ref().and_then(|banner| banner.get()),
            Some("Falcon")
        );
    }

    #[test]
    fn caller_owned_detection_session_keeps_model_after_gatt_refresh() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon",
        });

        let update = session.observe(DeviceDetectionEvent::Gatt {
            gatt: BEGODE_FALCON_REGISTRY_ENTRY.gatt,
        });

        assert_eq!(update.staged.confidence, IdentityConfidence::Model);
        assert_eq!(update.staged.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
        assert_eq!(
            update.model_banner.as_ref().and_then(|banner| banner.get()),
            Some("Falcon")
        );
    }

    #[test]
    fn caller_owned_detection_session_keeps_model_after_unrelated_notification() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon",
        });

        let update = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });

        assert_eq!(update.staged.confidence, IdentityConfidence::Model);
        assert_eq!(update.staged.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
        assert_eq!(
            update.model_banner.as_ref().and_then(|banner| banner.get()),
            Some("Falcon")
        );
    }

    #[test]
    fn caller_owned_detection_session_ignores_malformed_probe_after_model_resolution() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });
        let _ = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon",
        });
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });

        let malformed = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon\x00",
        });
        let unrelated = session.observe(DeviceDetectionEvent::Notification {
            bytes: &BEGODE_LIVE_A_FRAME,
        });

        assert_eq!(
            malformed
                .model_banner
                .as_ref()
                .and_then(|banner| banner.get()),
            Some("Falcon")
        );
        assert_eq!(malformed.staged.confidence, IdentityConfidence::Model);
        assert_eq!(malformed.staged.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
        assert_eq!(
            unrelated
                .model_banner
                .as_ref()
                .and_then(|banner| banner.get()),
            Some("Falcon")
        );
        assert_eq!(unrelated.staged.confidence, IdentityConfidence::Model);
        assert_eq!(unrelated.staged.model, Some(&BEGODE_FALCON_REGISTRY_ENTRY));
    }

    #[test]
    fn caller_owned_detection_session_preserves_raw_malformed_probe_response() {
        let mut session = DeviceDetectionSession::new();
        let _ = session.observe(DeviceDetectionEvent::ProbeWrite {
            probe: PendingProbe::BegodeName,
        });

        let malformed = session.observe(DeviceDetectionEvent::Notification {
            bytes: b"NAME=Falcon\x00",
        });

        assert_eq!(
            malformed.model_banner.as_ref().map(ModelBanner::as_bytes),
            Some(&b"Falcon\x00"[..])
        );

        let refreshed = session.observe(DeviceDetectionEvent::Gatt {
            gatt: BEGODE_FALCON_REGISTRY_ENTRY.gatt,
        });

        assert_ne!(refreshed.staged.confidence, IdentityConfidence::Model);
        assert_eq!(refreshed.staged.model, None);
    }

    #[test]
    fn unknown_veteran_protocol_model_id_is_not_ambiguous_across_registered_models() {
        static OTHER_VETERAN: ModelRegistryEntry = ModelRegistryEntry {
            manufacturer: cutout_core::ManufacturerKey::new("Other"),
            model: cutout_core::ModelKey::new("Veteran Other"),
            protocol_family: ProtocolFamily::VeteranLeaperkimNosfet,
            advertised_name_hints: &["Other"],
            wire_model_id: Some(cutout_core::VerifiedValue {
                value: 44,
                verification: VerificationStatus::HardwareVerified,
            }),
            battery: None,
            bms: None,
            gatt: &NO_GATT,
            capabilities: Capabilities::from_supported_commands([]),
            verification: VerificationStatus::Inferred,
        };

        let resolution = identify_model(
            &StagedIdentityInput {
                advertised_name: Some("Aero"),
                gatt: NO_GATT,
                stream_family: ProtocolFamilyClassification::Pending,
                banner_model: IdentityBannerEvidence::Missing,
                protocol_model: ProtocolModelIdentityEvidence::model_id(
                    ProtocolFamily::VeteranLeaperkimNosfet,
                    99,
                ),
            },
            &[&NOSFET_AERO_REGISTRY_ENTRY, &OTHER_VETERAN],
        );

        assert_eq!(resolution.confidence, IdentityConfidence::FamilyOnly);
        assert_eq!(resolution.outcome, StagedIdentityOutcome::FamilyOnly);
        assert_eq!(resolution.model, None);
        assert!(resolution.evidence.has_protocol_model_id());
    }
}
