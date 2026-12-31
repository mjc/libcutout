use cutout_core::{
    CameraMediaProvenance, CameraProvenanceState, CameraSessionState, CaptureFinishToken,
    CaptureGeneration, CaptureOrigin, CaptureSessionLifecycle, CaptureTransportOwnership,
    CaptureTransportRelease, ConnectionAttemptLifecycle, RideSessionLifecycle,
};

/// `CutOut` application state that shares the device session's synchronization boundary.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct AppSessionState {
    pub(super) capture: CaptureSessionLifecycle,
    pub(super) ride_session: RideSessionLifecycle,
    pub(super) camera: CameraSessionState,
    pub(super) camera_provenance: CameraProvenanceState,
}

impl AppSessionState {
    /// Admits a capture against the current connection attempt.
    pub(super) fn begin_capture(
        &mut self,
        origin: CaptureOrigin,
        ownership: CaptureTransportOwnership,
        connection_attempt: Option<cutout_core::ConnectionAttemptToken>,
        connection: &ConnectionAttemptLifecycle,
    ) -> Option<CaptureGeneration> {
        if connection_attempt
            .as_ref()
            .is_some_and(|token| !connection.is_current(token))
        {
            return None;
        }
        let admitted_token = match ownership {
            CaptureTransportOwnership::Borrowed => None,
            CaptureTransportOwnership::CaptureOwned => {
                if connection.intent != cutout_core::DeviceConnectionIntent::RecordOnly {
                    return None;
                }
                let token = connection_attempt?;
                Some(token)
            }
        };
        self.capture
            .begin_with_transport(origin, ownership, admitted_token)
    }

    /// Completes a flush using the live connection's current ownership token.
    pub(super) fn finish_capture_flush(
        &mut self,
        token: CaptureFinishToken,
        succeeded: bool,
        connection: &ConnectionAttemptLifecycle,
    ) -> CaptureTransportRelease {
        self.capture.finish_flush_with_transport(
            token,
            succeeded,
            connection.snapshot().token.as_ref(),
        )
    }

    /// Records a camera-media association only while its capture generation accepts results.
    pub(super) fn record_camera_media_provenance(
        &mut self,
        generation: CaptureGeneration,
        record: CameraMediaProvenance,
    ) -> bool {
        if !self.capture.admits_result(generation) {
            return false;
        }
        self.camera_provenance.record_media(record);
        true
    }
}
