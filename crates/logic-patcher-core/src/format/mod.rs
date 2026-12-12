//! Format parsing: anchor scanning, tag constants, TC_STRING extraction, and patching.
//!
//! Two strategies coexist (phased layering): the semantic parser
//! (`semantic`) is primary and understands the stream structure; the
//! anchor scanner (`anchor`/`parse`) is the fallback for streams the
//! semantic parser does not implement.

pub mod anchor;
pub mod parse;
pub mod patch;
pub mod semantic;
pub mod tags;

pub use anchor::{
    ANCHOR_PREFIX, MIN_POST_ANCHOR, PREFIX_LEN, STRICT_ANCHOR, STRICT_ANCHOR_LEN,
    check_payload_bounds, find_anchor_strict, payload_len, validate_tc_string,
};
pub use parse::{ParseError, ParsedStudentIdentity, read_student_identity};
pub use patch::{PatchError, patch};
pub use semantic::{
    IdentityLabelInfo, SemanticError, SemanticScan, find_identity_labels, patch_semantic,
};
pub use tags::{
    TC_ARRAY, TC_CLASS, TC_CLASSDESC, TC_ENDBLOCKDATA, TC_ENUM, TC_LONGSTRING, TC_NULL, TC_OBJECT,
    TC_PROXYCLASSDESC, TC_REFERENCE, TC_STRING,
};
