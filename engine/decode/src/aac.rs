use symphonia::core::codecs::audio::AudioCodecParameters;
use symphonia::core::codecs::audio::well_known::CODEC_ID_AAC;
use symphonia::core::codecs::audio::well_known::profiles::{CODEC_PROFILE_AAC_HE, CODEC_PROFILE_AAC_HE_V2};
use symphonia::core::io::{BitReaderLtr, FiniteBitStream, ReadBitsLtr};

/// MPEG-4 Audio Object Types for SBR (HE-AAC) and PS (HE-AAC v2).
const AOT_AAC_LC: u32 = 2;
const AOT_SBR: u32 = 5;
const AOT_PS: u32 = 29;
const SYNC_EXT_SBR: u32 = 0x2B7;

/// Returns true if the AAC parameters signal HE-AAC (SBR or PS).
///
/// Symphonia 0.6.1 misses backward-compatible explicit SBR signaling (sync extension 0x2B7
/// after an AAC-LC base config), so we parse AudioSpecificConfig directly here.
pub(crate) fn is_he_aac(params: &AudioCodecParameters) -> bool {
    if params.codec != CODEC_ID_AAC {
        return false;
    }
    if matches!(params.profile, Some(CODEC_PROFILE_AAC_HE | CODEC_PROFILE_AAC_HE_V2)) {
        return true;
    }
    let Some(extra) = params.extra_data.as_deref() else {
        return false;
    };
    asc_has_sbr(extra).unwrap_or(false)
}

/// Returns a plain-English reason why an AAC stream cannot be decoded.
pub(crate) fn unsupported_reason(params: &AudioCodecParameters) -> String {
    if is_he_aac(params) {
        return "HE-AAC".into();
    }
    let channels = params
        .channels
        .as_ref()
        .map(|c| c.count())
        .or_else(|| params.extra_data.as_deref().and_then(asc_channel_count));
    if let Some(count) = channels
        && count > 2
    {
        return format!("AAC with {count} channels (only mono and stereo are supported)");
    }
    "unsupported AAC profile".into()
}

fn asc_channel_count(extra: &[u8]) -> Option<usize> {
    if extra.len() < 2 {
        return None;
    }
    let mut bs = BitReaderLtr::new(extra);
    let _aot = read_aot(&mut bs)?;
    read_sample_rate(&mut bs)?;
    let cfg = bs.read_bits_leq32(4).ok()?;
    match cfg {
        1..=6 => Some(cfg as usize),
        7 => Some(8),
        _ => None,
    }
}

fn asc_has_sbr(extra: &[u8]) -> Option<bool> {
    if extra.len() < 2 {
        return None;
    }
    let mut bs = BitReaderLtr::new(extra);
    let aot = read_aot(&mut bs)?;
    if aot == AOT_SBR || aot == AOT_PS {
        return Some(true);
    }
    read_sample_rate(&mut bs)?;
    let _channels = bs.read_bits_leq32(4).ok()?;

    // Parse GASpecificConfig enough to reach any trailing backward-compatible SBR extension.
    if aot == AOT_AAC_LC {
        let _frame_length_flag = bs.read_bool().ok()?;
        let depends_on_core_coder = bs.read_bool().ok()?;
        if depends_on_core_coder {
            let _core_coder_delay = bs.read_bits_leq32(14).ok()?;
        }
        let extension_flag = bs.read_bool().ok()?;
        if extension_flag {
            // extensionFlag3 is a single bit at the end of GASpecificConfig for AAC-LC.
            let _ext3 = bs.read_bool().ok()?;
        }
    } else {
        return Some(false);
    }

    if bs.bits_left() >= 16 {
        let sync = bs.read_bits_leq32(11).ok()?;
        if sync == SYNC_EXT_SBR {
            let ext_aot = read_aot(&mut bs)?;
            if ext_aot == AOT_SBR || ext_aot == AOT_PS {
                let sbr_present = bs.read_bool().ok()?;
                return Some(sbr_present);
            }
        }
    }

    Some(false)
}

fn read_aot(bs: &mut BitReaderLtr<'_>) -> Option<u32> {
    let raw = bs.read_bits_leq32(5).ok()?;
    if raw == 31 { Some(32 + bs.read_bits_leq32(6).ok()?) } else { Some(raw) }
}

fn read_sample_rate(bs: &mut BitReaderLtr<'_>) -> Option<u32> {
    let index = bs.read_bits_leq32(4).ok()?;
    if index == 15 { bs.read_bits_leq32(24).ok() } else { Some(index) }
}

#[cfg(test)]
mod tests {
    use super::asc_has_sbr;

    #[test]
    fn distinguishes_aac_lc_and_he_aac_configs() {
        // AAC-LC 44.1 kHz stereo.
        assert_eq!(asc_has_sbr(&[0x12, 0x10]), Some(false));
        // Hierarchical HE-AAC (AOT=5 SBR, 22.05 kHz -> 44.1 kHz stereo).
        assert_eq!(asc_has_sbr(&[0x2B, 0x92, 0x08, 0x00]), Some(true));
        // Backward-compatible explicit HE-AAC (AOT=2 LC + sync 0x2B7 + AOT=5 + sbr=1).
        assert_eq!(asc_has_sbr(&[0x13, 0x90, 0x56, 0xE5, 0xA0]), Some(true));
    }
}
