//! Windows virtual-key -> X11 keysym used by librime. OEM VK values are
//! not Unicode characters; sending e.g. VK_OEM_PERIOD=190 corrupts input.
pub fn rime_key(vk: usize, shift: bool) -> Option<u32> {
    Some(match vk {
        0x41..=0x5a => {
            if shift {
                vk as u32
            } else {
                vk as u32 + 32
            }
        }
        0x30..=0x39 if shift => b")!@#$%^&*("[vk - 0x30] as u32,
        0x30..=0x39 => vk as u32,
        0x20 => 0x20,
        0x08 => 0xff08,
        0x09 => 0xff09,
        0x0d => 0xff0d,
        0x1b => 0xff1b,
        0x21 => 0xff55,
        0x22 => 0xff56,
        0x23 => 0xff57,
        0x24 => 0xff50,
        0x25 => 0xff51,
        0x26 => 0xff52,
        0x27 => 0xff53,
        0x28 => 0xff54,
        0x2e => 0xffff,
        0xba => {
            if shift {
                ':' as u32
            } else {
                ';' as u32
            }
        }
        0xbb => {
            if shift {
                '+' as u32
            } else {
                '=' as u32
            }
        }
        0xbc => {
            if shift {
                '<' as u32
            } else {
                ',' as u32
            }
        }
        0xbd => {
            if shift {
                '_' as u32
            } else {
                '-' as u32
            }
        }
        0xbe => {
            if shift {
                '>' as u32
            } else {
                '.' as u32
            }
        }
        0xbf => {
            if shift {
                '?' as u32
            } else {
                '/' as u32
            }
        }
        0xc0 => {
            if shift {
                '~' as u32
            } else {
                '`' as u32
            }
        }
        0xdb => {
            if shift {
                '{' as u32
            } else {
                '[' as u32
            }
        }
        0xdc => {
            if shift {
                '|' as u32
            } else {
                '\\' as u32
            }
        }
        0xdd => {
            if shift {
                '}' as u32
            } else {
                ']' as u32
            }
        }
        0xde => {
            if shift {
                '"' as u32
            } else {
                '\'' as u32
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn punctuation_is_not_a_windows_virtual_key() {
        assert_eq!(rime_key(0xbe, false), Some('.' as u32));
        assert_eq!(rime_key(0xbf, true), Some('?' as u32));
        assert_eq!(rime_key(0xde, false), Some('\'' as u32));
        assert_eq!(rime_key(0x31, true), Some('!' as u32));
    }
    #[test]
    fn editing_and_case_mapping() {
        assert_eq!(rime_key(0x08, false), Some(0xff08));
        assert_eq!(rime_key(0x41, false), Some('a' as u32));
        assert_eq!(rime_key(0x41, true), Some('A' as u32));
        assert_eq!(rime_key(0x10, false), None);
    }
}
