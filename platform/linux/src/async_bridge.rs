use gettextrs::gettext;
use serde_json::Value;
use waypoint_desktop_ffi::ManagerClient;

pub(crate) fn spawn_blocking_ui<T, Work, Done>(work: Work, on_done: Done)
where
    T: Send + 'static,
    Work: FnOnce() -> T + Send + 'static,
    Done: FnOnce(Option<T>) + 'static,
{
    gtk::glib::spawn_future_local(async move {
        let result = gtk::gio::spawn_blocking(work).await.ok();
        on_done(result);
    });
}

pub(crate) fn request_async(
    manager: &ManagerClient,
    command: Value,
    on_done: impl FnOnce(Result<Value, String>) + 'static,
) {
    let worker_manager = manager.clone();
    spawn_blocking_ui(
        move || worker_manager.request(command),
        move |result| match result {
            Some(outcome) => on_done(outcome),
            None => on_done(Err(gettext(
                "The Waypoint manager stopped before returning a result.",
            ))),
        },
    );
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    gtk::glib::format_size(bytes).to_string()
}
