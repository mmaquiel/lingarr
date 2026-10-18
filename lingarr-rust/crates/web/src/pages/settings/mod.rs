//! Settings pages (01 S1–S8, A4–A6). The frame and sub-navigation are
//! [`crate::components::layout::SettingsLayout`].
//!
//! Authentication is implemented by the shell (auth use cases); the others are owned by
//! W2-web-settings.

mod authentication;
mod automation;
mod integration;
mod logs;
mod mapping;
mod request_template;
mod services;
mod subtitle;
mod tasks;

pub use authentication::AuthenticationPage;
pub use automation::AutomationPage;
pub use integration::IntegrationPage;
pub use logs::LogsPage;
pub use mapping::MappingPage;
pub use request_template::RequestTemplatePage;
pub use services::ServicesPage;
pub use subtitle::SubtitlePage;
pub use tasks::TasksPage;
