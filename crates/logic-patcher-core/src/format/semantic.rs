//! Semantic Java-serialization stream parser.
//!
//! The anchor scanner (`format::anchor`) finds the identity by byte pattern.
//! This parser instead walks the stream the way the simulator does: it reads
//! class descriptors, objects, fields, and handles, rebuilds the object
//! graph, and locates the identity exactly where the simulator’s Save code
//! looks for it — the `text` field of `LogicLabelId` components that are
//! **direct children of the root `LogicDiagram`**.
//!
//! That buys robustness the anchor cannot have:
//! - class-descriptor handle numbers are resolved, not hardcoded;
//! - nested `LogicLabelId`s (inside a `Circuit`) are distinguished from
//!   top-level identity labels;
//! - `TC_STRING`, `TC_LONGSTRING`, `TC_NULL`, and shared `TC_REFERENCE`
//!   string values are all understood;
//! - several top-level identity labels (e.g. a cloned label) are all found.
//!
//! Patching splices only the string-definition tokens of the selected
//! labels. Every other byte — and every handle — is preserved, because no
//! objects are added or removed. The patched stream is re-parsed and
//! verified before it is returned.
//!
//! Anything the parser does not understand (proxy class descriptors,
//! externalizable classes without block-data framing, unknown tokens)
//! yields `SemanticError::UnsupportedToken` or
//! `SemanticError::UnsupportedClass`; callers fall back to the anchor
//! path. See `docs/FORMAT.md` for the implemented grammar.

use crate::format::patch::PatchError;
use crate::format::tags::{
    TC_ARRAY, TC_CLASS, TC_CLASSDESC, TC_ENDBLOCKDATA, TC_ENUM, TC_LONGSTRING, TC_NULL, TC_OBJECT,
    TC_PROXYCLASSDESC, TC_REFERENCE, TC_STRING,
};
use crate::mutf8::{self, DecodeError, MAX_UTF_LEN};
use std::collections::{HashMap, HashSet};

/// Fully-qualified class name of the root object written by the simulator.
pub const LOGIC_DIAGRAM_CLASS: &str = "org.eclipse.gef.examples.logicdesigner.model.LogicDiagram";
/// Fully-qualified class name of the identity label component.
pub const LOGIC_LABEL_ID_CLASS: &str = "org.eclipse.gef.examples.logicdesigner.model.LogicLabelId";

const BASE_HANDLE: u32 = 0x7E_0000;
/// Recursion budget, counted at one per object-graph nesting level
/// (a circuit nested inside a circuit inside …). Real files nest tens of
/// levels; the budget exists to stop hostile streams from exhausting the
/// stack, well below any legitimate depth.
const MAX_DEPTH: usize = 1024;
const MAX_ROOTS: usize = 64;

/// `SC_WRITE_METHOD` — class has a custom `writeObject`.
const SC_WRITE_METHOD: u8 = 0x01;
/// `SC_EXTERNALIZABLE` — class is externalizable.
const SC_EXTERNALIZABLE: u8 = 0x04;
/// `SC_BLOCK_DATA` — classdata is framed in block-data chunks.
const SC_BLOCK_DATA: u8 = 0x08;

const TC_BLOCKDATA: u8 = 0x77;
const TC_BLOCKDATALONG: u8 = 0x7A;
const TC_RESET: u8 = 0x79;

/// Errors from the semantic parser. `Unsupported*` variants mean “this
/// stream uses a construct the parser deliberately does not implement” —
/// callers should fall back to the anchor path for those.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SemanticError {
    /// The stream ended before a complete value could be read.
    Truncated(usize),
    /// The stream violates the serialization grammar.
    Malformed(String),
    /// A stream token outside the implemented grammar.
    UnsupportedToken(u8),
    /// A class whose data protocol is not implemented.
    UnsupportedClass(String),
    /// A `TC_REFERENCE` to a handle that was never assigned.
    BadReference(u32),
    /// Nesting exceeds the parser’s recursion budget.
    DepthExceeded,
    /// A string payload is not valid modified UTF-8.
    Decode(DecodeError),
}

impl std::fmt::Display for SemanticError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SemanticError::Truncated(offset) => write!(f, "truncated stream at byte {offset}"),
            SemanticError::Malformed(msg) => write!(f, "malformed stream: {msg}"),
            SemanticError::UnsupportedToken(token) => {
                write!(f, "unsupported stream token 0x{token:02X}")
            }
            SemanticError::UnsupportedClass(class) => {
                write!(f, "unsupported class in stream: {class}")
            }
            SemanticError::BadReference(handle) => {
                write!(f, "reference to unknown handle 0x{handle:08X}")
            }
            SemanticError::DepthExceeded => write!(f, "stream nesting too deep"),
            SemanticError::Decode(e) => write!(f, "modified UTF-8 decode failed: {e}"),
        }
    }
}

impl std::error::Error for SemanticError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SemanticError::Decode(e) => Some(e),
            _ => None,
        }
    }
}

impl From<DecodeError> for SemanticError {
    fn from(e: DecodeError) -> Self {
        SemanticError::Decode(e)
    }
}

impl SemanticError {
    /// True for constructs the parser refuses on purpose (vs. corruption).
    pub fn is_unsupported(&self) -> bool {
        matches!(
            self,
            SemanticError::UnsupportedToken(_) | SemanticError::UnsupportedClass(_)
        )
    }
}

/// One top-level `LogicLabelId` (an identity label) found in the stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityLabelInfo {
    /// Decoded `text` field, or `None` if the field is `TC_NULL`.
    pub text: Option<String>,
    /// Byte span `[start, end)` of the string-definition token
    /// (`TC_STRING`/`TC_LONGSTRING` incl. tag and length), if any.
    /// For a shared string this is the single definition site.
    pub span: Option<(usize, usize)>,
    /// Handle of the string definition, if the text is a reference.
    pub shared_handle: Option<u32>,
    /// Whether the definition token is a `TC_LONGSTRING`.
    pub long_form: bool,
}

/// Result of a semantic scan: the simulator-visible identity labels plus
/// any nested (non-identity) `LogicLabelId` texts for reporting.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SemanticScan {
    /// Direct `LogicLabelId` children of the root diagram, in child order.
    /// The simulator’s Save uses the first of these.
    pub labels: Vec<IdentityLabelInfo>,
    /// Texts of `LogicLabelId`s that are *not* direct root children
    /// (e.g. inside a nested `Circuit`). Never patched.
    pub nested_texts: Vec<Option<String>>,
}

impl SemanticScan {
    /// Number of top-level identity labels.
    pub fn top_level_count(&self) -> usize {
        self.labels.len()
    }

    /// Text of the first top-level identity label (the simulator’s choice).
    pub fn first_text(&self) -> Option<&str> {
        self.labels.first().and_then(|l| l.text.as_deref())
    }
}

// ---------------------------------------------------------------------------
// Internal graph representation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct StringDef {
    start: usize,
    end: usize,
    long_form: bool,
    decoded: String,
}

#[derive(Debug, Clone, Default)]
struct FieldDesc {
    type_code: u8,
    name: String,
}

#[derive(Debug, Clone, Default)]
struct ClassDesc {
    name: String,
    flags: u8,
    fields: Vec<FieldDesc>,
    super_desc: Option<usize>,
}

#[derive(Debug, Clone, Default)]
struct FieldVal {
    declaring_class: String,
    field_name: String,
    value: Value,
}

#[derive(Debug, Clone, Default)]
struct ObjInfo {
    hierarchy: Vec<String>,
    fields: Vec<FieldVal>,
    /// Values embedded by a custom `writeObject` (write-method classes).
    embedded: Vec<Value>,
}

#[derive(Debug, Clone, Default)]
enum Value {
    #[default]
    Null,
    Str(usize),
    Ref(u32),
    Obj(usize),
    Array(Vec<Value>),
    EnumConst,
    ClassObj,
}

#[derive(Debug, Clone, Copy)]
enum HandleEntry {
    Str(usize),
    Obj(usize),
    Desc(usize),
    Other,
}

fn prim_size(type_code: u8) -> Option<usize> {
    match type_code {
        b'B' | b'Z' => Some(1),
        b'C' | b'S' => Some(2),
        b'I' | b'F' => Some(4),
        b'D' | b'J' => Some(8),
        _ => None,
    }
}

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
    next_handle: u32,
    handles: HashMap<u32, HandleEntry>,
    strings: Vec<StringDef>,
    objects: Vec<ObjInfo>,
    descs: Vec<ClassDesc>,
}

impl<'a> Parser<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            next_handle: BASE_HANDLE,
            handles: HashMap::new(),
            strings: Vec::new(),
            objects: Vec::new(),
            descs: Vec::new(),
        }
    }

    // -- low-level readers ---------------------------------------------------

    fn peek(&self) -> Result<u8, SemanticError> {
        self.data
            .get(self.pos)
            .copied()
            .ok_or(SemanticError::Truncated(self.pos))
    }

    fn byte(&mut self) -> Result<u8, SemanticError> {
        let b = self.peek()?;
        self.pos += 1;
        Ok(b)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], SemanticError> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(SemanticError::Truncated(self.pos))?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or(SemanticError::Truncated(self.pos))?;
        self.pos = end;
        Ok(slice)
    }

    fn u16be(&mut self) -> Result<u16, SemanticError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn u32be(&mut self) -> Result<u32, SemanticError> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64be(&mut self) -> Result<u64, SemanticError> {
        let b = self.take(8)?;
        Ok(u64::from_be_bytes(b.try_into().expect("8 bytes")))
    }

    fn read_utf(&mut self) -> Result<String, SemanticError> {
        let len = self.u16be()? as usize;
        let bytes = self.take(len)?;
        Ok(mutf8::decode(bytes)?)
    }

    fn alloc(&mut self, entry: HandleEntry) -> u32 {
        let h = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1);
        self.handles.insert(h, entry);
        h
    }

    fn reset_handles(&mut self) {
        self.handles.clear();
        self.next_handle = BASE_HANDLE;
    }

    // -- value grammar --------------------------------------------------------

    fn parse_stream(&mut self) -> Result<Vec<Value>, SemanticError> {
        let header = self.take(4)?;
        if header != [0xAC, 0xED, 0x00, 0x05] {
            return Err(SemanticError::Malformed("bad stream header".into()));
        }
        let mut roots = Vec::new();
        while self.pos < self.data.len() {
            if self.peek()? == TC_RESET {
                self.byte()?;
                self.reset_handles();
                continue;
            }
            roots.push(self.parse_value(0)?);
            if roots.len() > MAX_ROOTS {
                return Err(SemanticError::Malformed("too many top-level values".into()));
            }
        }
        if roots.is_empty() {
            return Err(SemanticError::Malformed("no top-level value".into()));
        }
        Ok(roots)
    }

    fn parse_value(&mut self, depth: usize) -> Result<Value, SemanticError> {
        if depth > MAX_DEPTH {
            return Err(SemanticError::DepthExceeded);
        }
        let tag_pos = self.pos;
        let tag = self.byte()?;
        match tag {
            TC_NULL => Ok(Value::Null),
            TC_REFERENCE => {
                let h = self.u32be()?;
                if !self.handles.contains_key(&h) {
                    return Err(SemanticError::BadReference(h));
                }
                Ok(Value::Ref(h))
            }
            TC_STRING => {
                let len = self.u16be()? as usize;
                let payload = self.take(len)?;
                let decoded = mutf8::decode(payload)?;
                let idx = self.strings.len();
                self.strings.push(StringDef {
                    start: tag_pos,
                    end: self.pos,
                    long_form: false,
                    decoded,
                });
                self.alloc(HandleEntry::Str(idx));
                Ok(Value::Str(idx))
            }
            TC_LONGSTRING => {
                let len64 = self.u64be()?;
                let len = usize::try_from(len64)
                    .map_err(|_| SemanticError::Malformed("long string length overflow".into()))?;
                let payload = self.take(len)?;
                let decoded = mutf8::decode(payload)?;
                let idx = self.strings.len();
                self.strings.push(StringDef {
                    start: tag_pos,
                    end: self.pos,
                    long_form: true,
                    decoded,
                });
                self.alloc(HandleEntry::Str(idx));
                Ok(Value::Str(idx))
            }
            TC_OBJECT => self.parse_object(depth),
            TC_ARRAY => self.parse_array(depth),
            TC_ENUM => {
                let _desc = self.parse_classdesc_token(false)?;
                self.alloc(HandleEntry::Other);
                let _name = self.parse_value(depth + 1)?;
                Ok(Value::EnumConst)
            }
            TC_CLASS => {
                let _desc = self
                    .parse_classdesc_token(false)?
                    .ok_or_else(|| SemanticError::Malformed("null class descriptor".into()))?;
                self.alloc(HandleEntry::Other);
                Ok(Value::ClassObj)
            }
            TC_CLASSDESC => {
                // A bare class descriptor as a value (e.g. in class arrays
                // written by hand); the tag byte was already consumed.
                let _desc = self.parse_new_classdesc_body()?;
                Ok(Value::ClassObj)
            }
            TC_RESET => {
                self.reset_handles();
                self.parse_value(depth)
            }
            TC_PROXYCLASSDESC => Err(SemanticError::UnsupportedClass("proxy class".into())),
            other => Err(SemanticError::UnsupportedToken(other)),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Value, SemanticError> {
        let desc_id = self
            .parse_classdesc_token(false)?
            .ok_or_else(|| SemanticError::Malformed("null class descriptor for object".into()))?;
        // Handle allocation point (JDK order): after the class descriptor.
        let idx = self.objects.len();
        self.objects.push(ObjInfo::default());
        self.alloc(HandleEntry::Obj(idx));

        let hierarchy_ids = self.hierarchy(desc_id)?;
        let hierarchy_names: Vec<String> = hierarchy_ids
            .iter()
            .map(|&id| self.descs[id].name.clone())
            .collect();

        let mut fields: Vec<FieldVal> = Vec::new();
        let mut embedded: Vec<Value> = Vec::new();

        for cid in hierarchy_ids {
            let desc = self.descs[cid].clone();
            if desc.flags & SC_EXTERNALIZABLE != 0 && desc.flags & SC_BLOCK_DATA == 0 {
                return Err(SemanticError::UnsupportedClass(desc.name));
            }
            if desc.flags & (SC_WRITE_METHOD | SC_EXTERNALIZABLE) != 0 {
                self.parse_write_method_classdata(&desc, depth, &mut embedded)?;
            } else {
                for field in &desc.fields {
                    if let Some(size) = prim_size(field.type_code) {
                        self.take(size)?;
                        fields.push(FieldVal {
                            declaring_class: desc.name.clone(),
                            field_name: field.name.clone(),
                            value: Value::Null,
                        });
                    } else {
                        let v = self.parse_value(depth + 1)?;
                        fields.push(FieldVal {
                            declaring_class: desc.name.clone(),
                            field_name: field.name.clone(),
                            value: v,
                        });
                    }
                }
            }
        }

        self.objects[idx] = ObjInfo {
            hierarchy: hierarchy_names,
            fields,
            embedded,
        };
        Ok(Value::Obj(idx))
    }

    /// Parse one write-method (or block-data externalizable) class’s data.
    ///
    /// Two phases, mirroring how the JDK writer emits them:
    /// - Phase A (`defaultWriteObject`, skipped for externalizable classes
    ///   and when the data clearly starts in block-data mode): the
    ///   classdesc fields — primitives raw, object fields as tokens.
    ///   Heuristic: if the next byte is a block-data tag or the end marker,
    ///   the writer used `writeInt`-style custom output instead and there
    ///   is no default-fields prefix to consume.
    /// - Phase B: custom tokens and block-data records up to
    ///   `TC_ENDBLOCKDATA`; embedded values are collected.
    fn parse_write_method_classdata(
        &mut self,
        desc: &ClassDesc,
        depth: usize,
        embedded: &mut Vec<Value>,
    ) -> Result<(), SemanticError> {
        let externalizable = desc.flags & SC_EXTERNALIZABLE != 0;
        if !externalizable {
            match self.peek()? {
                TC_BLOCKDATA | TC_BLOCKDATALONG | TC_ENDBLOCKDATA => {}
                _ => {
                    for field in &desc.fields {
                        if let Some(size) = prim_size(field.type_code) {
                            self.take(size)?;
                        } else {
                            let v = self.parse_value(depth + 1)?;
                            embedded.push(v);
                        }
                    }
                }
            }
        }
        embedded.extend(self.parse_custom_data(depth)?);
        Ok(())
    }

    /// Parse custom classdata (`writeObject` payload): block-data chunks and
    /// embedded values up to `TC_ENDBLOCKDATA`. Returns the embedded values.
    fn parse_custom_data(&mut self, depth: usize) -> Result<Vec<Value>, SemanticError> {
        if depth > MAX_DEPTH {
            return Err(SemanticError::DepthExceeded);
        }
        let mut out = Vec::new();
        loop {
            match self.peek()? {
                TC_ENDBLOCKDATA => {
                    self.byte()?;
                    break;
                }
                TC_BLOCKDATA => {
                    self.byte()?;
                    let len = self.byte()? as usize;
                    self.take(len)?;
                }
                TC_BLOCKDATALONG => {
                    self.byte()?;
                    let len = self.u32be()? as usize;
                    self.take(len)?;
                }
                TC_RESET => {
                    self.byte()?;
                    self.reset_handles();
                }
                _ => {
                    let v = self.parse_value(depth + 1)?;
                    out.push(v);
                }
            }
        }
        Ok(out)
    }

    fn parse_array(&mut self, depth: usize) -> Result<Value, SemanticError> {
        let desc_id = self
            .parse_classdesc_token(false)?
            .ok_or_else(|| SemanticError::Malformed("null class descriptor for array".into()))?;
        let class_name = self.descs[desc_id].name.clone();
        self.alloc(HandleEntry::Other);
        let len_i = self.u32be()? as i32;
        if len_i < 0 {
            return Err(SemanticError::Malformed("negative array length".into()));
        }
        let len = len_i as usize;
        let comp = class_name.as_bytes().get(1).copied();
        match comp {
            Some(b'L') | Some(b'[') => {
                let mut elems = Vec::new();
                for _ in 0..len {
                    elems.push(self.parse_value(depth + 1)?);
                }
                Ok(Value::Array(elems))
            }
            Some(c) => {
                let size = prim_size(c)
                    .ok_or_else(|| SemanticError::UnsupportedClass(class_name.clone()))?;
                let total = len
                    .checked_mul(size)
                    .ok_or(SemanticError::Malformed("array size overflow".into()))?;
                self.take(total)?;
                Ok(Value::Array(Vec::new()))
            }
            None => Err(SemanticError::Malformed("bad array class name".into())),
        }
    }

    // -- class descriptors -----------------------------------------------------

    fn hierarchy(&self, desc_id: usize) -> Result<Vec<usize>, SemanticError> {
        let mut chain = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();
        let mut cur = Some(desc_id);
        while let Some(cid) = cur {
            if !seen.insert(cid) {
                return Err(SemanticError::Malformed("cyclic class hierarchy".into()));
            }
            chain.push(cid);
            cur = self.descs[cid].super_desc;
        }
        chain.reverse();
        Ok(chain)
    }

    /// Parse a class-descriptor token (`TC_CLASSDESC`, `TC_REFERENCE`, or
    /// `TC_NULL` when `allow_null`). Returns the arena index if any.
    fn parse_classdesc_token(&mut self, allow_null: bool) -> Result<Option<usize>, SemanticError> {
        match self.peek()? {
            TC_NULL if allow_null => {
                self.byte()?;
                Ok(None)
            }
            TC_REFERENCE => {
                self.byte()?;
                let h = self.u32be()?;
                match self.handles.get(&h) {
                    Some(HandleEntry::Desc(id)) => Ok(Some(*id)),
                    Some(_) => Err(SemanticError::Malformed(
                        "reference to class descriptor is not a descriptor".into(),
                    )),
                    None => Err(SemanticError::BadReference(h)),
                }
            }
            TC_CLASSDESC => {
                self.byte()?;
                Ok(Some(self.parse_new_classdesc_body()?))
            }
            TC_PROXYCLASSDESC => Err(SemanticError::UnsupportedClass("proxy class".into())),
            other => Err(SemanticError::UnsupportedToken(other)),
        }
    }

    /// Parse a new class descriptor after its `TC_CLASSDESC` tag.
    /// Handle allocation mirrors the JDK encoder: the descriptor’s handle
    /// is assigned right after the serialVersionUID, before flags/fields
    /// (whose type strings consume following handles).
    fn parse_new_classdesc_body(&mut self) -> Result<usize, SemanticError> {
        let name = self.read_utf()?;
        let _svuid = self.u64be()?;
        let idx = self.descs.len();
        self.descs.push(ClassDesc::default());
        self.alloc(HandleEntry::Desc(idx));

        let flags = self.byte()?;
        let field_count = self.u16be()? as usize;
        let mut fields = Vec::new();
        for _ in 0..field_count {
            let type_code = self.byte()?;
            if type_code == b'L' || type_code == b'[' {
                let fname = self.read_utf()?;
                let _type_string = self.parse_value(1)?;
                fields.push(FieldDesc {
                    type_code,
                    name: fname,
                });
            } else if prim_size(type_code).is_some() {
                let fname = self.read_utf()?;
                fields.push(FieldDesc {
                    type_code,
                    name: fname,
                });
            } else {
                return Err(SemanticError::Malformed(format!(
                    "bad field type code 0x{type_code:02X} in {name}"
                )));
            }
        }
        // Class annotation: block-data/values terminated by TC_ENDBLOCKDATA
        // (immediately, for classes without extra annotations).
        let _annotation = self.parse_custom_data(1)?;
        let super_desc = self.parse_classdesc_token(true)?;

        self.descs[idx] = ClassDesc {
            name,
            flags,
            fields,
            super_desc,
        };
        Ok(idx)
    }

    // -- resolution -------------------------------------------------------------

    fn resolve_object(&self, v: &Value) -> Result<Option<usize>, SemanticError> {
        match v {
            Value::Null => Ok(None),
            Value::Obj(i) => Ok(Some(*i)),
            Value::Ref(h) => match self.handles.get(h) {
                Some(HandleEntry::Obj(i)) => Ok(Some(*i)),
                Some(_) => Err(SemanticError::Malformed(
                    "reference does not point to an object".into(),
                )),
                None => Err(SemanticError::BadReference(*h)),
            },
            _ => Err(SemanticError::Malformed("expected object value".into())),
        }
    }

    fn resolve_string(&self, v: &Value) -> Result<Option<(usize, Option<u32>)>, SemanticError> {
        match v {
            Value::Null => Ok(None),
            Value::Str(i) => Ok(Some((*i, None))),
            Value::Ref(h) => match self.handles.get(h) {
                Some(HandleEntry::Str(i)) => Ok(Some((*i, Some(*h)))),
                Some(_) => Err(SemanticError::Malformed(
                    "reference does not point to a string".into(),
                )),
                None => Err(SemanticError::BadReference(*h)),
            },
            _ => Err(SemanticError::Malformed("expected string value".into())),
        }
    }

    fn label_info(&self, obj_idx: usize) -> Result<IdentityLabelInfo, SemanticError> {
        let obj = &self.objects[obj_idx];
        let text_field = obj
            .fields
            .iter()
            .find(|f| f.field_name == "text" && f.declaring_class == LOGIC_LABEL_ID_CLASS);
        let Some(field) = text_field else {
            return Ok(IdentityLabelInfo {
                text: None,
                span: None,
                shared_handle: None,
                long_form: false,
            });
        };
        match self.resolve_string(&field.value)? {
            None => Ok(IdentityLabelInfo {
                text: None,
                span: None,
                shared_handle: None,
                long_form: false,
            }),
            Some((si, shared)) => {
                let def = &self.strings[si];
                Ok(IdentityLabelInfo {
                    text: Some(def.decoded.clone()),
                    span: Some((def.start, def.end)),
                    shared_handle: shared,
                    long_form: def.long_form,
                })
            }
        }
    }
}

/// Parse `data` semantically and locate the simulator-visible identity
/// labels: `LogicLabelId`s that are direct children of the root diagram,
/// in child order — exactly the set the simulator’s Save scans.
///
/// Returns `Err` for anything outside the implemented grammar; callers
/// fall back to the anchor path in that case.
pub fn find_identity_labels(data: &[u8]) -> Result<SemanticScan, SemanticError> {
    let mut parser = Parser::new(data);
    let roots = parser.parse_stream()?;

    // Root diagram: first top-level object whose hierarchy reaches LogicDiagram.
    let mut root_idx: Option<usize> = None;
    for r in &roots {
        if let Some(oi) = parser.resolve_object(r)?
            && parser.objects[oi]
                .hierarchy
                .iter()
                .any(|c| c == LOGIC_DIAGRAM_CLASS)
        {
            root_idx = Some(oi);
            break;
        }
    }
    let Some(root_idx) = root_idx else {
        return Err(SemanticError::Malformed(
            "no LogicDiagram root object".into(),
        ));
    };

    // Direct children: the root’s `children` field (an ArrayList written
    // via writeObject: embedded element values + a null terminator).
    let children_field = parser.objects[root_idx]
        .fields
        .iter()
        .find(|f| f.field_name == "children")
        .ok_or_else(|| SemanticError::Malformed("root diagram has no children field".into()))?
        .value
        .clone();
    let list_idx = parser
        .resolve_object(&children_field)?
        .ok_or_else(|| SemanticError::Malformed("children field is null".into()))?;
    let mut elements: Vec<Value> = parser.objects[list_idx].embedded.clone();
    if matches!(elements.last(), Some(Value::Null)) {
        elements.pop();
    }
    // Defensive: some list implementations store elements in fields.
    if elements.is_empty()
        && let Some(elems_field) = parser.objects[list_idx]
            .fields
            .iter()
            .find(|f| f.field_name == "elementData")
        && let Value::Array(elems) = &elems_field.value
    {
        elements = elems.clone();
    }

    let mut labels = Vec::new();
    let mut top_ids: HashSet<usize> = HashSet::new();
    for elem in &elements {
        if let Some(oi) = parser.resolve_object(elem)?
            && parser.objects[oi]
                .hierarchy
                .iter()
                .any(|c| c == LOGIC_LABEL_ID_CLASS)
        {
            top_ids.insert(oi);
            labels.push(parser.label_info(oi)?);
        }
    }

    let mut nested_texts = Vec::new();
    for (oi, obj) in parser.objects.iter().enumerate() {
        if obj.hierarchy.iter().any(|c| c == LOGIC_LABEL_ID_CLASS) && !top_ids.contains(&oi) {
            nested_texts.push(parser.label_info(oi)?.text);
        }
    }

    Ok(SemanticScan {
        labels,
        nested_texts,
    })
}

/// Encode `s` as a fresh string-definition token (`TC_STRING`, or
/// `TC_LONGSTRING` when it exceeds the `writeUTF` length cap).
fn encode_string_token(s: &str) -> Vec<u8> {
    let payload = mutf8::encode_unbounded(s);
    let mut out = Vec::with_capacity(payload.len() + 9);
    if payload.len() <= MAX_UTF_LEN {
        out.push(TC_STRING);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(TC_LONGSTRING);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(&payload);
    out
}

/// Rewrite the identity labels in `scan` to `new_raw`, splicing only the
/// selected labels’ string-definition tokens. When `first_only` is set,
/// only the first top-level label is rewritten (mimicking the simulator’s
/// Save reuse); otherwise every top-level label is rewritten so the file
/// is consistent no matter which a checker reads. Shared strings are
/// rewritten once at their definition site. The result is re-parsed and
/// verified before being returned.
pub fn patch_semantic(
    data: &[u8],
    scan: &SemanticScan,
    new_raw: &str,
    first_only: bool,
) -> Result<Vec<u8>, PatchError> {
    let selected: Vec<&IdentityLabelInfo> = if first_only {
        scan.labels.first().into_iter().collect()
    } else {
        scan.labels.iter().collect()
    };
    if selected.is_empty() {
        return Err(PatchError::NoIdentityText);
    }

    // Distinct definition spans (shared strings appear once).
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for label in &selected {
        let Some(span) = label.span else {
            return Err(PatchError::NoIdentityText);
        };
        let Some(text) = &label.text else {
            return Err(PatchError::NoIdentityText);
        };
        // Re-validate the payload at the span before touching anything.
        let (payload, long_form) = decode_span(data, span)?;
        if long_form != label.long_form || payload != *text {
            return Err(PatchError::Mismatch);
        }
        if !spans.contains(&span) {
            spans.push(span);
        }
    }

    let token = encode_string_token(new_raw);
    let mut out = data.to_vec();
    spans.sort_unstable_by_key(|&(start, _)| std::cmp::Reverse(start));
    for (start, end) in spans {
        let removed: Vec<u8> = out.splice(start..end, token.clone()).collect();
        debug_assert_eq!(removed.len(), end - start);
    }

    // Verification: re-parse and confirm the selected labels now read the
    // new identity (all of them, or the first under first-only).
    let scan2 = find_identity_labels(&out).map_err(|_| PatchError::VerificationFailed)?;
    let verified = if first_only {
        scan2.first_text() == Some(new_raw)
    } else {
        !scan2.labels.is_empty()
            && scan2
                .labels
                .iter()
                .all(|l| l.text.as_deref() == Some(new_raw))
    };
    if !verified {
        return Err(PatchError::VerificationFailed);
    }
    Ok(out)
}

fn decode_span(data: &[u8], span: (usize, usize)) -> Result<(String, bool), PatchError> {
    let (start, end) = span;
    let tag = *data.get(start).ok_or(PatchError::InvalidTagOffset)?;
    let (payload_start, long_form) = match tag {
        TC_STRING => (start + 3, false),
        TC_LONGSTRING => (start + 9, true),
        _ => return Err(PatchError::InvalidTagOffset),
    };
    let payload = data
        .get(payload_start..end)
        .ok_or(PatchError::InvalidTagOffset)?;
    let decoded = mutf8::decode(payload).map_err(PatchError::EncodeError)?;
    Ok((decoded, long_form))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR_ASSET: &[u8] = include_bytes!("../../../../assets/exp 4/SR_flip_flop.logic");

    #[test]
    fn finds_identity_in_real_asset() {
        let scan = find_identity_labels(SR_ASSET).expect("real asset must parse semantically");
        assert_eq!(scan.top_level_count(), 1);
        assert_eq!(scan.first_text(), Some("Your Name Your Roll No."));
        assert!(scan.nested_texts.is_empty());

        let anchor =
            crate::format::parse::read_student_identity(SR_ASSET).expect("anchor must parse");
        let label = &scan.labels[0];
        let (start, _end) = label.span.expect("span");
        assert_eq!(start, anchor.tag_offset);
        assert_eq!(label.text.as_deref(), Some(anchor.raw.as_str()));
    }

    #[test]
    fn semantic_patch_matches_anchor_on_real_asset() {
        let scan = find_identity_labels(SR_ASSET).unwrap();
        let patched = patch_semantic(SR_ASSET, &scan, "José 😀 LongerName BT24CS001", false)
            .expect("semantic patch must succeed");
        let reparsed = crate::format::parse::read_student_identity(&patched).unwrap();
        assert_eq!(reparsed.raw, "José 😀 LongerName BT24CS001");
        let scan2 = find_identity_labels(&patched).unwrap();
        assert_eq!(scan2.first_text(), Some("José 😀 LongerName BT24CS001"));

        // Bytes outside the replaced span are untouched.
        let (start, end) = scan.labels[0].span.unwrap();
        assert_eq!(&patched[..start], &SR_ASSET[..start]);
        let new_end = start + encode_string_token("José 😀 LongerName BT24CS001").len();
        assert_eq!(&patched[new_end..], &SR_ASSET[end..]);
    }

    // -- synthetic grammar fixtures (scripts/gen_semantic_fixtures.py) -------

    #[test]
    fn two_top_level_labels_patch_all_and_first_only() {
        let data: &[u8] = include_bytes!("../../tests/fixtures/two_labels.logic");
        let scan = find_identity_labels(data).unwrap();
        assert_eq!(scan.top_level_count(), 2);
        assert!(
            scan.labels
                .iter()
                .all(|l| l.text.as_deref() == Some("Old Name OLD1"))
        );
        assert!(scan.nested_texts.is_empty());

        let patched_all = patch_semantic(data, &scan, "New Name NEW2", false).unwrap();
        let scan_all = find_identity_labels(&patched_all).unwrap();
        assert!(
            scan_all
                .labels
                .iter()
                .all(|l| l.text.as_deref() == Some("New Name NEW2"))
        );

        let patched_first = patch_semantic(data, &scan, "New Name NEW2", true).unwrap();
        let scan_first = find_identity_labels(&patched_first).unwrap();
        assert_eq!(scan_first.labels[0].text.as_deref(), Some("New Name NEW2"));
        assert_eq!(scan_first.labels[1].text.as_deref(), Some("Old Name OLD1"));
    }

    #[test]
    fn nested_label_is_not_top_level_identity() {
        let data: &[u8] = include_bytes!("../../tests/fixtures/nested_label.logic");
        let scan = find_identity_labels(data).unwrap();
        assert_eq!(scan.top_level_count(), 1);
        assert_eq!(scan.first_text(), Some("Top Name TOP1"));
        assert_eq!(
            scan.nested_texts,
            vec![Some("Nested Label NEST1".to_string())]
        );

        let patched = patch_semantic(data, &scan, "New Top NEWTOP", false).unwrap();
        let scan2 = find_identity_labels(&patched).unwrap();
        assert_eq!(scan2.first_text(), Some("New Top NEWTOP"));
        assert_eq!(
            scan2.nested_texts,
            vec![Some("Nested Label NEST1".to_string())]
        );
    }

    #[test]
    fn shared_string_reference_patches_both_labels() {
        let data: &[u8] = include_bytes!("../../tests/fixtures/shared_string.logic");
        let scan = find_identity_labels(data).unwrap();
        assert_eq!(scan.top_level_count(), 2);
        assert!(scan.labels[1].shared_handle.is_some());
        assert_eq!(scan.labels[0].span, scan.labels[1].span);

        let patched = patch_semantic(data, &scan, "New Shared NS1", false).unwrap();
        let scan2 = find_identity_labels(&patched).unwrap();
        assert!(
            scan2
                .labels
                .iter()
                .all(|l| l.text.as_deref() == Some("New Shared NS1"))
        );
    }

    #[test]
    fn longstring_label_round_trips_both_ways() {
        let data: &[u8] = include_bytes!("../../tests/fixtures/longstring_label.logic");
        let scan = find_identity_labels(data).unwrap();
        assert_eq!(scan.top_level_count(), 1);
        assert!(scan.labels[0].long_form);
        assert_eq!(scan.labels[0].text.as_ref().map(String::len), Some(70_000));

        // Long form -> short identity becomes a plain TC_STRING.
        let patched = patch_semantic(data, &scan, "Short Name SN1", false).unwrap();
        let scan2 = find_identity_labels(&patched).unwrap();
        assert_eq!(scan2.first_text(), Some("Short Name SN1"));
        assert!(!scan2.labels[0].long_form);

        // Short -> long identity stays a TC_LONGSTRING.
        let long_new = "y".repeat(70_000);
        let patched_long = patch_semantic(data, &scan, &long_new, false).unwrap();
        let scan3 = find_identity_labels(&patched_long).unwrap();
        assert!(scan3.labels[0].long_form);
        assert_eq!(scan3.first_text().map(str::len), Some(70_000));
    }

    #[test]
    fn null_and_missing_labels_are_reported() {
        let null_data: &[u8] = include_bytes!("../../tests/fixtures/null_label.logic");
        let scan = find_identity_labels(null_data).unwrap();
        assert_eq!(scan.top_level_count(), 1);
        assert_eq!(scan.labels[0].text, None);
        assert_eq!(scan.labels[0].span, None);
        assert!(matches!(
            patch_semantic(null_data, &scan, "New Name NEW2", false),
            Err(PatchError::NoIdentityText)
        ));

        let none_data: &[u8] = include_bytes!("../../tests/fixtures/no_label.logic");
        let scan = find_identity_labels(none_data).unwrap();
        assert_eq!(scan.top_level_count(), 0);
        assert!(scan.nested_texts.is_empty());
    }

    #[test]
    fn empty_and_unicode_label_texts() {
        let empty: &[u8] = include_bytes!("../../tests/fixtures/empty_label.logic");
        let scan = find_identity_labels(empty).unwrap();
        assert_eq!(scan.first_text(), Some(""));
        let patched = patch_semantic(empty, &scan, "Filled Name FN1", false).unwrap();
        assert_eq!(
            find_identity_labels(&patched).unwrap().first_text(),
            Some("Filled Name FN1")
        );

        let unicode: &[u8] = include_bytes!("../../tests/fixtures/unicode_label.logic");
        let scan = find_identity_labels(unicode).unwrap();
        assert_eq!(scan.first_text(), Some("José 😀 OLD1"));
        let patched = patch_semantic(unicode, &scan, "李雷 BT24CS002", false).unwrap();
        assert_eq!(
            find_identity_labels(&patched).unwrap().first_text(),
            Some("李雷 BT24CS002")
        );
    }

    #[test]
    fn mutations_never_panic() {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..2_000 {
            let mut data = SR_ASSET.to_vec();
            let edits = (next() % 4) as usize + 1;
            for _ in 0..edits {
                let idx = (next() as usize) % data.len();
                data[idx] = next() as u8;
            }
            let cut = (next() as usize) % (data.len() + 1);
            data.truncate(cut);
            if let Ok(scan) = find_identity_labels(&data) {
                let _ = patch_semantic(&data, &scan, "Fuzz Name FuzzRoll", false);
                let _ = patch_semantic(&data, &scan, "Fuzz Name FuzzRoll", true);
            }
        }
    }
}
