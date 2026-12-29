//! Gmail for v0, behind [`MailConnector`] so another IMAP provider can come later.
//! Message bodies stay in memory for OTP and rules. They are not written to SQLite or logs.

mod connector;
#[cfg(test)]
mod fake;
mod gmail;
mod api;
mod http;
mod imap;
mod oauth;
mod otp;
mod rfc822;
mod rules;
mod runtime;
mod store;
mod xoauth2;

pub use connector::{FakeMailConnector, GmailConnector, MailAuth, MailConnector, MailMessage};
pub use gmail::{GMAIL_IMAP_HOST, GMAIL_IMAP_PORT};
pub use oauth::{OAuthEndpoints, OauthWizard};
pub use otp::extract_otp;
pub use rules::{MailRule, MailRuleAction};
pub(crate) use rules::decide;
pub use runtime::{MailRuntime, MailSnapshot};
pub use store::{
    delete_mail_rule, list_mail_messages, list_mail_rules, reapply_rules as reapply_mail_rules,
    save_mail_rule, StoredMailMessage,
};
#[allow(unused_imports)]
pub use xoauth2::xoauth2_response;

#[cfg(test)]
mod tests;
