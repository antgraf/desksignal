mod helper;
mod protocol;

pub use helper::{HelperClient, HelperSnapshot, HelperSupervisor};
pub use protocol::{tray_label, HelperStatus, HELPER_STATES};

/// SMS transport. The Messages helper implements this. A future companion app can implement the same trait.
/// M1 only starts the helper and reads status. Later methods stay off this trait until M2.
pub trait SmsBridge: Send {
    fn start(&mut self) -> crate::error::Result<()>;
    fn status(&mut self) -> crate::error::Result<HelperStatus>;
    fn state(&self) -> String;
    fn stop(&mut self) -> crate::error::Result<()>;
}
