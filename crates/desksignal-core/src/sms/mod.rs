mod helper;
mod protocol;

pub use helper::{HelperClient, HelperEvent, HelperSnapshot, HelperSupervisor};
pub use protocol::{
    tray_label, Conversation, HelperError, HelperStatus, IncomingMessage, SendResult, SmsMessage,
    HELPER_STATES,
};

/// SMS transport. The Messages helper implements this. A future companion app can implement the same trait.
pub trait SmsBridge: Send {
    fn start(&mut self) -> crate::error::Result<()>;
    fn status(&mut self) -> crate::error::Result<HelperStatus>;
    fn state(&self) -> String;
    fn show(&mut self) -> crate::error::Result<()>;
    fn hide(&mut self) -> crate::error::Result<()>;
    fn sign_out(&mut self) -> crate::error::Result<()>;
    fn list_conversations(&mut self, limit: u32) -> crate::error::Result<Vec<Conversation>>;
    fn list_messages(&mut self, account_path: &str, conversation_id: &str, limit: u32) -> crate::error::Result<Vec<SmsMessage>>;
    /// A result with status `unknown` may already have been sent. Do not call send again automatically.
    fn send(&mut self, account_path: &str, conversation_id: &str, text: &str) -> crate::error::Result<SendResult>;
    fn stop(&mut self) -> crate::error::Result<()>;
}
