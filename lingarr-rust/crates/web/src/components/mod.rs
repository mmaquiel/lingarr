//! Layout and shared UI components.
//!
//! Wave 2 pages build on these; add a new shared component here only if more than one
//! page needs it, otherwise keep it in the page's own file.

pub mod dialog;
pub mod icons;
pub mod inputs;
pub mod layout;
pub mod notifications;
pub mod settings;
pub mod table;
pub mod ui;

pub use dialog::{ConfirmDialog, Modal};
pub use icons::{Icon, IconKind};
pub use inputs::{
    InputKind, SelectInput, SelectOption, SettingInput, SettingSelect, SettingToggle, TextInput,
    Toggle,
};
pub use table::{Pagination, SortHeader, SortState, Table};
pub use ui::{
    Badge, BadgeVariant, Button, ButtonVariant, Card, EmptyState, ErrorState, Loading, StatusKind,
    StatusMessage,
};
