use arrayvec::ArrayVec;
use cutout_core::{
    BatteryCellVoltages, BatteryInfo, BatteryPageKind, BatteryPageMetadata, BatteryPagePayload,
    BatteryReadback, BmsCellIndex, BmsObservationIndex, BmsPackIndex, Information,
    ProtocolSelector, Quantity, ReportedBatteryCurrent, Temperature, Unit, VerificationStatus,
    Voltage,
};
use thiserror::Error;

use crate::{
    VeteranFrame,
    parser::{ParserCursor, ParserOffset, ParserRange, ParserSpan},
};

/// Cell-voltage count observed for typed Veteran/NOSFET BMS pages.
pub const VETERAN_BMS_CELL_VALUES_PER_PAGE: u8 = 15;

const fn veteran_observation_page_identity(
    selector: ProtocolSelector,
) -> Option<(BmsObservationIndex, BmsPackIndex, BmsCellIndex)> {
    let (pack_index, pack_page_ordinal) = match selector.get() {
        1 => (0_u8, 0_u16),
        2 => (0, 1),
        5 => (1, 0),
        6 => (1, 1),
        _ => return None,
    };
    let pack_first = pack_page_ordinal * VETERAN_BMS_CELL_VALUES_PER_PAGE as u16;
    let first = pack_index as u16 * 2 * VETERAN_BMS_CELL_VALUES_PER_PAGE as u16 + pack_first;
    Some((
        BmsObservationIndex::new(first),
        BmsPackIndex::new(pack_index),
        BmsCellIndex::new(pack_first),
    ))
}

/// Temperature sensor count documented for Veteran/NOSFET BMS temperature pages.
pub const VETERAN_BMS_TEMPERATURE_VALUES_PER_PAGE: usize = 6;

/// Absolute offset of the first cell voltage value in complete Veteran BMS frames.
pub const VETERAN_BMS_CELL_VALUES_OFFSET: usize = 53;

/// Absolute offset of the first temperature value in complete Veteran BMS frames.
pub const VETERAN_BMS_TEMPERATURE_VALUES_OFFSET: usize = 47;

/// Absolute offset of the first pack-current value in complete Veteran BMS frames.
pub const VETERAN_BMS_PACK_CURRENT_VALUES_OFFSET: usize = 69;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FrameOffsetByte;

impl Unit for FrameOffsetByte {
    type Dimension = Information;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct BodyOffsetByte;

impl Unit for BodyOffsetByte {
    type Dimension = Information;
}

type FrameOffset = Quantity<Information, FrameOffsetByte, usize>;
type BodyOffset = Quantity<Information, BodyOffsetByte, usize>;

const fn body_offset_from_frame_offset(offset: FrameOffset) -> BodyOffset {
    BodyOffset::from_bytes(offset.as_bytes() - VeteranBmsPageEvidence::BODY_OFFSET)
}

const fn body_offset_end_after(offset: BodyOffset, len: usize) -> usize {
    offset.as_bytes() + len
}

const CELL_VALUES_OFFSET: FrameOffset = FrameOffset::from_bytes(VETERAN_BMS_CELL_VALUES_OFFSET);
const TEMPERATURE_VALUES_OFFSET: FrameOffset =
    FrameOffset::from_bytes(VETERAN_BMS_TEMPERATURE_VALUES_OFFSET);
const PACK_CURRENT_VALUES_OFFSET: FrameOffset =
    FrameOffset::from_bytes(VETERAN_BMS_PACK_CURRENT_VALUES_OFFSET);

/// Classifies a Veteran/NOSFET BMS page selector from hardware-backed Aero captures.
#[must_use]
pub const fn classify_veteran_bms_selector(selector: ProtocolSelector) -> BatteryPageKind {
    match selector.get() {
        0 | 4 => BatteryPageKind::Metadata,
        1 | 2 | 5 | 6 => BatteryPageKind::CellVoltage,
        3 | 7 => BatteryPageKind::Temperature,
        _ => BatteryPageKind::Raw,
    }
}

/// Borrowed BMS page evidence extracted from a complete Veteran/NOSFET frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VeteranBmsPageEvidence<'frame> {
    /// BMS page selector observed in the frame.
    pub selector: ProtocolSelector,

    /// Current conservative page classification.
    pub kind: BatteryPageKind,

    /// Raw page body after the selector and before the frame CRC trailer.
    pub body: &'frame [u8],
}

impl<'frame> VeteranBmsPageEvidence<'frame> {
    /// Offset of the BMS page selector in complete Veteran smart-BMS frames.
    pub const SELECTOR_OFFSET: usize = 46;

    /// Number of CRC trailer bytes excluded from page evidence bodies.
    pub const CRC_TRAILER_LEN: usize = 4;

    /// Extracts conservative BMS page evidence from a complete frame.
    #[must_use]
    pub fn from_frame(frame: &'frame VeteranFrame) -> Option<Self> {
        let cursor = ParserCursor::new(frame.as_slice());
        let selector =
            ProtocolSelector::new(cursor.byte(ParserOffset::from_bytes(Self::SELECTOR_OFFSET))?);
        let body_start = Self::SELECTOR_OFFSET + 1;
        let body_len = frame
            .as_slice()
            .len()
            .checked_sub(Self::CRC_TRAILER_LEN)?
            .checked_sub(body_start)?;
        let body = cursor.range(ParserRange::new(
            ParserOffset::from_bytes(body_start),
            ParserSpan::from_bytes(body_len),
        ))?;

        Some(Self {
            selector,
            kind: classify_veteran_bms_selector(selector),
            body,
        })
    }

    /// Absolute frame offset corresponding to the first byte in [`Self::body`].
    pub const BODY_OFFSET: usize = Self::SELECTOR_OFFSET + 1;
}

/// Typed Veteran/NOSFET BMS cell-voltage values parsed from a cell page body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VeteranBmsCellPage {
    /// BMS page selector.
    pub selector: ProtocolSelector,

    /// Cell voltage values.
    pub cell_voltage: ArrayVec<Voltage, { VETERAN_BMS_CELL_VALUES_PER_PAGE as usize }>,
}

impl VeteranBmsCellPage {
    /// Decodes the documented 15 cell-voltage values from a BMS cell page body.
    ///
    /// # Errors
    ///
    /// Returns [`VeteranBmsPageError::InvalidCellCount`] when `selector` is not
    /// a cell page or [`VeteranBmsPageError::PageBodyTooShort`] when the body
    /// cannot contain the documented absolute cell offset and 15 values.
    pub fn from_body(selector: ProtocolSelector, body: &[u8]) -> Result<Self, VeteranBmsPageError> {
        if !(match classify_veteran_bms_selector(selector) {
            BatteryPageKind::CellVoltage => true,
            _ => false,
        }) {
            return Err(VeteranBmsPageError::InvalidCellCount {
                selector: selector.get(),
                observed: 0,
                expected: VETERAN_BMS_CELL_VALUES_PER_PAGE,
            });
        }

        let offset = body_offset_from_frame_offset(CELL_VALUES_OFFSET);
        let end = body_offset_end_after(offset, usize::from(VETERAN_BMS_CELL_VALUES_PER_PAGE) * 2);
        let values =
            body.get(offset.as_bytes()..end)
                .ok_or(VeteranBmsPageError::PageBodyTooShort {
                    selector: selector.get(),
                    expected: end,
                    observed: body.len(),
                })?;
        let mut cell_voltage = ArrayVec::new();
        let cursor = ParserCursor::new(values);
        for offset in (0..values.len()).step_by(2) {
            if let Some(value) = cursor.be_u16(ParserOffset::from_bytes(offset)) {
                cell_voltage.push(Voltage::from_millivolts(i32::from(value)));
            }
        }

        Ok(Self {
            selector,
            cell_voltage,
        })
    }
}

/// Typed Veteran/NOSFET BMS temperature values parsed from a temperature page body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VeteranBmsTemperaturePage {
    /// BMS page selector.
    pub selector: ProtocolSelector,

    /// Temperature values in millicelsius.
    pub temperatures: ArrayVec<Temperature, VETERAN_BMS_TEMPERATURE_VALUES_PER_PAGE>,
}

impl VeteranBmsTemperaturePage {
    /// Decodes the documented six BMS temperatures from selectors 3 and 7.
    ///
    /// # Errors
    ///
    /// Returns [`VeteranBmsPageError::InvalidTemperaturePage`] for selectors
    /// other than 3/7, or [`VeteranBmsPageError::PageBodyTooShort`] when the
    /// body cannot contain the documented values.
    pub fn from_body(selector: ProtocolSelector, body: &[u8]) -> Result<Self, VeteranBmsPageError> {
        if selector.get() != 3 && selector.get() != 7 {
            return Err(VeteranBmsPageError::InvalidTemperaturePage {
                selector: selector.get(),
            });
        }

        let offset = body_offset_from_frame_offset(TEMPERATURE_VALUES_OFFSET);
        let end = body_offset_end_after(offset, VETERAN_BMS_TEMPERATURE_VALUES_PER_PAGE * 2);
        let values =
            body.get(offset.as_bytes()..end)
                .ok_or(VeteranBmsPageError::PageBodyTooShort {
                    selector: selector.get(),
                    expected: end,
                    observed: body.len(),
                })?;
        let mut temperatures = ArrayVec::new();
        let cursor = ParserCursor::new(values);
        for offset in (0..values.len()).step_by(2) {
            if let Some(value) = cursor.be_i16(ParserOffset::from_bytes(offset)) {
                temperatures.push(Temperature::from_centi_celsius(i32::from(value)));
            }
        }

        Ok(Self {
            selector,
            temperatures,
        })
    }
}

/// Veteran/NOSFET BMS metadata values parsed from a metadata page body.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VeteranBmsMetadataPage {
    /// BMS page selector.
    pub selector: ProtocolSelector,

    /// Page-specific paired BMS pack-current values.
    pub currents: [ReportedBatteryCurrent; 2],
}

impl VeteranBmsMetadataPage {
    /// Decodes the documented page 0/4 pack-current fields.
    ///
    /// # Errors
    ///
    /// Returns [`VeteranBmsPageError::InvalidMetadataPage`] for selectors other
    /// than 0/4, or [`VeteranBmsPageError::PageBodyTooShort`] when the body
    /// cannot contain both current values.
    pub fn from_body(selector: ProtocolSelector, body: &[u8]) -> Result<Self, VeteranBmsPageError> {
        if !(match selector.get() {
            0 | 4 => true,
            _ => false,
        }) {
            return Err(VeteranBmsPageError::InvalidMetadataPage {
                selector: selector.get(),
            });
        }

        let offset = body_offset_from_frame_offset(PACK_CURRENT_VALUES_OFFSET);
        let end = body_offset_end_after(offset, 4);
        let values =
            body.get(offset.as_bytes()..end)
                .ok_or(VeteranBmsPageError::PageBodyTooShort {
                    selector: selector.get(),
                    expected: end,
                    observed: body.len(),
                })?;

        let cursor = ParserCursor::new(values);

        Ok(Self {
            selector,
            currents: [
                ReportedBatteryCurrent::from_centiamps(i32::from(
                    cursor.be_i16(ParserOffset::from_bytes(0)).unwrap_or(0),
                )),
                ReportedBatteryCurrent::from_centiamps(i32::from(
                    cursor.be_i16(ParserOffset::from_bytes(2)).unwrap_or(0),
                )),
            ],
        })
    }
}

#[cfg(test)]
const fn body_offset(absolute_offset: usize) -> usize {
    body_offset_from_frame_offset(FrameOffset::from_bytes(absolute_offset)).as_bytes()
}

/// Error returned when a typed Veteran/NOSFET BMS page violates invariants.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum VeteranBmsPageError {
    /// A cell-voltage page had an unexpected number of cell values.
    #[error("selector {selector} carried {observed} cell values, expected {expected}")]
    InvalidCellCount {
        /// BMS page selector.
        selector: u8,

        /// Observed cell value count.
        observed: u8,

        /// Expected cell value count.
        expected: u8,
    },

    /// The BMS page body was shorter than the documented value offsets.
    #[error("selector {selector} body had {observed} bytes, expected at least {expected}")]
    PageBodyTooShort {
        /// BMS page selector.
        selector: u8,

        /// Required body length.
        expected: usize,

        /// Observed body length.
        observed: usize,
    },

    /// A non-temperature selector was decoded as a temperature page.
    #[error("selector {selector} is not a BMS temperature page")]
    InvalidTemperaturePage {
        /// BMS page selector.
        selector: u8,
    },

    /// A non-metadata selector was decoded as a metadata page.
    #[error("selector {selector} is not a BMS metadata page")]
    InvalidMetadataPage {
        /// BMS page selector.
        selector: u8,
    },
}

/// Decodes a pre-parsed Veteran/NOSFET BMS page into a generic battery readback.
///
/// The caller supplies the already-parsed cell value count because byte-level
/// Veteran frame decoding is a separate parser concern.
///
/// # Errors
///
/// Returns [`VeteranBmsPageError::InvalidCellCount`] when a selector classified
/// as a typed cell-voltage page does not carry the observed fixed count.
pub fn decode_veteran_bms_page(
    selector: ProtocolSelector,
    cell_voltages: BatteryCellVoltages,
    battery: BatteryInfo,
    verification: VerificationStatus,
) -> Result<BatteryReadback, VeteranBmsPageError> {
    let kind = classify_veteran_bms_selector(selector);
    if match kind {
        BatteryPageKind::CellVoltage => true,
        _ => false,
    } {
        let observed = u8::try_from(cell_voltages.len()).unwrap_or(u8::MAX);
        if observed != VETERAN_BMS_CELL_VALUES_PER_PAGE {
            return Err(VeteranBmsPageError::InvalidCellCount {
                selector: selector.get(),
                observed,
                expected: VETERAN_BMS_CELL_VALUES_PER_PAGE,
            });
        }
        let Some((first_observation_index, pack_index, pack_first_index)) =
            veteran_observation_page_identity(selector)
        else {
            return Ok(BatteryReadback::available(BatteryPagePayload::from_page(
                BatteryPageMetadata::new(selector, kind, verification),
                battery,
            )));
        };
        return Ok(BatteryReadback::available(BatteryPagePayload::cell_voltage(
            BatteryPageMetadata::cell_voltage(selector, verification),
            battery,
            cell_voltages,
        ))
        .with_first_observation_index(first_observation_index)
        .with_observation_pack(pack_index, pack_first_index));
    }

    Ok(BatteryReadback::available(BatteryPagePayload::from_page(
        BatteryPageMetadata::new(selector, kind, verification),
        battery,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{VeteranFrameParseResult, VeteranFrameReassembler};
    use proptest::prelude::*;

    const PAGE_8_BODY: [u8; 24] =
        hex_literal::hex!("0000803200364f371e00000100808028062e796480008080");

    const fn sel(value: u8) -> ProtocolSelector {
        ProtocolSelector::new(value)
    }

    fn cell_voltages(count: u8) -> BatteryCellVoltages {
        (0..count)
            .map(|index| Voltage::from_millivolts(3_600 + i32::from(index)))
            .collect()
    }

    fn fixture_bytes(input: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for token in input
            .lines()
            .filter_map(hex_line)
            .flat_map(str::split_whitespace)
        {
            for chunk in token.as_bytes().as_chunks::<2>().0 {
                let high = hex_nibble(chunk[0]).expect("fixture hex high nibble is valid");
                let low = hex_nibble(chunk[1]).expect("fixture hex low nibble is valid");
                bytes.push((high << 4) | low);
            }
        }
        bytes
    }

    fn hex_line(line: &str) -> Option<&str> {
        line.split_once('#')
            .map_or(Some(line), |(hex, _)| Some(hex))
    }

    const fn hex_nibble(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }

    fn reassemble_fixture(input: &str) -> Vec<VeteranFrame> {
        let mut reassembler = VeteranFrameReassembler::default();
        fixture_bytes(input)
            .into_iter()
            .filter_map(|byte| {
                match reassembler
                    .feed_byte_result(byte)
                    .expect("fixture CRC is valid")
                {
                    VeteranFrameParseResult::Complete(frame) => Some(frame),
                    VeteranFrameParseResult::Seeking | VeteranFrameParseResult::Buffered => None,
                }
            })
            .collect()
    }

    fn live_aero_selector_3_frame() -> VeteranFrame {
        VeteranFrame::try_from_slice(&hex_literal::hex!(
            "dc5a5c5f2a09000000170000ab6c001700000bea\
             045c00000226021ca8f607801b1f000080c80000\
             808080808080030689065706a20686067c06f700\
             00000000000000000000000e0e0e0200000000a5\
             11000053f401c50000000000bffffaf33f9782"
        ))
        .expect("fixture frame is valid")
    }

    fn live_aero_selector_8_frame() -> VeteranFrame {
        VeteranFrame::try_from_slice(&hex_literal::hex!(
            "dc5a5c4729f2000000170000ab6c001700000be9\
             045a00000226021ca8f607801b25000080c80000\
             808080808080080000803200364f371e00000100\
             808028062e7964800080801540e23a"
        ))
        .expect("fixture frame is valid")
    }

    #[test]
    fn hardware_observed_selectors_classify_known_cell_pages() {
        for selector in [1, 2, 5, 6] {
            assert_eq!(
                classify_veteran_bms_selector(sel(selector)),
                BatteryPageKind::CellVoltage
            );
        }
    }

    #[test]
    fn hardware_observed_selectors_keep_metadata_and_unknown_pages_raw() {
        assert_eq!(
            classify_veteran_bms_selector(sel(0)),
            BatteryPageKind::Metadata
        );
        assert_eq!(
            classify_veteran_bms_selector(sel(4)),
            BatteryPageKind::Metadata
        );
        assert_eq!(classify_veteran_bms_selector(sel(8)), BatteryPageKind::Raw);
        assert_eq!(classify_veteran_bms_selector(sel(9)), BatteryPageKind::Raw);
    }

    #[test]
    fn hardware_verified_temperature_selectors_are_typed() {
        assert_eq!(
            classify_veteran_bms_selector(sel(3)),
            BatteryPageKind::Temperature
        );
        assert_eq!(
            classify_veteran_bms_selector(sel(7)),
            BatteryPageKind::Temperature
        );
    }

    #[test]
    fn page_evidence_extracts_selector_and_crc_free_body() {
        let frame = live_aero_selector_3_frame();
        let evidence = VeteranBmsPageEvidence::from_frame(&frame)
            .expect("selector 3 fixture has BMS evidence");

        assert_eq!(evidence.selector, sel(3));
        assert_eq!(evidence.kind, BatteryPageKind::Temperature);
        assert_eq!(evidence.body.len(), 48);
        assert_eq!(
            &evidence.body[..12],
            &hex_literal::hex!("0689065706a20686067c06f7")
        );
    }

    #[test]
    fn page_evidence_keeps_reserved_page_8_raw() {
        let frame = live_aero_selector_8_frame();
        let evidence = VeteranBmsPageEvidence::from_frame(&frame)
            .expect("selector 8 fixture has BMS evidence");

        assert_eq!(evidence.selector, sel(8));
        assert_eq!(evidence.kind, BatteryPageKind::Raw);
        assert_eq!(evidence.body, PAGE_8_BODY);
    }

    #[test]
    fn moved_no_balancing_capture_keeps_page_8_body_stable() {
        let frames = reassemble_fixture(include_str!(
            "../fixtures/nosfet-aero/nf2557-2026-06-22-moved-no-balancing-page8.hex"
        ));
        let page_8: Vec<_> = frames
            .iter()
            .map(VeteranBmsPageEvidence::from_frame)
            .map(|evidence| evidence.expect("fixture contains only BMS page frames"))
            .collect();

        assert_eq!(page_8.len(), 14);
        assert!(page_8.iter().all(|evidence| evidence.selector == sel(8)));
        assert!(
            page_8
                .iter()
                .all(|evidence| evidence.kind == BatteryPageKind::Raw)
        );
        assert!(page_8.iter().all(|evidence| evidence.body == PAGE_8_BODY));
    }

    #[test]
    fn page_evidence_rejects_short_non_bms_frames() {
        let frame = VeteranFrame::try_from_slice(&hex_literal::hex!("dc5a5c020102"))
            .expect("short fixture frame is structurally valid");

        assert_eq!(VeteranBmsPageEvidence::from_frame(&frame), None);
    }

    #[test]
    fn documented_cell_pages_start_at_absolute_offset_53() {
        let mut body = [0_u8; 36];
        for (index, slot) in body[body_offset(VETERAN_BMS_CELL_VALUES_OFFSET)..]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .take(usize::from(VETERAN_BMS_CELL_VALUES_PER_PAGE))
            .enumerate()
        {
            slot.copy_from_slice(&(3700 + u16::try_from(index).unwrap()).to_be_bytes());
        }

        let page = VeteranBmsCellPage::from_body(sel(1), &body).expect("documented body decodes");

        assert_eq!(page.selector, sel(1));
        assert_eq!(page.cell_voltage.len(), 15);
        assert_eq!(page.cell_voltage[0], Voltage::from_millivolts(3700));
        assert_eq!(page.cell_voltage[14], Voltage::from_millivolts(3714));
    }

    #[test]
    fn documented_cell_page_decoder_requires_enough_bytes_and_reads_full_body() {
        let fourteen_value_body = [0_u8; body_offset(VETERAN_BMS_CELL_VALUES_OFFSET) + 14 * 2];
        let full_page_body = [0_u8; body_offset(VETERAN_BMS_CELL_VALUES_OFFSET) + 16 * 2];

        assert_eq!(
            VeteranBmsCellPage::from_body(sel(2), &fourteen_value_body),
            Err(VeteranBmsPageError::PageBodyTooShort {
                selector: 2,
                expected: body_offset(VETERAN_BMS_CELL_VALUES_OFFSET)
                    + usize::from(VETERAN_BMS_CELL_VALUES_PER_PAGE) * 2,
                observed: fourteen_value_body.len(),
            })
        );
        assert_eq!(
            VeteranBmsCellPage::from_body(sel(2), &full_page_body)
                .expect("full page body contains the documented cell values")
                .cell_voltage
                .len(),
            15
        );
    }

    #[test]
    fn documented_temperature_pages_start_at_absolute_offset_47() {
        let body = hex_literal::hex!("0689065706a20686067c06f7");

        let page = VeteranBmsTemperaturePage::from_body(sel(3), &body)
            .expect("documented temperature body decodes");

        assert_eq!(page.selector, sel(3));
        assert_eq!(
            page.temperatures.as_slice(),
            &[
                Temperature::from_millicelsius(16_730),
                Temperature::from_millicelsius(16_230),
                Temperature::from_millicelsius(16_980),
                Temperature::from_millicelsius(16_700),
                Temperature::from_millicelsius(16_600),
                Temperature::from_millicelsius(17_830),
            ]
        );
    }

    #[test]
    fn documented_metadata_pages_decode_pack_currents_at_absolute_offsets_69_and_71() {
        let mut body = [0_u8; body_offset(VETERAN_BMS_PACK_CURRENT_VALUES_OFFSET) + 4];
        let offset = body_offset(VETERAN_BMS_PACK_CURRENT_VALUES_OFFSET);
        body[offset..offset + 2].copy_from_slice(&(-123_i16).to_be_bytes());
        body[offset + 2..offset + 4].copy_from_slice(&(45_i16).to_be_bytes());

        let page = VeteranBmsMetadataPage::from_body(sel(0), &body)
            .expect("documented metadata current body decodes");

        assert_eq!(page.selector, sel(0));
        assert_eq!(
            page.currents,
            [
                ReportedBatteryCurrent::from_milliamps(-1230),
                ReportedBatteryCurrent::from_milliamps(450),
            ]
        );
    }

    #[test]
    fn metadata_current_extrema_preserve_raw_and_positive_is_out_semantics() {
        let mut body = [0_u8; body_offset(VETERAN_BMS_PACK_CURRENT_VALUES_OFFSET) + 4];
        let offset = body_offset(VETERAN_BMS_PACK_CURRENT_VALUES_OFFSET);
        body[offset..offset + 2].copy_from_slice(&i16::MIN.to_be_bytes());
        body[offset + 2..offset + 4].copy_from_slice(&i16::MAX.to_be_bytes());

        let page = VeteranBmsMetadataPage::from_body(sel(0), &body)
            .expect("documented metadata current body decodes");

        assert_eq!(page.currents[0].as_milliamps(), i32::from(i16::MIN) * 10);
        assert_eq!(page.currents[1].as_milliamps(), i32::from(i16::MAX) * 10);
        assert_eq!(
            page.currents
                .map(|raw| raw.normalize(cutout_core::BatteryCurrentPolarity::PositiveIsOut)),
            [
                cutout_core::BatteryCurrent::current_in(327_680),
                cutout_core::BatteryCurrent::current_out(327_670),
            ]
        );
    }

    #[test]
    fn documented_aero_page_8_stays_reserved_without_typed_decoder() {
        assert_eq!(classify_veteran_bms_selector(sel(8)), BatteryPageKind::Raw);
        assert_eq!(
            VeteranBmsCellPage::from_body(sel(8), &PAGE_8_BODY),
            Err(VeteranBmsPageError::InvalidCellCount {
                selector: 8,
                observed: 0,
                expected: VETERAN_BMS_CELL_VALUES_PER_PAGE,
            })
        );
        assert_eq!(
            VeteranBmsTemperaturePage::from_body(sel(8), &PAGE_8_BODY),
            Err(VeteranBmsPageError::InvalidTemperaturePage { selector: 8 })
        );
        assert_eq!(
            VeteranBmsMetadataPage::from_body(sel(8), &PAGE_8_BODY),
            Err(VeteranBmsPageError::InvalidMetadataPage { selector: 8 })
        );
    }

    #[test]
    fn typed_cell_pages_require_fifteen_cell_values() {
        let decoded = decode_veteran_bms_page(
            sel(1),
            cell_voltages(VETERAN_BMS_CELL_VALUES_PER_PAGE),
            BatteryInfo::default(),
            VerificationStatus::HardwareVerified,
        )
        .expect("hardware-backed cell page count should decode");

        assert!(matches!(
            decoded.page(),
            Some(BatteryPagePayload::CellVoltage(_))
        ));
        assert_eq!(
            decoded.page().expect("available page").page().selector,
            sel(1)
        );
        assert_eq!(
            decoded.page().expect("available page").page().verification,
            VerificationStatus::HardwareVerified
        );
    }

    #[test]
    fn cell_page_decoding_preserves_distinct_observation_ranges() {
        let mut observed = std::collections::BTreeMap::new();
        for (selector, first_observation_index, pack_index, pack_first_index, millivolts) in [
            (5, 30, 1, 0, 3_850),
            (1, 0, 0, 0, 3_810),
            (6, 45, 1, 15, 3_860),
            (2, 15, 0, 15, 3_820),
            (2, 15, 0, 15, 3_825),
        ] {
            let decoded = decode_veteran_bms_page(
                sel(selector),
                (0..VETERAN_BMS_CELL_VALUES_PER_PAGE)
                    .map(|_| Voltage::from_millivolts(millivolts))
                    .collect(),
                BatteryInfo::default(),
                VerificationStatus::HardwareVerified,
            )
            .expect("documented Veteran cell page");
            let BatteryPagePayload::CellVoltage(page) = decoded.page().expect("available page")
            else {
                panic!("documented Veteran cell page is typed");
            };

            assert_eq!(
                decoded.first_observation_index(),
                Some(BmsObservationIndex::new(first_observation_index))
            );
            assert_eq!(
                decoded.observation_pack_index(),
                Some(BmsPackIndex::new(pack_index))
            );
            assert_eq!(
                decoded.first_pack_observation_index(),
                Some(BmsCellIndex::new(pack_first_index))
            );
            observed.extend(page.cell_voltages.iter().copied().enumerate().map(
                |(local_index, voltage)| {
                    (usize::from(first_observation_index) + local_index, voltage)
                },
            ));
        }

        assert_eq!(observed.len(), 60);
        for (indices, millivolts) in [
            (0..15, 3_810),
            (15..30, 3_825),
            (30..45, 3_850),
            (45..60, 3_860),
        ] {
            for index in indices {
                assert_eq!(observed[&index], Voltage::from_millivolts(millivolts));
            }
        }
    }

    #[test]
    fn typed_cell_pages_reject_wrong_cell_counts() {
        assert_eq!(
            decode_veteran_bms_page(
                sel(2),
                cell_voltages(VETERAN_BMS_CELL_VALUES_PER_PAGE - 1),
                BatteryInfo::default(),
                VerificationStatus::HardwareVerified,
            ),
            Err(VeteranBmsPageError::InvalidCellCount {
                selector: 2,
                observed: VETERAN_BMS_CELL_VALUES_PER_PAGE - 1,
                expected: VETERAN_BMS_CELL_VALUES_PER_PAGE,
            })
        );
    }

    #[test]
    fn raw_metadata_and_temperature_pages_do_not_claim_cell_voltage_typing() {
        let raw = decode_veteran_bms_page(
            sel(8),
            cell_voltages(0),
            BatteryInfo::default(),
            VerificationStatus::HardwareVerified,
        )
        .expect("raw pages should preserve evidence without typing");
        let metadata = decode_veteran_bms_page(
            sel(0),
            cell_voltages(0),
            BatteryInfo::default(),
            VerificationStatus::HardwareVerified,
        )
        .expect("metadata pages should preserve evidence without cell typing");
        let temperature = decode_veteran_bms_page(
            sel(3),
            cell_voltages(0),
            BatteryInfo::default(),
            VerificationStatus::HardwareVerified,
        )
        .expect("temperature pages should preserve evidence without cell typing");

        assert!(matches!(raw.page(), Some(BatteryPagePayload::Raw(_))));
        assert!(matches!(metadata.page(), Some(BatteryPagePayload::Raw(_))));
        assert!(matches!(
            temperature.page(),
            Some(BatteryPagePayload::Temperature(_))
        ));
        assert_eq!(
            raw.page().expect("available page").page().kind,
            BatteryPageKind::Raw
        );
        assert_eq!(
            metadata.page().expect("available page").page().kind,
            BatteryPageKind::Metadata
        );
        assert_eq!(
            temperature.page().expect("available page").page().kind,
            BatteryPageKind::Temperature
        );
    }

    proptest! {
        #[test]
        fn unknown_selectors_never_become_typed_cell_pages(selector in 9u8..) {
            let selector = sel(selector);
            prop_assert_eq!(classify_veteran_bms_selector(selector), BatteryPageKind::Raw);

            let decoded = decode_veteran_bms_page(
                selector,
                cell_voltages(VETERAN_BMS_CELL_VALUES_PER_PAGE),
                BatteryInfo::default(),
                VerificationStatus::HardwareVerified,
            )
            .expect("unknown selectors should stay raw instead of failing typed invariants");

            prop_assert_eq!(decoded.page().expect("available page").page().kind, BatteryPageKind::Raw);
            prop_assert!(matches!(decoded.page(), Some(BatteryPagePayload::Raw(_))));
        }

        #[test]
        fn cell_page_selectors_only_accept_exact_cell_count(selector in prop_oneof![Just(1u8), Just(2), Just(5), Just(6)], count in 0u8..=VETERAN_BMS_CELL_VALUES_PER_PAGE) {
            let selector = sel(selector);
            let decoded = decode_veteran_bms_page(
                selector,
                cell_voltages(count),
                BatteryInfo::default(),
                VerificationStatus::HardwareVerified,
            );

            if count == VETERAN_BMS_CELL_VALUES_PER_PAGE {
                let payload = decoded.expect("exact cell count should type the page");
                prop_assert_eq!(payload.page().expect("available page").page().kind, BatteryPageKind::CellVoltage);
                prop_assert!(matches!(payload.page(), Some(BatteryPagePayload::CellVoltage(_))));
            } else {
                prop_assert_eq!(
                    decoded,
                    Err(VeteranBmsPageError::InvalidCellCount {
                        selector: selector.get(),
                        observed: count,
                        expected: VETERAN_BMS_CELL_VALUES_PER_PAGE,
                    })
                );
            }
        }

        #[test]
        fn raw_metadata_and_temperature_selectors_preserve_evidence_for_any_count(selector in prop_oneof![Just(0u8), Just(3), Just(4), Just(7), Just(8)], count in 0u8..=VETERAN_BMS_CELL_VALUES_PER_PAGE) {
            let selector = sel(selector);
            let decoded = decode_veteran_bms_page(
                selector,
                cell_voltages(count),
                BatteryInfo::default(),
                VerificationStatus::HardwareVerified,
            )
            .expect("non-cell selectors should preserve evidence without cell-count invariants");

            prop_assert_eq!(decoded.page().expect("available page").page().selector, selector);
            prop_assert_eq!(decoded.page().expect("available page").page().kind, classify_veteran_bms_selector(selector));
            prop_assert_eq!(decoded.page().expect("available page").page().verification, VerificationStatus::HardwareVerified);
            if matches!(selector.get(), 3 | 7) {
                prop_assert!(matches!(decoded.page(), Some(BatteryPagePayload::Temperature(_))));
            } else {
                prop_assert!(matches!(decoded.page(), Some(BatteryPagePayload::Raw(_))));
            }
        }
    }
}
