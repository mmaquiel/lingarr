//! Onboarding and login (01 A1, A2), under [`crate::components::layout::AuthLayout`].

mod login;
mod onboarding;

pub use login::LoginPage;
pub use onboarding::OnboardingPage;

/// Username rule of 01 A1/A5 (02 §Auth signup: ≥2).
pub const MIN_USERNAME: usize = 2;
/// Password rule of 01 A1/A5 (02 §Auth signup: ≥4).
pub const MIN_PASSWORD: usize = 4;

/// The first-user form is complete (01 A1): username ≥2, password ≥4, confirmation matches.
pub fn new_account_valid(username: &str, password: &str, confirm: &str) -> bool {
    username.chars().count() >= MIN_USERNAME
        && password.chars().count() >= MIN_PASSWORD
        && password == confirm
}

#[cfg(test)]
mod tests {
    use super::*;

    // 01 A1: username ≥2 chars, password ≥4, confirmation must match.
    #[test]
    fn first_user_rules() {
        assert!(new_account_valid("ab", "abcd", "abcd"));
        assert!(!new_account_valid("a", "abcd", "abcd"));
        assert!(!new_account_valid("ab", "abc", "abc"));
        assert!(!new_account_valid("ab", "abcd", "abce"));
    }
}
