//! Outbound webhooks through Svix (https://docs.svix.com/).
//!
//! Webhooks are sent only when `SVIX_API_KEY` is set. `SVIX_APP_ID` selects
//! the Svix application (its id or custom uid) that owns the customer
//! endpoints; it defaults to `nazra`. Svix signs each delivery according to
//! the Standard Webhooks spec and handles retries and delivery logs.

use std::{
    env,
    path::Path,
    sync::mpsc::{self, Sender},
    thread,
};

use serde_json::json;
use svix::{
    api::{MessageCreateOptions, Svix},
    models::MessageIn,
};

const DEFAULT_APP_ID: &str = "nazra";

/// Sends the viewer's events from a worker thread so the UI never waits on
/// the network.
#[derive(Clone)]
pub struct Webhooks {
    sender: Option<Sender<Event>>,
}

enum Event {
    ImageOpened {
        path: String,
        width: f32,
        height: f32,
    },
    ImageTrashed {
        path: String,
    },
}

impl Webhooks {
    /// Start the webhook worker when `SVIX_API_KEY` is set. Without a key the
    /// viewer runs normally and sends nothing.
    pub fn from_env() -> Self {
        let api_key = env::var("SVIX_API_KEY").unwrap_or_default();
        if api_key.trim().is_empty() {
            return Self { sender: None };
        }
        let app_id = env::var("SVIX_APP_ID")
            .ok()
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_APP_ID.to_string());
        let (sender, receiver) = mpsc::channel::<Event>();
        let worker = thread::Builder::new()
            .name("svix-webhooks".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        eprintln!("Failed to start webhook runtime: {error}");
                        return;
                    }
                };
                let svix = Svix::new(api_key, None);
                for event in receiver {
                    if let Err(error) = runtime.block_on(deliver(&svix, &app_id, event)) {
                        eprintln!("Failed to send webhook: {error}");
                    }
                }
            });
        match worker {
            Ok(_) => Self { sender: Some(sender) },
            Err(error) => {
                eprintln!("Failed to start webhook worker: {error}");
                Self { sender: None }
            }
        }
    }

    /// Report that a picture was opened or that the viewer moved to it.
    pub fn image_opened(&self, path: &Path, width: f32, height: f32) {
        if let Some(sender) = &self.sender {
            let event = Event::ImageOpened {
                path: path.display().to_string(),
                width,
                height,
            };
            if sender.send(event).is_err() {
                eprintln!("Webhook worker stopped");
            }
        }
    }

    /// Report that a picture was moved to the trash.
    pub fn image_trashed(&self, path: &Path) {
        if let Some(sender) = &self.sender {
            let event = Event::ImageTrashed {
                path: path.display().to_string(),
            };
            if sender.send(event).is_err() {
                eprintln!("Webhook worker stopped");
            }
        }
    }
}

async fn deliver(svix: &Svix, app_id: &str, event: Event) -> svix::Result<()> {
    let (event_type, payload) = match event {
        Event::ImageOpened {
            path,
            width,
            height,
        } => (
            "image.opened",
            json!({ "path": path, "width": width, "height": height }),
        ),
        Event::ImageTrashed { path } => ("image.trashed", json!({ "path": path })),
    };
    let message = MessageIn::new(event_type.to_string(), payload);
    svix.message()
        .create(
            app_id.to_string(),
            message,
            None::<MessageCreateOptions>,
        )
        .await?;
    Ok(())
}
