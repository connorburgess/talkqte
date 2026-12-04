//! Catalog identities are validated opaque inputs. No filesystem/Store adapter.
use super::{core, Fault};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    id: u64,
    revision: u64,
}
impl Key {
    pub fn new(id: u64, revision: u64) -> Result<Self, Fault> {
        if id == 0 || revision == 0 {
            return Err(Fault::Invalid);
        }
        Ok(Self { id, revision })
    }
    pub fn id(self) -> u64 {
        self.id
    }
    pub fn revision(self) -> u64 {
        self.revision
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    id: u32,
    offset_ms: u64,
    tracks: Box<[core::Track]>,
}
impl Part {
    pub fn new(id: u32, offset_ms: u64, tracks: Vec<core::Track>) -> Result<Self, Fault> {
        core::local_frame(offset_ms, 0).map_err(|_| Fault::Invalid)?;
        if tracks.len() > 2
            || tracks
                .iter()
                .enumerate()
                .any(|(i, t)| tracks[..i].contains(t))
        {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            id,
            offset_ms,
            tracks: tracks.into_boxed_slice(),
        })
    }
    pub fn id(&self) -> u32 {
        self.id
    }
    pub fn offset_ms(&self) -> u64 {
        self.offset_ms
    }
    pub fn tracks(&self) -> &[core::Track] {
        &self.tracks
    }
}
#[derive(Clone, Debug)]
pub struct Ticket {
    key: Key,
    stamp: u64,
    parts: Box<[Part]>,
}
impl Ticket {
    pub fn validated(key: Key, stamp: u64, parts: Vec<Part>) -> Result<Self, Fault> {
        if stamp == 0
            || parts.len() > core::MAX_PARTS
            || parts
                .iter()
                .enumerate()
                .any(|(i, p)| parts[..i].iter().any(|q| q.id == p.id))
        {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            key,
            stamp,
            parts: parts.into_boxed_slice(),
        })
    }
    pub fn key(&self) -> Key {
        self.key
    }
    pub fn stamp(&self) -> u64 {
        self.stamp
    }
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }
    pub fn part(&self, id: u32) -> Result<&Part, Fault> {
        self.parts.iter().find(|p| p.id == id).ok_or(Fault::Invalid)
    }
    pub fn planner(&self) -> Vec<core::Part> {
        self.parts
            .iter()
            .map(|p| core::Part {
                part: p.id,
                offset_ms: p.offset_ms,
            })
            .collect()
    }
}
pub trait Catalog: Send {
    fn resolve(&mut self, key: Key) -> Result<Ticket, Fault>;
    fn current(&mut self, ticket: &Ticket) -> bool;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    Pending,
    Frames { count: usize, eof: bool },
}
/// begin establishes the exact operation coordinate or fails. Frames are a
/// contiguous span at the requested index; Pending is not EOF. close must be
/// safe after a failed/partially completed begin and is worker-thread only.
pub trait Decoder: Send {
    fn begin(
        &mut self,
        ticket: &Ticket,
        part: u32,
        tracks: &[core::Track],
        frame: u64,
    ) -> Result<(), Fault>;
    fn read(&mut self, track: core::Track, frame: u64, out: &mut [f32]) -> Result<Read, Fault>;
    fn close(&mut self) -> Result<(), Fault>;
}
