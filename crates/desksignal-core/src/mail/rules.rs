use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::mail::rfc822::sender_address;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MailRuleAction {
    Silence,
    Notify,
    Otp,
}

impl MailRuleAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Silence => "silence",
            Self::Notify => "notify",
            Self::Otp => "otp",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "silence" => Ok(Self::Silence),
            "notify" => Ok(Self::Notify),
            "otp" => Ok(Self::Otp),
            _ => Err(Error::msg("That mail rule action is not valid.")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailRule {
    pub id: i64,
    pub field: String,
    pub pattern: String,
    pub action: MailRuleAction,
}

impl MailRule {
    pub fn one_click(sender: &str, action: MailRuleAction) -> Result<Self> {
        let pattern = sender_address(sender);
        if pattern.is_empty() || pattern.contains('\0') {
            return Err(Error::msg("That sender cannot be used in a rule."));
        }
        Ok(Self {
            id: 0,
            field: "from".into(),
            pattern,
            action,
        })
    }

    pub fn matches(&self, sender: &str, subject: &str) -> bool {
        match self.field.as_str() {
            "subject" => subject
                .to_ascii_lowercase()
                .contains(&self.pattern.to_ascii_lowercase()),
            "from" => sender_address(sender).eq_ignore_ascii_case(&self.pattern),
            _ => false,
        }
    }
}

pub fn decide(
    sender: &str,
    subject: &str,
    otp: Option<&str>,
    rules: &[MailRule],
) -> MailRuleAction {
    for rule in rules {
        if rule.matches(sender, subject) {
            return rule.action;
        }
    }
    if otp.is_some() {
        MailRuleAction::Otp
    } else {
        MailRuleAction::Notify
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_click_silences_that_sender() {
        let rule =
            MailRule::one_click("Deals <promo@shop.example>", MailRuleAction::Silence).unwrap();
        assert!(rule.matches("Promo <promo@shop.example>", "Sale"));
        assert!(!rule.matches("bookpromo@shop.example", "Sale"));
        assert!(!rule.matches("Bank <otp@bank.example>", "Code"));
        assert_eq!(
            decide("Deals <promo@shop.example>", "Sale", None, &[rule]),
            MailRuleAction::Silence
        );
    }

    #[test]
    fn unlabeled_mail_notifies_and_a_code_is_otp() {
        assert_eq!(decide("a@b.c", "Hello", None, &[]), MailRuleAction::Notify);
        assert_eq!(
            decide("a@b.c", "Hello", Some("123456"), &[]),
            MailRuleAction::Otp
        );
    }
}
