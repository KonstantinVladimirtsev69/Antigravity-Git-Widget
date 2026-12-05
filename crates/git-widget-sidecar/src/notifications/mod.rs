//! Team branch notifications background poller, Windows Toast, and REST API.

pub mod manager;
pub mod routes;
pub mod snapshot;
pub mod toast;

pub use manager::{BackoffTracker, NotificationManager};
pub use snapshot::{NotificationItem, NotificationsSnapshot, RecipientAckView};
pub use routes::{
    ack_notification_handler, authors_handler, delete_notification_handler, focus_handler,
    get_notifications_handler, poll_notifications_handler, send_notification_handler,
};
pub use toast::{escape_xml, NotifiedStore, ToastDispatcher, ToastEvent, WindowsToastDispatcher};
