//! Packet A: included ONLY by the actual Store's test child, not playback/mod.
//! A metadata projection, not a file capability or an activated native reader.
use super::PreparedGrant;
use crate::playback::{
    core,
    source::{Catalog, Key, Part, Ticket},
    Fault,
};

pub(super) struct CatalogAdapter {
    grant: PreparedGrant,
    ticket: Ticket,
}
impl CatalogAdapter {
    pub(super) fn new(grant: PreparedGrant) -> Result<Self, Fault> {
        let ticket = project(&grant)?;
        Ok(Self { grant, ticket })
    }
    pub(super) fn key(&self) -> Key {
        self.ticket.key()
    }
}
impl Catalog for CatalogAdapter {
    fn resolve(&mut self, key: Key) -> Result<Ticket, Fault> {
        if key != self.ticket.key() || !self.grant.current() {
            return Err(Fault::CatalogChanged);
        }
        Ok(self.ticket.clone())
    }
    fn current(&mut self, ticket: &Ticket) -> bool {
        // Key/Ticket are validators, not capabilities. Never adopt a caller's
        // path, Store or part list even when its numeric fields match.
        self.grant.current()
            && ticket.key() == self.ticket.key()
            && ticket.stamp() == self.ticket.stamp()
            && ticket.parts() == self.ticket.parts()
    }
}

pub(super) fn project(grant: &PreparedGrant) -> Result<Ticket, Fault> {
    if !grant.current() {
        return Err(Fault::CatalogChanged);
    }
    let key = Key::new(grant.serial, grant.serial)?;
    let parts = grant
        .parts
        .iter()
        .map(|part| {
            Part::new(
                part.ordinal,
                part.offset_ms,
                part.lanes
                    .iter()
                    .map(|lane| match lane.track {
                        crate::audio_recording::Track::Microphone => core::Track::Microphone,
                        crate::audio_recording::Track::Call => core::Track::Call,
                    })
                    .collect(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ticket::validated(key, grant.serial, parts)
}
