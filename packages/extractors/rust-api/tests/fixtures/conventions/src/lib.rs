//! A queue client.

/// A connection to the queue.
pub struct Connection;

impl Connection {
    /// Sends one message.
    pub fn send(&self, _message: &str) {}

    /// **Unstable:** batching may change in any release.
    pub fn send_batch(&self, _messages: &[&str]) {}
}

/// **Unstable:** message priorities, in preview.
pub mod priorities {
    /// A message's priority.
    pub enum Priority {
        Low,
        High,
    }

    /// The priority a message gets without one.
    pub const DEFAULT: Priority = Priority::Low;
}

/// The client's first connection type.
#[deprecated(note = "use `Connection`")]
pub struct LegacyConnection;
