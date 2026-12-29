//! Native per-socket network selection for a Rust-owned RTSP preview.

/// Maximum camera command response body, in bytes.
pub const CAMERA_COMMAND_BODY_LIMIT_BYTES: u64 = 512 * 1_024;

/// Camera command responses use the shared body limit.
#[must_use]
#[uniffi::export]
pub fn camera_command_body_limit_bytes() -> u64 {
    CAMERA_COMMAND_BODY_LIMIT_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_policy_camera_command_body_limit_is_512_kib() {
        assert_eq!(camera_command_body_limit_bytes(), 512 * 1_024);
    }
}
