mod client;
mod jsonrpc;
mod protocol;
mod session;
mod transport;

use crate::args::Source;
use crate::diff::Record;
use crate::error::Result;

pub(super) use client::Client;

pub(super) enum StreamEvent {
    Connected,
    Thread(ThreadEvent),
    Record(Box<Record>),
}

pub(super) struct ThreadEvent {
    pub(super) thread_id: String,
    pub(super) update: ThreadUpdate,
}

pub(super) enum ThreadUpdate {
    Observed,
    Attached,
    AttachFailed,
    Active(bool),
    Removed,
}

pub(super) fn connect(source: &Source) -> Result<Client> {
    let mut client = Client::connect(source)?;
    client.initialize()?;
    Ok(client)
}

pub(super) fn observe<F>(mut client: Client, mut emit: F) -> Result<()>
where
    F: FnMut(StreamEvent) -> Result<()>,
{
    emit(StreamEvent::Connected)?;
    client.run(&mut emit)
}
