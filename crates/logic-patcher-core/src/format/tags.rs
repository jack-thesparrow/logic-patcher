//! Java Object Serialization type codes (TC_* constants).
//!
//! Only the subset relevant to `.logic` file parsing is included.
//! See the [Java Object Serialization Specification](https://docs.oracle.com/javase/8/docs/platform/serialization/spec/protocol.html).

/// `TC_NULL` (0x70) — null object reference.
pub const TC_NULL: u8 = 0x70;

/// `TC_REFERENCE` (0x71) — reference to an already serialized object.
pub const TC_REFERENCE: u8 = 0x71;

/// `TC_CLASSDESC` (0x72) — new class descriptor.
pub const TC_CLASSDESC: u8 = 0x72;

/// `TC_OBJECT` (0x73) — new object.
pub const TC_OBJECT: u8 = 0x73;

/// `TC_STRING` (0x74) — new UTF-8 string (modified UTF-8, preceded by 2-byte length).
pub const TC_STRING: u8 = 0x74;

/// `TC_ARRAY` (0x75) — new array.
pub const TC_ARRAY: u8 = 0x75;

/// `TC_CLASS` (0x76) — reference to a class object.
pub const TC_CLASS: u8 = 0x76;

/// `TC_ENDBLOCKDATA` (0x78) — end of block data.
pub const TC_ENDBLOCKDATA: u8 = 0x78;

/// `TC_PROXYCLASSDESC` (0x7D) — proxy class descriptor.
pub const TC_PROXYCLASSDESC: u8 = 0x7D;

/// `TC_ENUM` (0x7E) — enum constant.
pub const TC_ENUM: u8 = 0x7E;

/// `TC_LONGSTRING` (0x7C) — long string (> 64 KiB).
pub const TC_LONGSTRING: u8 = 0x7C;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_spec() {
        assert_eq!(TC_NULL, 0x70);
        assert_eq!(TC_REFERENCE, 0x71);
        assert_eq!(TC_CLASSDESC, 0x72);
        assert_eq!(TC_OBJECT, 0x73);
        assert_eq!(TC_STRING, 0x74);
        assert_eq!(TC_ARRAY, 0x75);
        assert_eq!(TC_CLASS, 0x76);
        assert_eq!(TC_ENDBLOCKDATA, 0x78);
        assert_eq!(TC_LONGSTRING, 0x7C);
        assert_eq!(TC_PROXYCLASSDESC, 0x7D);
        assert_eq!(TC_ENUM, 0x7E);
    }
}
