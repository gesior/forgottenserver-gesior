//! Per-viewer filtering of recorded server messages.
//!
//! A loaded cam is shared in RAM by every viewer of that file, so it always keeps every packet.
//! Each viewer's session drops the messages its login type may not see, at send time.
//!
//! Every recorded `0x01`/`0x03` payload is one server `NetworkMessage` (one `writeToOutputBuffer` call),
//! and all filtered messages are written alone, so the first byte is enough to identify them.

/// How the viewer got access to the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewerMode {
    /// Public cam, watched without the owner's password or the access code.
    Public,
    /// Logged in with the password of the account that recorded the cam.
    Owner,
    /// Logged in with the cam's access code.
    AccessCode,
}

const OP_TEXT_WINDOW: u8 = 0x96;
const OP_HOUSE_WINDOW: u8 = 0x97;
const OP_CREATURE_SAY: u8 = 0xAA;
const OP_CHANNELS_DIALOG: u8 = 0xAB;
const OP_OUTFIT_WINDOW: u8 = 0xC8;

const TALKTYPE_PRIVATE_FROM: u8 = 4;
const TALKTYPE_PRIVATE_TO: u8 = 5;
const TALKTYPE_CHANNEL_Y: u8 = 7;
const TALKTYPE_CHANNEL_O: u8 = 8;
const TALKTYPE_CHANNEL_R1: u8 = 14;
const TALKTYPE_PRIVATE_RED_FROM: u8 = 15;
const TALKTYPE_PRIVATE_RED_TO: u8 = 16;

/// Whether this recorded server message may be sent to a viewer with the given mode.
///
/// - every mode: no channel list (`0xAB`) and no outfit window (`0xC8`),
/// - `Public` and `Owner`: no text read/edit windows (`0x96`, `0x97`),
/// - `Public`: no channel messages and no private messages (`0xAA` with those talk types).
pub fn is_visible(payload: &[u8], mode: ViewerMode) -> bool {
    let Some(&opcode) = payload.first() else {
        return true;
    };

    match opcode {
        OP_CHANNELS_DIALOG | OP_OUTFIT_WINDOW => false,
        OP_TEXT_WINDOW | OP_HOUSE_WINDOW => mode == ViewerMode::AccessCode,
        OP_CREATURE_SAY if mode == ViewerMode::Public => !is_channel_or_private_say(payload),
        _ => true,
    }
}

/// `0xAA` layout: [opcode] [statementId: u32] [author: string] [level: u16] [type: u8] ...
fn is_channel_or_private_say(payload: &[u8]) -> bool {
    let Some(author_len) = payload.get(5..7) else {
        return false;
    };
    let author_len = u16::from_le_bytes([author_len[0], author_len[1]]) as usize;
    let Some(&talk_type) = payload.get(7 + author_len + 2) else {
        return false;
    };

    matches!(
        talk_type,
        TALKTYPE_PRIVATE_FROM
            | TALKTYPE_PRIVATE_TO
            | TALKTYPE_CHANNEL_Y
            | TALKTYPE_CHANNEL_O
            | TALKTYPE_CHANNEL_R1
            | TALKTYPE_PRIVATE_RED_FROM
            | TALKTYPE_PRIVATE_RED_TO
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [ViewerMode; 3] = [ViewerMode::Public, ViewerMode::Owner, ViewerMode::AccessCode];

    fn say(author: &str, talk_type: u8, tail: &[u8]) -> Vec<u8> {
        let mut msg = vec![OP_CREATURE_SAY];
        msg.extend_from_slice(&7u32.to_le_bytes());
        msg.extend_from_slice(&(author.len() as u16).to_le_bytes());
        msg.extend_from_slice(author.as_bytes());
        msg.extend_from_slice(&150u16.to_le_bytes());
        msg.push(talk_type);
        msg.extend_from_slice(tail);
        msg
    }

    #[test]
    fn channel_list_and_outfit_window_are_hidden_for_everyone() {
        for mode in ALL {
            assert!(!is_visible(&[OP_CHANNELS_DIALOG, 0], mode));
            assert!(!is_visible(&[OP_OUTFIT_WINDOW, 1, 2], mode));
        }
    }

    #[test]
    fn text_windows_are_shown_only_with_access_code() {
        for opcode in [OP_TEXT_WINDOW, OP_HOUSE_WINDOW] {
            assert!(!is_visible(&[opcode, 0], ViewerMode::Public));
            assert!(!is_visible(&[opcode, 0], ViewerMode::Owner));
            assert!(is_visible(&[opcode, 0], ViewerMode::AccessCode));
        }
    }

    #[test]
    fn channel_and_private_messages_are_hidden_only_for_public() {
        let channel = say("Bob", TALKTYPE_CHANNEL_Y, &[5, 0, b'h', b'i']);
        let private = say("Bob", TALKTYPE_PRIVATE_FROM, &[2, 0, b'h', b'i']);
        let red_private = say("Bob", TALKTYPE_PRIVATE_RED_FROM, &[2, 0, b'h', b'i']);
        // sendChannelMessage / sendToChannel without a creature: u32 0 = empty author + level 0
        let system_channel = {
            let mut m = vec![OP_CREATURE_SAY, 0, 0, 0, 0, 0, 0, 0, 0, TALKTYPE_CHANNEL_O, 5, 0];
            m.extend_from_slice(&[2, 0, b'h', b'i']);
            m
        };

        for msg in [&channel, &private, &red_private, &system_channel] {
            assert!(!is_visible(msg, ViewerMode::Public));
            assert!(is_visible(msg, ViewerMode::Owner));
            assert!(is_visible(msg, ViewerMode::AccessCode));
        }
    }

    #[test]
    fn map_speech_and_other_messages_stay_visible() {
        let said = say("Bob", 1, &[0; 5]);
        let yelled = say("Bob", 3, &[0; 5]);
        let broadcast = say("GM", 13, &[2, 0, b'h', b'i']);
        for mode in ALL {
            assert!(is_visible(&said, mode));
            assert!(is_visible(&yelled, mode));
            assert!(is_visible(&broadcast, mode));
            assert!(is_visible(&[0x64, 1, 2, 3], mode)); // map description
            assert!(is_visible(&[0xAC, 5, 0], mode)); // open channel tab
            assert!(is_visible(&[], mode));
            assert!(is_visible(&[OP_CREATURE_SAY, 1], mode)); // truncated, left alone
        }
    }
}
