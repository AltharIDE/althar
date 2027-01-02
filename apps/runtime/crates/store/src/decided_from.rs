//! Where the person's answer came from, as its decision keeps it (packages/runtime/src/store/records/envelope.ts).

use althar_record::Envelope;

/// The kind of client an answer came over: a connection's sender, or the command line, whose own task is served as a
/// window, with a window's powers, and whose answers alone say it was there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sender {
    /// A window on this computer.
    Window,
    /// A device paired with it.
    PairedDevice,
    /// The socket agents' tools and scripts come over.
    Socket,
    /// The command line.
    CommandLine,
    /// Althar itself.
    Internal,
}

/// Where an answer came from: the kind of client, and the device that sent it, as its envelope says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedFrom {
    pub sender_kind: &'static str,
    pub sender_device_id: Option<String>,
}

impl DecidedFrom {
    /// Althar gave it itself, from no device.
    pub fn althar() -> Self {
        Self {
            sender_kind: "internal",
            sender_device_id: None,
        }
    }

    /// Where a command's answer came from; Althar's own where nobody sent it.
    pub fn of(sender: Option<Sender>, said: &Envelope) -> Self {
        let sender_kind = match sender {
            None | Some(Sender::Internal) => return Self::althar(),
            Some(Sender::Window) => "window",
            Some(Sender::PairedDevice) => "paired_device",
            Some(Sender::Socket) => "socket",
            Some(Sender::CommandLine) => "command_line",
        };
        Self {
            sender_kind,
            sender_device_id: Some(said.device_id.clone()),
        }
    }
}
